# Wiring `cua-driver` into Astro — T-045

Extracts the already-existing `cua-driver` binary (upstream `trycua/cua`'s MIT-licensed
computer-use MCP server, identified in `docs/CUA-RUNTIME.md`) into Astro's own Rust
backend as a manager, so Astro can start/stop/own the process itself instead of that
only being possible from Clicky's Swift side. **No Swift file was touched, no `xcodebuild`
run, no TCC permission granted by this work, and nothing here drives the mouse, keyboard,
or live desktop** — see §3 for the one incident during this task that came close to that
last boundary and how it was handled.

## 1. What was built

- `src-tauri/src/managers/cua_driver.rs` — new manager, `CuaDriverClient`, shaped like
  `http_asr_client.rs`/`clicky_client.rs`:
  - `resolve_binary_path()`: configured override (settings) → `HANDY_CUA_DRIVER_BINARY`
    env var → this app's bundled `resources/cua-driver/cua-driver` (not present in this
    checkout yet — vendoring it is a follow-up) → the well-known install paths
    (`/Applications/CuaDriver.app/...`, `/usr/local/bin/cua-driver`,
    `/opt/homebrew/bin/cua-driver`). Same order as
    `CuaDriverMCPConfiguration.resolvedCommandPath()` in the Swift reference
    (`docs/CUA-RUNTIME.md` §2), ported to Rust.
  - `ensure_running()`: adopts a live child if this manager already holds one, otherwise
    spawns `cua-driver mcp` with piped stdin/stdout and stderr redirected to
    `/tmp/astro_cua_driver.log`.
  - `is_running()`: passive state read, no spawn.
  - `take_stdio()`: hands the child's stdin/stdout to a caller once, for a future MCP
    client to speak JSON-RPC over. Unused today — it's the seam the CUA-brain wiring
    (`docs/CUA-BRAIN.md`) will need next; this task only does process management, not
    the MCP protocol client on top of it.
  - `Drop`: kills and reaps the child so quitting Astro never orphans a process that may
    be holding an Accessibility/Screen Recording grant.
- `src-tauri/src/settings.rs`: `cua_driver_enabled: bool` (default `false`) and
  `cua_driver_binary_path: String` (default `""`, meaning auto-resolve).
- `src-tauri/src/shortcut/mod.rs`: `change_cua_driver_enabled_setting`,
  `change_cua_driver_binary_path_setting`, `cua_driver_status` (passive, no spawn),
  `cua_driver_start` (calls `ensure_running` — the one path that can prompt for
  permissions; see §1's note on why it's gated to an explicit action).
- `src-tauri/src/lib.rs`: constructs and `.manage()`s a `CuaDriverClient` at startup
  (mirroring `clicky_client`'s app-scoped lifetime), and — same shape as the existing
  Clicky autostart block — adopts/spawns it at launch **only if `cua_driver_enabled` is
  already `true` in settings**. Since that defaults to `false`, this is a no-op until a
  user explicitly turns it on; nothing in this change flips that switch itself.
- All four new commands registered in `collect_commands![...]`.

`HANDY_FORCE_AI_STUB=1 cargo check` and `cargo check --tests` both pass clean (only
pre-existing warnings elsewhere in the tree, plus an expected "never used" on
`take_stdio`, which is an intentional unused seam for now).

## 2. Why "adopt-or-spawn" means something different here

`HttpAsrClient` and `ClickyClient` both front an HTTP server on a TCP port. "Adopt" for
them means: probe the port, and if _anything_ answers there — this manager's own child,
a process the user started by hand, a leftover from a previous Astro launch — treat it
as already running and don't spawn a second one. A port is a shared OS-level resource a
second, unrelated process can observe and speak to.

`cua-driver mcp` has no such resource. It speaks MCP over the stdin/stdout pipes of the
one process that spawned it. Those pipes are anonymous and process-private — there is no
way for a second, unrelated process to discover and attach to someone else's already-open
stdio pipe the way it can dial a TCP port. So there are only two states that can exist
from this manager's point of view: "I already hold a live child" and "nothing is
running yet." `ensure_running()` therefore only ever adopts _its own_ previously-spawned
child (tracked in `Arc<Mutex<Option<Child>>>`) and spawns in every other case. This is a
narrower, more honest "adopt" than the HTTP managers': it cannot detect or refuse to
double-spawn against some _other_ already-running `cua-driver` process started by, say,
Clicky itself. That gap is real and worth calling out rather than silently forcing the
HTTP-manager analogy to fit — see §4 for why it doesn't currently matter in practice.

## 3. The `--help` incident, disclosed

While gathering evidence for `docs/CUA-RUNTIME.md` (before this file's code was written),
I ran the existing `cua-driver` binary with `--help`, expecting a safe, side-effect-free
usage printout. It was not recognized as a flag; the binary instead proceeded into its
default startup path and printed:

```
ClickyComputerUseRuntime: ConfigStore.mutate failed: Error Domain=NSCocoaErrorDomain Code=513 "You don't have permission to save the file "config.json" in the folder "ClickyComputerUseRuntime"." ...
2026-09-02 11:35:37.266 cua-driver[71890:3507146] Error received in message reply handler: Connection invalid
2026-09-02 11:35:37.266 cua-driver[71890:3507175] Connection Invalid error for service com.apple.hiservices-xpcservice.
ClickyComputerUseRuntime: cursor enabled=true
```

Two things happened: it tried to write a config file (blocked — the sandbox this command
ran in doesn't allow writes to that path) and it tried to reach the Accessibility XPC
service `com.apple.hiservices-xpcservice`, which came back "Connection Invalid" rather
than succeeding. That failure is consistent with there being no Accessibility grant for
this binary, but I have no way to see the screen from here, so I can't rule out that
macOS silently showed a permission dialog in the background rather than silently
denying — the log alone doesn't distinguish those two cases.

Given that ambiguity sits right against the explicit boundary of this task ("do NOT
grant, request, or trigger any TCC permission"), I stopped invoking `cua-driver`
directly for the remainder of this task. Every fact about its behavior used in this file
and in `CUA-RUNTIME.md` after that point came from static evidence — the binary's
embedded strings and the Swift source that already spawns it (`args = ["mcp"]`) — not
from a further live run. The code in `cua_driver.rs` was written and `cargo check`-only
verified; `cua_driver.rs`'s tests exercise only `expand_tilde()` and the override-path
error message, neither of which spawns the real binary.

## 4. What's still actually needed from the Swift Clicky app?

The task asked this directly. Breaking the previously-Swift-owned surface into three
pieces:

- **Screen capture ("the eye").** `cua-driver`'s own tool contract already covers this —
  `get_window_state` and `screenshot` (see `docs/CUA-RUNTIME.md` §1) — and Astro
  separately already has a proven screen-capture path in `astro-screeneye`. Between the
  two, a Swift-side screen-capture helper looks **redundant** for anything `cua-driver`
  or `astro-screeneye` can already see. I have not run either against a real screen in
  this task (per the boundaries), so "redundant" here is a design conclusion from the
  documented tool contracts, not a verified side-by-side comparison.
- **Overlay / pointing ("the hand," visually indicating where the agent is about to
  act).** Also covered by `cua-driver`'s contract: `set_agent_cursor_enabled` and
  `set_agent_cursor_motion` (§1 of `CUA-RUNTIME.md`) exist specifically to drive a
  cursor overlay. The `--help` incident above even shows the binary defaulting to
  `cursor enabled=true` on its own. This suggests Clicky's separate Swift overlay code
  is now duplicating something `cua-driver` does natively — again a design read, not a
  measured one.
- **The AI response pipeline ("the brain," deciding what to click/type next).** This is
  the one piece that is **not** replaced by `cua-driver` itself — `cua-driver` is a tool
  server, not a policy. `docs/CUA-BRAIN.md` (T-039) already picked a candidate for this
  role (Gemma 4 12B, MLX, 4-bit, local) that would sit on Astro's side of the MCP
  connection and call `cua-driver`'s tools, rather than living in Swift. Whether that
  brain needs to be Swift or can be pure Rust/Astro is really a question of where the
  MCP client (the thing that calls `take_stdio()` and speaks JSON-RPC) lives — this task
  built the process-management half only; the client half is future work and is where
  this question gets settled for real.

**Bottom line:** with `cua-driver` now directly wireable from Astro's own Rust backend,
the screen-capture and overlay/pointing pieces of Swift Clicky look like they can move
entirely onto the `cua-driver` contract plus Astro's existing `astro-screeneye`, leaving
only the reasoning/brain loop as a genuinely open architectural question — and that one
was already being tracked separately in `docs/CUA-BRAIN.md` before this task, not newly
discovered here. None of this was verified by actually running the redundant Swift code
side-by-side with `cua-driver` in this task; it's a reading of both sides' documented
contracts.

## 5. What was deliberately not done here

- No binary was vendored into `resources/` — `resolve_binary_path()`'s bundled-copy
  branch is real code but currently unreachable in this checkout since no binary lives
  there yet. Vendoring `cua-driver` the way `AGENTS.md` already vendors
  `silero_vad_v4.onnx` is a natural follow-up, not part of this task.
- No MCP JSON-RPC client was written. `take_stdio()` exists so one can be added without
  reworking the process-management half done here.
- `cua-driver mcp` was not invoked live at any point after the `--help` incident (§3),
  and no computer-use action was run against the live desktop at any point in this task.
- Nothing here changes `cua_driver_enabled`'s default (`false`) or otherwise causes
  `cua-driver` to run on anyone's machine as a side effect of this commit landing.
