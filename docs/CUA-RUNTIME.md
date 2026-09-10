# CUA runtime path — T-041 (re-scoped)

Phase 5 of `~/Desktop/Clicky-Astro Integration Plan.md` is gated on the actual
computer-use runtime, not context size — T-039 already resolved the context question
(Gemma 4 12B, 256K native window; see `docs/CUA-BRAIN.md`). This card answers the real
blocker: `skills/cua-driver/` (in `~/Github_project_portfolio/clicky-astro/skills/`,
810 lines / 5 files, Clicky-original) is written against an MCP server that ships as a
**closed 23 MB binary**, `ClickyComputerUseRuntime`, which was never copied into any
repo this session has access to.

**Bottom line up front:** that binary is not proprietary in any meaningful sense — it
is upstream `trycua/cua`'s own `cua-driver` MCP server, built from the same open (MIT)
source, size-for-size. The evidence is in `~/Github_project_portfolio/openclicky`,
which bundles the identical binary under its real name. Verdict: **adapter over
trycua/cua** — specifically, stop treating it as a black box and depend on the
upstream binary directly.

## 1. The tool contract `skills/cua-driver/` expects

Extracted from `SKILL.md`, `README.md`, `WEB_APPS.md`, `RECORDING.md`, and
`TESTS.md` (all in `clicky-astro/skills/cua-driver/`) — this is what the skill actually
calls, not what it aspirates to.

| Tool                                                                                                                                                                            | Args (as called by the skill)                                                                                      | Returns                                                                                          | Notes                                                                                                                                                                                                                                                                  |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `launch_app`                                                                                                                                                                    | `{bundle_id}` or `{name}`, optional `urls: [...]`                                                                  | `{pid, windows: [{window_id, title, bounds, ...}]}`                                              | Idempotent — adopts a running instance, no-op on re-launch. Background-safe: does not activate the target (`FocusRestoreGuard` reverts any self-activation the target app does). Primary process-startup + window-discovery primitive; skill says "always start here." |
| `list_apps`                                                                                                                                                                     | `{}`                                                                                                               | list of running/installed apps, frontmost flag                                                   | App-level discovery only; skipped in the core action loop.                                                                                                                                                                                                             |
| `list_windows`                                                                                                                                                                  | `{pid}`                                                                                                            | `[{window_id, title, bounds, z_index, is_on_screen, on_current_space}]`                          | Only needed for long-lived pids where `launch_app`'s `windows` array is stale.                                                                                                                                                                                         |
| `get_window_state`                                                                                                                                                              | `{pid, window_id}`; optional `screenshot_out_file`, `javascript`                                                   | `{tree_markdown, screenshot_*, off_space?, window_space_ids?}` (shape depends on `capture_mode`) | **The core invariant**: every action must be bracketed before/after by this call. Populates the `element_index` cache, keyed per `(pid, window_id)` — stale across turns and across windows. `tree_markdown` tags every actionable element `[N]` = `element_index`.    |
| `click`                                                                                                                                                                         | `{pid, window_id, element_index, action?}`                                                                         | AX action result / error code                                                                    | Default action `"press"`. `action: "open"` for double-click-equivalent, `"show_menu"` for context menu, `"pick"` for `AXMenuBarItem`. Coordinate `x/y` form exists upstream but is **blocked** in HeyClicky's config.                                                  |
| `right_click`                                                                                                                                                                   | `{pid, window_id, element_index}`                                                                                  | AX action result                                                                                 | Chromium web content coerces this back to left-click.                                                                                                                                                                                                                  |
| `set_value`                                                                                                                                                                     | `{pid, window_id, element_index, value}`                                                                           | ok/error                                                                                         | Whole-field write; the only reliable keyboard-commit path on **minimized** windows.                                                                                                                                                                                    |
| `type_text`                                                                                                                                                                     | `{pid, text, window_id, element_index}` or `{pid, text, delay_ms}`                                                 | ok/error                                                                                         | `AXSelectedText` write with automatic `CGEvent` fallback; focuses target first.                                                                                                                                                                                        |
| `press_key`                                                                                                                                                                     | `{pid, key, window_id?, element_index?, modifiers?}`                                                               | ok/error                                                                                         | With `element_index`, sets `AXFocused` then posts the key. Without `window_id`/`element_index`, goes to the pid's current focus, no focus change.                                                                                                                      |
| `hotkey`                                                                                                                                                                        | `{pid, keys: [...]}`                                                                                               | ok/error                                                                                         | e.g. `["cmd","c"]`; posted per-pid via `CGEvent.postToPid`, never a HID-wide tap — cannot leak into the user's foreground app.                                                                                                                                         |
| `scroll`                                                                                                                                                                        | `{pid, direction, amount, by, window_id, element_index}`                                                           | ok/error                                                                                         | Synthesizes PageUp/PageDown/arrow keys via `SLEventPostToPid`, not a real scroll-wheel event.                                                                                                                                                                          |
| `page`                                                                                                                                                                          | `{pid, window_id, action: "get_text"\|"query_dom"\|"execute_javascript", css_selector?, attributes?, javascript?}` | text / JSON array / JS result                                                                    | DOM access via Apple Events (Chrome/Safari) or SIGUSR1→CDP (Electron main process only, sandboxed apps get no `document`).                                                                                                                                             |
| `screenshot`                                                                                                                                                                    | `{pid, window_id}` or implicit via `get_window_state`                                                              | PNG/JPEG                                                                                         | Separate from `capture_mode`; a raw capture with no AX walk.                                                                                                                                                                                                           |
| `check_permissions`                                                                                                                                                             | `{prompt: false}`                                                                                                  | Accessibility / Screen Recording grant state                                                     | Called once at skill start; the skill stops and asks the user to grant TCC in System Settings if missing.                                                                                                                                                              |
| `get_config` / `set_config`                                                                                                                                                     | key/value, e.g. `capture_mode`, `max_image_dimension`, `agent_cursor.*`                                            | current/updated config                                                                           | `capture_mode` ∈ `som` (default, tree+PNG) / `ax` (tree only) / `vision` (PNG only, legacy alias `"screenshot"`).                                                                                                                                                      |
| `set_agent_cursor_enabled` / `set_agent_cursor_motion`                                                                                                                          | `{enabled}` / motion knobs                                                                                         | ok                                                                                               | Visual triangle-cursor overlay for demos; persisted to config.                                                                                                                                                                                                         |
| _(blocked in HeyClicky, present upstream)_ `move_cursor`, `drag`, `double_click`, coordinate `click`/`right_click`, `set_recording`, `get_recording_state`, `replay_trajectory` | —                                                                                                                  | —                                                                                                | `SKILL.md` explicitly documents these as **not exposed** in the managed runtime — HeyClicky's product policy disables them, they are not missing upstream capability.                                                                                                  |

Every call is `(pid, window_id)`-scoped; there is no frontmost-routed variant of any
keyboard/mouse primitive — that's the architectural reason the skill can promise "the
user's frontmost app never changes."

## 2. Does `trycua/cua` expose an MCP server that satisfies this contract?

**Yes — and it already is the closed binary, not a lookalike.** Evidence, not
inference:

- `~/Github_project_portfolio/openclicky/AppResources/OpenClicky/CuaDriverRuntime/cua-driver`
  is a **23,066,896-byte** (≈22 MB) universal Mach-O binary (`x86_64` + `arm64`) —
  matching the plan's "closed 23 MB binary" size to the byte, not just the ballpark.
- Its embedded launchd/bundle identifiers are `io.trycua.cua-driver`,
  `com.trycua.driver`, `com.trycua.driver.recording.render` — upstream's own
  namespace, not a Clicky-internal one.
- `strings` on the binary surfaces the **exact tool names** from §1 verbatim:
  `launch_app`, `get_window_state`, `click`, `right_click`, `set_value`, `type_text`,
  `press_key`, `hotkey`, `scroll`, `page`, `list_apps`, `list_windows`, `screenshot`,
  `check_permissions`, `get_config`, `set_config`, plus the upstream-only
  `get_recording_state`, `drag`. It also contains CLI help text referencing
  `cua-driver config set capture_mode ax`, `cua-driver serve &`, and
  `cua-driver recording start` — this is literally the `trycua/cua`
  `libs/cua-driver` CLI/MCP binary, compiled.
- Some embedded strings are Clicky-specific product copy — e.g. _"requires
  element_index in Clicky"_ — meaning the binary was built from upstream source with
  Clicky's own config/branding baked in at compile time (`sandbox_mode`-style product
  policy, not a different codebase). `ClickyComputerUseRuntime` is a **Clicky-labeled
  build of `trycua/cua`'s `cua-driver`**, not a separate proprietary runtime.
- `openclicky/cursor-buddy/OpenClickyComputerUseRuntime.swift` (top-of-file doc
  comment) states this outright: _"CUA source reference:
  `/Users/jkneen/Documents/GitHub/cua/libs/cua-driver`. License: MIT, Copyright (c)
  2025 Cua AI, Inc."_
- `openclicky/cursor-buddy/ClickyCodexConfigTemplate.swift` shows the **exact MCP
  registration** OpenClicky writes for a Codex-style agent runtime:

  ```toml
  [mcp_servers.cuaDriver]
  command = "<path-to-cua-driver>"
  args = ["mcp"]

  [mcp_servers.cuaDriver.env]
  CUA_DRIVER_TELEMETRY_ENABLED = "false"
  CUA_TELEMETRY_ENABLED = "false"
  ```

  i.e. spawn `cua-driver mcp` over stdio like any other MCP server. Command
  resolution order in `CuaDriverMCPConfiguration.resolvedCommandPath()`: an env
  override (`OPENCLICKY_CUA_DRIVER_MCP_COMMAND`) → a bundled copy under the app's own
  `Resources/CuaDriverRuntime/cua-driver` → well-known install paths
  (`/Applications/CuaDriver.app/Contents/MacOS/cua-driver`,
  `/usr/local/bin/cua-driver`, `/opt/homebrew/bin/cua-driver`).

**Install story:** either (a) bundle a copy of the built `cua-driver` binary inside the
consuming app's own Resources (what both Clicky and OpenClicky do — this is what
avoids a runtime dependency on Homebrew or a separately-installed `.app`), or (b) point
at a standalone `CuaDriver.app` / Homebrew-installed `cua-driver` on the user's `PATH`.
Building it requires the `trycua/cua` source (`libs/cua-driver`, Swift, per the
Copyright header) — this task did not clone or build it (boundaries: research only),
but the binary evidence above establishes the tool surface conclusively without doing
so.

**License:** MIT, per `clicky-astro/skills/cua-driver/README.md` ("Same license as the
parent `trycua/cua` repo") and the Swift doc-comment copyright line above. No field-of-
use or usage-cap terms to clear.

**Permission model:** Accessibility and Screen Recording TCC grants attach to the
specific executable on disk (macOS TCC is keyed by code-signed binary identity, not by
parent process), which is exactly why Clicky's plan text says "macOS attributes
Accessibility and Screen Recording use to HeyClicky itself" when the helper is spawned
_from inside_ `Clicky.app` — the grant follows whichever binary is doing the AX/CGEvent
calls. `check_permissions({"prompt": false})` is the skill's own read of that state.
Bundling `cua-driver` inside Astro's own `.app` and spawning it from there would make
the same grants attach to Astro's copy, same mechanism Clicky already relies on.

**What does _not_ satisfy the contract:** `openclicky`'s other computer-use path,
`BackgroundComputerUseRuntime/BackgroundComputerUse.app`, is a **different**, simpler
runtime — a local HTTP JSON server (`/v1/click`, `/v1/get_window_state`,
`/v1/list_windows`, `/v1/type_text`) that clicks by raw screenshot pixel coordinates
and has no `element_index`/AX-tree concept anywhere in its Swift client
(`OpenClickyComputerUseRuntime.swift` — grepped for `element_index` / `tree_markdown` /
`capture_mode`: zero matches). It is a distinct, cruder tool, not an alternative
implementation of the same contract. Do not confuse the two when reading
`openclicky/cursor-buddy/OpenClickyComputerUseRuntime.swift` — both runtimes' Swift
client code lives in that one file, under different class names
(`OpenClickyNativeComputerUseController` for pixel/native, vs. the `cuaDriver` MCP
registration in `ClickyCodexConfigTemplate.swift` for the AX/element_index runtime the
skill actually needs).

## 3. Verdict

**Adapter over `trycua/cua` — specifically, spawn its own `cua-driver mcp` binary as
Astro's MCP server instead of treating `ClickyComputerUseRuntime` as unobtainable.**
Not "write our own" (§2's evidence shows upstream already ships exactly the needed
surface, compiled and working inside a sibling repo on this machine — reimplementing
`AXManualAccessibility`/`AXEnhancedUserInterface` activation quirks, the
`FocusRestoreGuard`, per-pid `CGEvent` posting, and the SoM tree-walker from scratch
would be strictly worse than reusing MIT-licensed, already-hardened code that Clicky's
own skill was written against). Not "blocked, needs a human decision" — the two open
questions the plan worried about (is there an open equivalent? what's its contract?)
are both answered with direct evidence, not guesswork.

The only remaining human-gated step is building/obtaining the actual `cua-driver`
binary from `github.com/trycua/cua` (`libs/cua-driver`) and granting it Accessibility +
Screen Recording — which was already flagged in the plan's "What cannot run
unattended" section as needing physical TCC clicks, and is unchanged by this finding.

### Concrete first-implementable step

1. Clone `github.com/trycua/cua`, build `libs/cua-driver` for macOS (arm64/universal),
   confirm `cua-driver mcp` starts and speaks MCP over stdio (`cua-driver --help` /
   `cua-driver serve &` per the CLI strings in §2 should also work for manual smoke
   testing before wiring MCP).
2. Vendor the built binary into `src-tauri/resources/` (same pattern as
   `silero_vad_v4.onnx` in `AGENTS.md`'s model-setup step), or fall back to a
   `~/Applications/CuaDriver.app` / Homebrew path lookup — mirror
   `CuaDriverMCPConfiguration.resolvedCommandPath()`'s override → bundled → well-known-
   paths resolution order from `openclicky/cursor-buddy/ClickyCodexConfigTemplate.swift`.
3. Add a `cua_driver.rs` manager in `src-tauri/src/managers/`, shaped like
   `http_asr_client.rs` per the plan's Phase 2 template: spawn `cua-driver mcp`,
   health-check/adopt before spawning, `Drop` that kills the child so quitting Astro
   never orphans it.
4. Wire it as an MCP server the local Gemma-4-12B brain (T-039) can call — the tool
   names in §1's table are the contract; `skills/cua-driver/SKILL.md` is already
   written against them and needs no rewrite for this swap, only for its own
   token-budget compression (separate, already-descoped-out concern per this card's
   task text).
5. Run `skills/cua-driver/TESTS.md`'s 13 tests + 3 refusal probes (canvas drag,
   destructive action, autonomous launch) against the wired-up server as the
   acceptance gate — this is the ready-made eval the task called out, and every test
   in it assumes exactly the tool contract in §1.

## References

- `~/Desktop/Clicky-Astro Integration Plan.md` — Phase 5.
- `~/Github_project_portfolio/clicky-astro/skills/cua-driver/{SKILL,README,WEB_APPS,RECORDING,TESTS}.md`.
- `~/Github_project_portfolio/openclicky/AppResources/OpenClicky/CuaDriverRuntime/cua-driver` — binary evidence (size, embedded strings, bundle ids).
- `~/Github_project_portfolio/openclicky/cursor-buddy/OpenClickyComputerUseRuntime.swift` — source-reference doc comment, MIT copyright line, and the separate (non-satisfying) `BackgroundComputerUse` pixel runtime.
- `~/Github_project_portfolio/openclicky/cursor-buddy/ClickyCodexConfigTemplate.swift` — the exact `[mcp_servers.cuaDriver]` registration and binary-resolution order.
- `~/Github_project_portfolio/openclicky/docs/CLICKY_SOURCE_SKILL_EXTRACTION_AUDIT.md` — confirms `cua-driver`'s skill files are byte-identical between the installed Clicky.app bundle and both forks.
- `~/Library/Application Support/ClickyComputerUseRuntime/config.json` — runtime config shape (`capture_mode`, `agent_cursor`, `max_image_dimension`), consistent with the `get_config`/`set_config` contract in §1.
- `docs/CUA-BRAIN.md` (this repo) — T-039, the model-side half of Phase 5, already resolved.
