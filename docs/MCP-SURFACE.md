# MCP surface — T-054 (de-risking T-046/AGENT-LOOP.md)

De-risks the four items `docs/AGENT-LOOP.md` closed as "what I could not verify," plus
the tool-call-parsing question raised by T-051's LFM2.5-VL findings. **Static evidence
only — `cua-driver` was never executed.** Evidence sources: `strings`/`nm`/`otool -L`
on `~/Github_project_portfolio/openclicky/AppResources/OpenClicky/CuaDriverRuntime/cua-driver`
(23,066,896-byte universal Mach-O, same binary `docs/CUA-RUNTIME.md` §2 already
fingerprinted), the upstream MCP Swift SDK source (raw.githubusercontent.com), this
repo's `src-tauri/src/managers/cua_driver.rs` and `Cargo.toml`/`Cargo.lock`, and
`docs/LFM-VLM-EVAL.md` §3.

## 1. Stdio framing — CONFIRMED: newline-delimited JSON-RPC 2.0, as assumed

**Evidence:**

- `nm` on the binary surfaces Swift-mangled symbols for a concrete type
  `MCP.StdioTransport` (`_$s3MCP14StdioTransportC...`, methods `connect`, `send`,
  `disconnect`, a `messageStream`/`messageContinuation` pair, `input`/`output` as
  `System.FileDescriptor`) — this is the **official `modelcontextprotocol/swift-sdk`**
  package's transport class, not a bespoke one; the mangled module prefix `3MCP` (the
  `MCP` module) matches the SDK's own namespace.
- Fetched `Sources/MCP/Base/Transports/StdioTransport.swift` from
  `raw.githubusercontent.com/modelcontextprotocol/swift-sdk/main/...` directly: reads
  split incoming bytes on `\n` (`pendingData.firstIndex(of: UInt8(ascii: "\n"))`) into
  one message per line; writes append a trailing `\n` to every outgoing message
  (`messageWithNewline.append(UInt8(ascii: "\n"))`). No `Content-Length:` header
  mechanism anywhere in the file.
- `strings -a` on the binary: zero hits for `content-length` (case-insensitive) despite
  the binary containing plenty of other HTTP-framing-adjacent code for unrelated
  frameworks (CFNetwork). No positive evidence for header-framed JSON-RPC anywhere in
  the binary.

**Verdict:** `AGENT-LOOP.md` §1's assumption is correct as written. No correction
needed. The binary links the standard MCP Swift SDK's stdio transport verbatim; it was
not reimplemented in a way that could plausibly diverge from the SDK's own framing.

## 2. `tools/list` schema shapes — PARTIALLY CONFIRMED, exact types/required flags STILL-UNKNOWN

**What's confirmed:** the argument _names_ `docs/CUA-RUNTIME.md` §1's table lists are
real, present verbatim as strings in the binary (not just in Clicky's skill docs):
`pid`, `bundle_id`, `window_id`, `element_index`, `action`, `value`, `text`, `keys`,
`direction`, `amount`, `by`, `attributes`, `name`, `prompt`, `screenshot_out_file`.
These are consistent with either JSON Schema `properties` keys or Swift `CodingKeys`
raw values baked into the binary's Codable conformances (`CuaDriverCore` module
symbols reference `ClickEvent.CodingKeys` etc.) — either way, they're the actual wire
vocabulary, not documentation-only names.

**What's still unknown:** no literal `inputSchema`/`"type":"object"`/`"required":[...]`
JSON blobs exist anywhere in the binary as strings — schemas are built programmatically
(Swift value builders / `JSONSchema`-style constructors), not baked in as string
literals `strings` can recover. That means:

- **Types** (is `element_index` an integer, a string, or does the schema accept both?)
  are not recoverable statically.
- **Required vs. optional** status per field is not recoverable statically.
- These can only be confirmed by an actual `tools/list` round trip against a running
  server — which this task's boundaries forbid.

**One useful negative result, corroborating item 3 below:** searching for coordinate-
shaped parameter names (`x`, `y`, `point`, `coordinates`, `css_selector`, `javascript`,
`urls`, `delay_ms`, `modifiers`) at `strings -a -n 2` (i.e. even 2-character strings)
found **none** of them in this binary, while every other table-row argument name from
§1 _was_ found. That absence is consistent with — though not proof of — those fields
being omitted from this build's schemas entirely rather than merely documented as
"blocked."

**Correction to `AGENT-LOOP.md`:** none to the design itself (it already treats
`inputSchema` as opaque JSON Schema passed through unmodified — `ToolSchema.input_schema:
serde_json::Value`, §2), but its "what I could not verify" section should keep this
open exactly as written; this task adds corroborating (not conclusive) evidence, not a
resolution.

## 3. Coordinate/drag tool block — CONFIRMED server-side, in this specific build

**This is the most load-bearing finding.** `nm` surfaces a distinct top-level Swift
module, `ClickyComputerUseRuntime` (separate from the upstream `CuaDriverCore` and
`CuaDriverServer` modules), containing a type `ToolPolicy` with:

- `ToolPolicy.registry() -> CuaDriverServer.ToolRegistry` — a **static factory that
  constructs the tool registry itself**, called from what `nm` shows as the binary's
  single async `@main`-style entry point (`_$s24ClickyComputerUseRuntimeyyYacfU_`).
  This registry is what a server (MCP or the daemon socket path — both consume a
  `ToolRegistry`) actually serves `tools/list`/`tools/call` from.
- A private static `enabledToolNames` set (mangled: `...ToolPolicyO07enabledE5Names...`)
  — an **allowlist gating which tools `registry()` includes at all.**
- `elementOnlyClickNames` and an `elementOnlyClickHandler(wrapping: CuaDriverServer...)`
  function that **wraps** the underlying `click`/`right_click` handler before
  registration — i.e. even for tools that _are_ exposed, their handler is intercepted
  and re-validated by Clicky's own code before `CuaDriverCore`'s implementation ever
  runs.
- A parallel `browserForegroundGuardedNames` / `browserForegroundGuardHandler` pair
  doing the same handler-wrapping trick for a different concern (keeping the browser's
  actual foreground tab in sync with the addressed one) — same mechanism, evidence the
  wrapping approach is this build's general pattern for policy enforcement, not a
  one-off.

**Verdict:** the block is **server-side, compiled into this specific binary**, via a
Clicky-authored `ToolPolicy` layer that sits between the upstream `CuaDriverServer`
registry mechanism and whatever transport (MCP stdio or the daemon socket) ends up
serving it. It is not merely a runtime config flag (`get_config`/`set_config` in §1's
table) that a plain build would need to discover and set — it's a compile-time
allowlist plus handler-wrapping, baked into the `ClickyComputerUseRuntime` module.

**The correction `AGENT-LOOP.md` needs is about _which binary Astro bundles_, not about
the design's own logic.** `docs/CUA-RUNTIME.md` §2 already flagged this precisely:
_"blocked in HeyClicky... not missing upstream capability"_ — this task's binary
evidence confirms that statement literally: the enforcement lives in a Clicky-specific
wrapper module, not in vanilla `trycua/cua` upstream source. Concretely:

- If Astro bundles **this exact Clicky-labeled binary** (or one built the same way,
  with the same `ToolPolicy` wrapper), the server-side guarantee AGENT-LOOP.md's §4
  refusal argument leans on partially exists independently of Astro's own client-side
  filter (§3) — genuine defense in depth.
- If Astro instead builds **plain upstream `trycua/cua` `libs/cua-driver`** (per
  `docs/CUA-RUNTIME.md` §3's "concrete first-implementable step" 1, which explicitly
  says to clone and build from `github.com/trycua/cua` directly, _not_ to reuse the
  Clicky binary), there is **no evidence upstream's own `CuaDriverServer` module
  contains this `ToolPolicy` allowlist/wrapper at all** — the evidence puts it in a
  separate `ClickyComputerUseRuntime` module layered on top. In that case
  AGENT-LOOP.md's §3 client-side `filter_exposed_tools`/`validate_before_call` become
  the **only** defense, not defense-in-depth on top of an already-safe server. This
  matters because §3's own doc comment currently reads as hedging ("Astro applies the
  same restriction independently rather than trusting that every `cua-driver` build
  already has it compiled in") — that hedge should be strengthened from "might not
  have it" to "plain upstream builds affirmatively do not have it, based on this
  binary's module boundary" — i.e. Astro's client-side filter is not optional
  belt-and-suspenders, it is load-bearing on its own unless Astro specifically
  reuses/reimplements the `ToolPolicy` wrapper pattern.

## 4. `async_trait` / `tokio_util` — CONFIRMED absent as direct deps; versions identified

`grep` of `src-tauri/Cargo.toml` finds no `async-trait` or `tokio-util` entries under
`[dependencies]` (only `tokio = "1.43.0"` as a normal dep, plus a `dev-dependencies`
tokio with extra features for test-only local-socket servers). Confirmed absent.

**However:** both crates are already present _transitively_ in `Cargo.lock`, resolved
via other dependencies (`async-trait 0.1.89` — pulled in by, among others, `zbus`;
`tokio-util 0.7.18`). This means adding them as direct dependencies at those same
versions (`async-trait = "0.1.89"`, `tokio-util = { version = "0.7.18", features =
["rt"] }` for `CancellationToken`) should resolve to the exact versions already in the
lockfile with **no new version conflicts** — cargo will reuse the existing resolution
rather than pull in a second copy. (Not verified by an actual `cargo check` run beyond
what this task's boundaries allow without `HANDY_FORCE_AI_STUB=1`; see "what I could
not verify.")

**One additional, unprompted but directly relevant finding:** `cua_driver.rs` currently
imports `std::process::{Child, ChildStdin, ChildStdout, Command, Stdio}` — the
_synchronous_ stdlib process types, not `tokio::process`'s async equivalents.
`AGENT-LOOP.md` §1's `McpClient::spawn(stdin: ChildStdin, stdout: ChildStdout)` and its
reader/writer tasks (`tokio::io::BufReader::lines()` on `ChildStdout`, an async write to
`ChildStdin`) only compile if those are `tokio::process::{ChildStdin, ChildStdout}`,
which implement `AsyncWrite`/`AsyncRead`. **Correction needed:** either (a)
`cua_driver.rs` must switch from `std::process::Command` to `tokio::process::Command`
so `take_stdio()` hands out the async-capable types `McpClient` needs (the smaller,
more consistent fix — everything else about `take_stdio()`'s `Option::take()` semantics
carries over unchanged), or (b) `McpClient` must bridge the std (blocking) pipes into
async tasks itself, e.g. via `tokio::task::spawn_blocking` loops writing into
channels — more code, no upside. (a) is the one this task recommends, but the actual
choice is unmade — `AGENT-LOOP.md` §1 should record this explicitly rather than
silently assuming `ChildStdin`/`ChildStdout` are already tokio's.

## 5. LFM2.5-VL's Pythonic tool-call format vs. `InferenceEngine` — trait signature is fine as designed; two smaller gaps to record

**The trait does not need to change to own parsing — it already does, by construction.**
`InferenceEngine::generate(&self, messages, tools) -> Result<EngineTurn, EngineError>`
returns `EngineTurn`, an _already-parsed_ enum (`ToolCalls(Vec<ToolCallRequest>)` /
`FinalAnswer` / `ClarifyingQuestion`) — never a raw completion string. That means every
concrete engine implementation is necessarily responsible for turning whatever wire
format its model emits (Gemma's presumed JSON-object convention, or LFM2.5-VL's
`<|tool_call_start|>...<|tool_call_end|>`-wrapped Pythonic call-list per
`docs/LFM-VLM-EVAL.md` §3) into that same shared `EngineTurn`/`ToolCallRequest`
representation, entirely inside its own `generate()` body. The turn loop (`turn_loop.rs`)
and policy layer (`policy.rs`) never see engine-specific syntax either way. No signature
change is required for the trait to "absorb" a different tool-call syntax — that
absorption is exactly what having `generate()` return `EngineTurn` rather than `String`
already buys.

**Two real, smaller gaps worth recording (not blocking, not requiring a trait change):**

1. **`call_id` minting.** `ToolCallRequest.call_id: String` assumes every engine's
   native format carries an id per call. LFM2.5-VL's Pythonic list-of-calls format (per
   the model card's define→call→execute→respond loop, as described in
   `docs/LFM-VLM-EVAL.md` §3) is not confirmed to include per-call ids the way e.g. an
   OpenAI-style `tool_calls[].id` does — a bare Python-list-of-calls has no obvious slot
   for one. If it doesn't, the LFM engine implementation must synthesize its own
   `call_id` (e.g. `format!("{step}-{index}")`) purely to satisfy the shared struct;
   this is a one-line detail inside that engine's `generate()`, not a design defect, but
   `AGENT-LOOP.md` §2 should say so explicitly rather than silently assuming every
   engine's native format hands back an id for free.
2. **Interleaved prose + tool calls.** `EngineTurn` is exclusively one of `ToolCalls` /
   `FinalAnswer` / `ClarifyingQuestion` — a turn cannot currently carry both explanatory
   text _and_ tool calls together. Whether LFM2.5-VL's special-token format ever emits
   prose alongside a `<|tool_call_start|>` block in the same turn is not established by
   `docs/LFM-VLM-EVAL.md` (it documents the token wrapper and the Pythonic-list shape,
   not whether free text can precede/follow it) — **STILL-UNKNOWN**, not corrected here.
   If it turns out models routinely do this, `ToolCalls` would need an optional
   `preamble: Option<String>` field to avoid the engine impl silently discarding
   planning text the transcript (§6) would otherwise want to log. Flagging only; no
   evidence either way was found in this task.

## What I could not verify

- **Exact JSON Schema `type`/`required` shape per tool argument** (item 2). No literal
  schema blobs exist in the binary as recoverable strings; this needs a live
  `tools/list` call, which is out of this task's boundaries. `docs/AGENT-LOOP.md`'s own
  "what I could not verify" already says this and remains accurate.
- **Whether plain upstream `trycua/cua` source (not the Clicky-labeled binary) contains
  any equivalent of `ToolPolicy`'s allowlist/handler-wrapping.** This task inspected the
  compiled Clicky binary only, per its evidence-source list; it did not clone or read
  `github.com/trycua/cua`'s own `libs/cua-driver` source (that repo's actual layout/file
  names were not fetched — only inferred from the Swift doc-comment in
  `OpenClickyComputerUseRuntime.swift` citing it as the source reference). If upstream's
  own source is later read directly, this should be re-confirmed rather than assumed
  from module-boundary inference alone.
- **Whether adding `async-trait 0.1.89` / `tokio-util 0.7.18` as direct dependencies
  actually resolves cleanly** — reasoned from `Cargo.lock`'s existing transitive
  resolution, not verified by running `cargo check` (this task's boundaries permit that
  only under `HANDY_FORCE_AI_STUB=1`, and even then editing `Cargo.toml` to test it felt
  like scope creep beyond "establish the MCP surface without running anything" — left
  for the implementing task).
- **Whether `cua_driver.rs`'s `Command`→`tokio::process::Command` switch (§4) has any
  ripple effect on `CuaDriverClient`'s existing health-check/adopt-before-spawn logic**
  (item 39 in `docs/CUA-RUNTIME.md`'s plan) — not read in enough depth here to say; flagged
  as a correction, not a fully-scoped one.
- **LFM2.5-VL interleaved-prose-plus-tool-calls behavior** (§5.2) — no evidence found
  either way in `docs/LFM-VLM-EVAL.md` or elsewhere in this task's sources.
- **The daemon-socket vs. MCP-stdio code path split inside the binary** — `nm` shows
  both a `CuaDriverServer.DaemonServer` (Unix socket, `socketPath`/`pidFile`) and the
  MCP `StdioTransport` symbols coexisting in the same binary, and `ToolPolicy.registry()`
  is called once from the single `@main` entry point, which is consistent with both
  paths sharing one `ToolRegistry` — but this task did not trace the `mcp` CLI
  subcommand's dispatch far enough to prove the MCP path definitely uses the
  `ToolPolicy`-wrapped registry rather than some other one. Treat item 3's verdict as
  strong (module-boundary + single-entry-point evidence) rather than absolutely proven.
