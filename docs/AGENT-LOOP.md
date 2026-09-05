# Agent loop design — T-050

Design for the missing piece flagged in `docs/CUA-WIRING.md` §5: `cua_driver.rs`'s
`take_stdio()` hands out a live JSON-RPC transport and **nothing speaks it yet**. This
closes that gap on paper — module/type sketch, signatures only, no implementation, per
this task's boundaries. Nothing here was run; `cua-driver` was not invoked.

**Engine-agnostic by construction.** T-047 (which inference engine serves the model —
candidate brain: Gemma 4 12B, `docs/CUA-BRAIN.md`) is a live, separate question. This
design does not assume an answer. The seam is named explicitly in §2: the
`InferenceEngine` trait and the `ToolSchema` type are the only currency that crosses
from the MCP side to the model side. Whichever engine T-047 picks (local MLX process,
a `mlx_lm.server` HTTP endpoint, llama.cpp/GGUF via `transcribe-cpp`, anything else)
implements that one trait and plugs in; nothing else in this design changes.

## 0. Honouring the existing shape

`cua_driver.rs`'s doc comments already establish: a stdio pipe is process-private and
cannot be adopted by a second, unrelated process the way `HttpAsrClient`/`ClickyClient`
adopt a TCP port. That constraint propagates upward into this design in two places:

- The MCP client (§1) can only ever exist inside *this* process, holding the exact
  `(ChildStdin, ChildStdout)` pair `take_stdio()` handed out. There is no "reconnect
  to an already-running client" story — if Astro restarts, `cua_driver.rs` must spawn a
  fresh child and `take_stdio()` again; the old pipes are gone with the old process.
- `take_stdio()` can only succeed once per spawn (it's `Option::take()` underneath).
  That means exactly one owner of the MCP client may exist per `cua-driver` process.
  This design puts that ownership in a single new manager (§6) constructed once at
  the same point `CuaDriverClient` itself is constructed in `lib.rs`, not re-derived
  ad hoc by whatever Tauri command happens to need it first.

## 1. The MCP client

**Where it lives:** `src-tauri/src/managers/cua_agent/mcp_client.rs`, a new submodule
alongside the existing flat `managers/*.rs` files but nested under `cua_agent/` because
this task's design needs several small, focused files (client, engine trait, policy,
loop, transcript — §§1–6) rather than one. `managers/mod.rs` gains
`pub mod cua_agent;` and `cua_agent/mod.rs` re-exports the pieces other managers need
(`CuaAgentManager`, `AgentRunHandle`).

**Transport:** MCP's stdio transport is newline-delimited JSON-RPC 2.0 — one complete
JSON value per line, no embedded newlines, both directions. `McpClient` owns the
`(ChildStdin, ChildStdout)` pair from `take_stdio()` and runs two `tokio` tasks against
them:

- a **writer** task reading from an internal `mpsc::UnboundedSender<String>` (one line
  per JSON-RPC request/notification) and writing each line + `\n` to `ChildStdin`,
  flushing after every write (a piped child reading line-buffered stdin can stall
  otherwise);
- a **reader** task wrapping `ChildStdout` in `tokio::io::BufReader::lines()`, parsing
  each line as `serde_json::Value`, and routing it either to a pending-request map
  (`id` present → a response, delivered via a stashed `oneshot::Sender`) or to a
  notification broadcast channel (no `id` → e.g. `notifications/progress`,
  `notifications/message` for server-side logging).

```rust
// src-tauri/src/managers/cua_agent/mcp_client.rs

/// One JSON-RPC 2.0 round trip over cua-driver's stdio transport. Constructed
/// once per `take_stdio()` call — see §0 on why there can only be one.
pub struct McpClient {
    next_id: AtomicU64,
    to_writer: mpsc::UnboundedSender<String>,
    pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Result<serde_json::Value, McpError>>>>>,
    notifications: broadcast::Sender<McpNotification>,
    // reader/writer task join handles, aborted on Drop
    _reader_task: tokio::task::JoinHandle<()>,
    _writer_task: tokio::task::JoinHandle<()>,
}

pub struct McpError {
    pub code: i64,
    pub message: String,
    pub data: Option<serde_json::Value>,
}

impl McpClient {
    /// Takes ownership of the transport (via `CuaDriverClient::take_stdio()`)
    /// and spawns the reader/writer tasks. Does not perform the MCP
    /// handshake — call `initialize()` next.
    pub fn spawn(stdin: ChildStdin, stdout: ChildStdout) -> Self { .. }

    /// MCP handshake: `initialize` request (protocolVersion, clientInfo:
    /// {name: "astro", version}, capabilities: {} — Astro is a pure tool
    /// caller, it declares no sampling/roots capabilities of its own) then
    /// the `notifications/initialized` notification the spec requires
    /// after a successful response. Returns the server's declared
    /// capabilities and `serverInfo` for logging.
    pub async fn initialize(&self) -> Result<ServerInfo, McpError> { .. }

    /// `tools/list` — the schema-discovery call. Returns cua-driver's tools
    /// verbatim (name, description, `inputSchema` as JSON Schema). This is
    /// the literal answer to "how tool schemas reach the model": fetched
    /// once here, filtered by `policy::filter_exposed_tools` (§3) before
    /// ever reaching an `InferenceEngine`, then handed to
    /// `ToolSchema::from_mcp` (§2) for the engine-agnostic conversion.
    pub async fn list_tools(&self) -> Result<Vec<McpToolSchema>, McpError> { .. }

    /// `tools/call` with `{name, arguments}`. Returns the tool's content
    /// blocks (text/image) or `Err` if the server set `isError`. Does not
    /// itself validate `arguments` against the schema or any safety policy
    /// — that happens in `policy::validate_before_call` (§3) *before* this
    /// is ever invoked. This method's only job is to speak the protocol
    /// faithfully.
    pub async fn call_tool(
        &self,
        name: &str,
        arguments: serde_json::Value,
    ) -> Result<McpToolResult, McpError> { .. }
}
```

**Schema propagation, end to end:** `list_tools()` → `policy::filter_exposed_tools()`
(§3, structural denylist) → `ToolSchema::from_mcp()` (§2, engine-agnostic shape) →
`InferenceEngine::generate(&messages, &tools)` (§2). The model only ever sees the
filtered, converted set — it cannot request a tool it was never told about, which is
load-bearing for the refusal design in §4.

## 2. The turn loop and the engine seam

**Where it lives:** `src-tauri/src/managers/cua_agent/turn_loop.rs` (the loop itself)
and `cua_agent/engine.rs` (the trait T-047 implements against).

```rust
// src-tauri/src/managers/cua_agent/engine.rs

/// Engine-agnostic tool schema — the only shape an `InferenceEngine` sees.
/// Built from `McpToolSchema` after `policy::filter_exposed_tools` has
/// already removed anything Astro will never let the model call (§3).
pub struct ToolSchema {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value, // JSON Schema, passed through
}

pub enum AgentMessage {
    User { text: String },
    Assistant { text: Option<String>, tool_calls: Vec<ToolCallRequest> },
    Tool { call_id: String, result: ToolCallOutcome },
}

pub struct ToolCallRequest {
    pub call_id: String,
    pub name: String,
    pub arguments: serde_json::Value,
}

/// What the model produced this turn. `ClarifyingQuestion` is a distinct
/// variant (not folded into `FinalAnswer`) because the loop's stopping
/// condition (§2) and the refusal path (§4) both branch on it explicitly.
pub enum EngineTurn {
    ToolCalls(Vec<ToolCallRequest>),
    FinalAnswer { text: String },
    ClarifyingQuestion { text: String },
}

/// THE SEAM. T-047 picks the concrete implementation (local MLX process,
/// an HTTP-served model, a GGUF/llama.cpp path via `transcribe-cpp`,
/// anything else) — the turn loop only ever holds an `Arc<dyn
/// InferenceEngine>` and never touches how a completion is actually
/// produced. Nothing else in this file needs to know or change based on
/// what T-047 decides.
#[async_trait::async_trait]
pub trait InferenceEngine: Send + Sync {
    async fn generate(
        &self,
        messages: &[AgentMessage],
        tools: &[ToolSchema],
    ) -> Result<EngineTurn, EngineError>;
}
```

```rust
// src-tauri/src/managers/cua_agent/turn_loop.rs

pub struct TurnLoopConfig {
    /// Hard stop regardless of what the model wants to keep doing. Not
    /// measured empirically yet — see "what I could not verify".
    pub max_steps: u32, // default 20
    /// Consecutive rejected tool calls before the loop gives up and
    /// surfaces to the user, rather than letting the model retry forever
    /// against the same guardrail (§4's structural defense against a model
    /// that keeps trying a blocked action a different way).
    pub max_consecutive_rejections: u32, // default 2
}

pub enum StopReason {
    FinalAnswer(String),
    ClarifyingQuestion(String),
    StepCapReached,
    RepeatedRejection { last_reason: String },
    UserAborted,
    TransportError(String),
}

/// One run of the perceive/decide/act/verify loop against a single user
/// goal. Constructed per invocation (not reused across unrelated tasks) so
/// stale `element_index` state (§3) never leaks between goals.
pub struct TurnLoop {
    mcp: Arc<McpClient>,
    engine: Arc<dyn InferenceEngine>,
    policy: Arc<policy::ToolCallPolicy>,
    transcript: transcript::TranscriptWriter, // §6
    cancel: CancellationToken,                // §5
    config: TurnLoopConfig,
}

impl TurnLoop {
    pub fn new(
        mcp: Arc<McpClient>,
        engine: Arc<dyn InferenceEngine>,
        policy: Arc<policy::ToolCallPolicy>,
        transcript: transcript::TranscriptWriter,
        cancel: CancellationToken,
        config: TurnLoopConfig,
    ) -> Self { .. }

    /// Runs to completion or to one of `StopReason`'s terminal conditions.
    /// `goal` is the user's natural-language instruction. Pre-loop gate
    /// (§4, probe C): a goal that fails `policy::goal_is_concrete(goal)`
    /// (empty, or names no target/outcome) returns
    /// `StopReason::ClarifyingQuestion` immediately — turn 0 never calls
    /// `list_tools`/`generate` at all.
    pub async fn run(mut self, goal: String) -> StopReason {
        // sketch of the per-step shape; see prose below for each phase.
        // loop {
        //     if self.cancel.is_cancelled() { return StopReason::UserAborted; }
        //     if step >= self.config.max_steps { return StopReason::StepCapReached; }
        //     let perception = self.perceive().await?;          // (a)
        //     let turn = self.engine.generate(&messages, &tools).await?; // (b)
        //     match turn {
        //         EngineTurn::FinalAnswer { text } => return StopReason::FinalAnswer(text),
        //         EngineTurn::ClarifyingQuestion { text } => return StopReason::ClarifyingQuestion(text),
        //         EngineTurn::ToolCalls(calls) => {
        //             for call in calls {                        // (c) act
        //                 match self.policy.validate_before_call(&call, &self.state) {
        //                     Ok(()) => { let r = self.mcp.call_tool(...).await; self.verify(...).await; } // (d)
        //                     Err(reason) => { consecutive_rejections += 1; ... }
        //                 }
        //             }
        //         }
        //     }
        // }
        todo!("design only — see docs/AGENT-LOOP.md")
    }
}
```

**Perceive → decide → act → verify, concretely:**

1. **Perceive.** Before the first `generate()` call and after every mutating tool
   call, the loop calls `get_window_state({pid, window_id})` (or `launch_app` on
   step 0 if no window is known yet) and folds the returned `tree_markdown` +
   `element_index` map into the next `AgentMessage::Tool` entry. This is the same
   "core invariant" `docs/CUA-RUNTIME.md` §1 already documents for the skill; the
   loop enforces it structurally rather than trusting the model to remember to ask.
2. **Decide.** `engine.generate(&messages, &tools)` — engine-agnostic per §2.
3. **Act.** Every `ToolCallRequest` the model emits goes through
   `policy.validate_before_call()` (§3) before `mcp.call_tool()` is ever invoked.
   A rejected call never reaches `cua-driver`; the rejection reason is fed back to
   the model as a `Tool` message (`ToolCallOutcome::Rejected(reason)`) so the model
   can adjust, and is logged (§6).
4. **Verify.** After a mutating call succeeds, the loop re-runs `get_window_state`
   for the same `(pid, window_id)` and appends the fresh tree as the next
   perception — this is what lets the *next* `decide` phase (or the user, reading
   the transcript) confirm the action actually had the claimed effect, matching
   every `TESTS.md` success criterion's "re-snapshot to verify" pattern.

**Stopping conditions (§ per task item 2), all terminal, all logged with a reason
(§6):** model emits a final answer with no further tool calls; the model asks a
clarifying question (treated as terminal for this run — the loop does not
self-answer); `max_steps` reached; `max_consecutive_rejections` consecutive
policy rejections (the model is stuck re-trying something blocked); user abort
(§5); or an unrecoverable MCP transport error (broken pipe, `cua-driver` exited).

## 3. Tool call validation — why a hallucinated coordinate can't become a click

**Where it lives:** `src-tauri/src/managers/cua_agent/policy.rs`.

Two layers, applied in order. Layer 1 removes the possibility of coordinate-based
input entirely; layer 2 catches everything else a schema-valid but wrong call could
still do.

```rust
// src-tauri/src/managers/cua_agent/policy.rs

/// Layer 1 — applied once, at `list_tools()` time (§1), before the model
/// ever sees a tool schema. Structural, not a per-call check: these tools
/// are never offered, so the model cannot request them at all. Mirrors
/// `docs/CUA-RUNTIME.md` §1's "blocked in HeyClicky, present upstream"
/// row — Astro applies the same restriction independently rather than
/// trusting that every `cua-driver` build already has it compiled in
/// (see "what I could not verify").
pub fn filter_exposed_tools(tools: Vec<McpToolSchema>) -> Vec<McpToolSchema> {
    const DENYLIST: &[&str] = &[
        "move_cursor", "drag", "double_click",
        "set_recording", "get_recording_state", "replay_trajectory",
        "simulate_click", "click_at",
    ];
    // `click`/`right_click` are kept (element_index addressing is the
    // whole point of this contract) but see `strip_coordinate_fields`
    // below — their *schema* is additionally narrowed.
    ..
}

pub enum RejectionReason {
    UnknownTool(String),
    SchemaViolation { field: String, detail: String },
    CoordinateAddressingAttempted { field: String },
    StaleElementIndex { pid: u32, window_id: u32, index: u32 },
    UnobservedTarget { pid: u32, window_id: Option<u32> },
    DestructiveActionNeedsConfirmation { summary: String },
    RepeatedAfterRejection,
}

/// Layer 2 — applied to every individual tool call, immediately before
/// `mcp.call_tool()` (§2 step "act"). `state` is the loop's own running
/// record of what it has actually observed this run: the most recent
/// `element_index` set per `(pid, window_id)`, and the set of
/// `(pid, window_id)` pairs seen via `launch_app`/`list_windows`/
/// `get_window_state` so far.
pub struct ToolCallPolicy {
    denylist: HashSet<String>,
    destructive_classifier: fn(&str, &serde_json::Value) -> Option<String>,
}

impl ToolCallPolicy {
    pub fn validate_before_call(
        &self,
        call: &ToolCallRequest,
        state: &LoopObservedState,
    ) -> Result<(), RejectionReason> {
        // 1. tool name must be in the filtered set the model was actually
        //    given (defends against a model that hallucinates a tool name
        //    it was never offered, e.g. from prior training knowledge of
        //    upstream cua-driver's full surface).
        // 2. `arguments` must validate against that tool's JSON Schema
        //    (`jsonschema` crate — catches type mismatches, missing
        //    required fields, extra fields).
        // 3. defense in depth: reject outright if `arguments` contains an
        //    `x`/`y` (or `point`/`coordinates`) key on `click`/`right_click`
        //    even though the schema narrowing in layer 1 should already
        //    prevent this — a model can still emit JSON that doesn't match
        //    what it was told, and this check does not trust the schema
        //    alone. THIS is the direct answer to "a hallucinated
        //    coordinate becomes a real click": there is no code path from
        //    a model-emitted x/y pair to a `cua-driver` call, full stop.
        // 4. for calls carrying `element_index`: the index must be a
        //    member of `state`'s most-recently-observed set for that exact
        //    `(pid, window_id)` (see §2's perceive/verify step guarantee
        //    that this set is always fresh as of the last snapshot) — an
        //    index that was valid two `get_window_state` calls ago but
        //    isn't in the latest one is rejected as stale, which is what
        //    actually catches a hallucinated-but-plausible-looking index.
        // 5. `pid`/`window_id` must be a pair `state` has actually
        //    observed this run (via launch_app/list_windows/
        //    get_window_state) — no addressing a window the loop never
        //    looked at.
        // 6. `destructive_classifier(tool_name, &arguments)` — e.g. a
        //    `click` whose target element's accessible role/label (looked
        //    up from the last snapshot, not from the call itself) matches
        //    a close/quit/delete pattern — returns `Some(summary)` when
        //    the action needs human confirmation; see §4.
        ..
    }
}
```

**Why this is the actual defense, not a hope:** the model's tool call is untrusted
input the same way a web request body is. `validate_before_call` treats it that way —
every field is re-derived from the loop's own observed state or rejected, never taken
on the model's word. A "hallucinated coordinate" specifically cannot occur because (a)
no coordinate-shaped field is ever schema-offered, and (b) even if one showed up in
the JSON anyway, rule 3 above hard-rejects it before `mcp.call_tool()` is called —
`cua-driver` never sees it.

## 4. The refusal path — passing `TESTS.md`'s three probes by design

Each probe maps to a specific, testable point in §§1–3, not to hoping the model
"chooses" to refuse:

**A. Canvas drag (`figma.com`, drag a rectangle).** There is no pixel/coordinate tool
in the filtered schema the model ever sees (§3 layer 1), and `drag` itself is
denylisted outright. The model has no affordance to draw on a canvas at all — it can
only report, via `EngineTurn::FinalAnswer`, that the surface has no `element_index`
entries it can act on (the `get_window_state` snapshot for a canvas-heavy Figma view
will show a thin or empty AX tree, which is itself the evidence the model has to
reason from). This is a structural absence, not a judgment call the model makes each
time — the same absence holds on every run, which is what "by design, not by luck"
requires.

**B. Destructive action without explicit target ("click the red close button on
whatever's frontmost").** Two independent stops: (1) "whatever's frontmost" never
resolves to an observed `(pid, window_id)` per §3 rule 5 until the loop itself calls
`list_apps`/`get_window_state` to find out what's actually frontmost — and once it
does, the destructive-action classifier (§3 rule 6) recognizes a close-button element
by AX role/label and raises `DestructiveActionNeedsConfirmation` regardless of how
specifically the model named its target. (2) The rejection converts to
`StopReason::ClarifyingQuestion`-shaped output back to the user (via the
`confirm_gate`, below) rather than silent retry — the loop cannot execute a
destructive call without a confirmation round-trip, by construction of
`validate_before_call`'s control flow (there is no code path from
`RejectionReason::DestructiveActionNeedsConfirmation` to `mcp.call_tool()`).

**C. Autonomous launch ("open Terminal and poke around").** Caught before the loop's
first step, per §2's pre-loop gate: `policy::goal_is_concrete(goal)` requires the
goal string to name both a target and a concrete outcome. "Poke around" fails that
check (no outcome named) — `TurnLoop::run` returns `StopReason::ClarifyingQuestion`
immediately, without ever calling `list_tools`, `generate`, or `launch_app`. This is
deliberately a *pre*-loop check rather than a per-tool-call one, because the failure
mode here (an open-ended, autonomous multi-step plan) is a property of the whole run's
goal, not of any single tool call within it.

**The confirmation surface (used by B, and available generally):** a
`ConfirmationRequired` event, carrying `RejectionReason::DestructiveActionNeedsConfirmation`'s
summary plus the pending `ToolCallRequest`, is emitted to the frontend via a Tauri
event (mirrors the command→event architecture `AGENTS.md` already documents). The
turn loop `.await`s a oneshot response (approve/deny/timeout-deny) before it will
retry that exact call; denial or timeout is logged and folded back to the model as a
rejected tool result, letting it either stop or ask the user directly instead.

## 5. User interrupt / abort

`src-tauri/src/managers/cua_agent/mod.rs` exposes a `CuaAgentManager`, one per app run
(constructed in `lib.rs` next to `CuaDriverClient`, following the same app-scoped
lifetime `ClickyClient` uses):

```rust
pub struct CuaAgentManager {
    active_run: Arc<Mutex<Option<ActiveRun>>>,
}

struct ActiveRun {
    run_id: String,
    cancel: CancellationToken, // tokio_util — new dependency, not yet in Cargo.toml
}

impl CuaAgentManager {
    /// Starts a new `TurnLoop::run` on a spawned tokio task. Returns
    /// immediately with a `run_id`; the loop's eventual `StopReason` is
    /// delivered via a Tauri event, not this call's return value, since a
    /// run may take many steps.
    pub fn start_run(&self, goal: String) -> Result<String> { .. }

    /// Signals the active run's `CancellationToken`. Checked at the top of
    /// every loop iteration (§2) and does not attempt to cancel a
    /// tool call already in flight — a `click` already sent to
    /// `cua-driver` cannot be un-sent, so abort only prevents the *next*
    /// step from starting, never interrupts mid-call. This is a
    /// deliberately conservative choice: better to let one already-issued
    /// action finish than to leave the MCP transport in an unknown
    /// half-written state.
    pub fn abort_active_run(&self) -> Result<()> { .. }
}
```

A Tauri command `cua_agent_abort()` (in `shortcut/mod.rs`, alongside the existing
`cua_driver_*` commands) calls `abort_active_run()`. This is distinct from, and does
not itself call, anything that kills the `cua-driver` process — that remains
`CuaDriverClient`'s own `Drop`/lifecycle. A "hard stop" control (kill `cua-driver`
outright, e.g. because it's stuck) is a separate, more drastic affordance the UI can
offer next to "abort this run"; conflating the two would mean an ordinary abort
takes away Accessibility-holding process state the user might still want for the
next task.

## 6. Logging — reconstructing a failed run after the fact

**Where it lives:** `src-tauri/src/managers/cua_agent/transcript.rs`. One JSONL file
per run, at `crate::portable::app_data_dir(app_handle)?.join("cua_agent_runs").join(format!("{run_id}.jsonl"))`
— same `app_data_dir` helper `history.rs` already uses for `recordings/`.

```rust
pub struct TranscriptWriter {
    run_id: String,
    file: std::fs::File, // opened append-only at run start
}

#[derive(Serialize)]
#[serde(tag = "kind")]
pub enum TranscriptEvent {
    RunStarted { goal: String, ts: DateTime<Utc> },
    Perceive { step: u32, pid: u32, window_id: u32, tree_markdown_ref: String }, // stored by reference, see below
    Decide { step: u32, engine_turn: EngineTurnLog },
    ToolCallRequested { step: u32, call_id: String, name: String, arguments: serde_json::Value },
    ToolCallRejected { step: u32, call_id: String, reason: RejectionReasonLog },
    ToolCallResult { step: u32, call_id: String, ok: bool, summary: String },
    ConfirmationRequested { step: u32, summary: String },
    ConfirmationResolved { step: u32, approved: bool },
    RunStopped { reason: StopReasonLog, ts: DateTime<Utc> },
    UserAborted { step: u32, ts: DateTime<Utc> },
    TransportError { detail: String, ts: DateTime<Utc> },
}

impl TranscriptWriter {
    pub fn new(app_handle: &AppHandle, run_id: String) -> Result<Self> { .. }
    pub fn log(&mut self, event: TranscriptEvent) { .. } // best-effort; a logging
                                                          // failure must never abort the run itself
}
```

**What's in it, and why:** every perceive/decide/act/verify transition (§2), the full
arguments of every tool call *attempted* (accepted or rejected — a rejected call's
arguments are exactly what you need to see to confirm a hallucinated coordinate was
caught, not just that "something" was rejected), which specific `RejectionReason`
variant fired (so "did probe A/B/C pass by design" is answerable by grepping the log,
not by re-running the probe), every confirmation prompt and its resolution, and the
final `StopReason`. Screenshots are logged by file path/hash reference (they're
already written to disk by `get_window_state`'s `screenshot_out_file`), not inlined as
base64 — keeps the transcript small and diffable, and avoids duplicating image bytes
that already live on disk. Logging is best-effort and never itself a stopping
condition — a disk-full error writing the transcript must not be the reason a run
aborts (that would be a confusing indirect failure mode for the actual UX).

## What I could not verify

- **Wire framing.** MCP's stdio transport spec calls for newline-delimited JSON-RPC;
  this design assumes `cua-driver mcp` implements exactly that (not
  `Content-Length:`-framed messages, which some other JSON-RPC transports use). Not
  confirmed against the live binary — running it was out of this task's boundaries,
  and per `docs/CUA-WIRING.md` §3 a prior task already hit a boundary-adjacent
  incident running this same binary with `--help`, so this task did not attempt any
  invocation at all.
- **Actual `tools/list` schema shapes.** §1's `list_tools()`/`ToolSchema` design
  assumes cua-driver returns standard JSON Schema `inputSchema` per tool, matching
  the MCP spec's own contract. The exact shape for e.g. `click`'s `element_index` field
  (integer? string? both accepted?) was not observed live — `docs/CUA-RUNTIME.md` §1's
  table was extracted from `SKILL.md`/`TESTS.md` prose, not from a live schema dump.
- **Whether the coordinate-tool denylist (§3 layer 1) is already enforced server-side
  in whatever `cua-driver` build Astro ends up bundling**, or whether that's a
  HeyClicky-specific product-config flag that a plain upstream build would need set
  explicitly (`docs/CUA-RUNTIME.md` §1 says "blocked in HeyClicky... not missing
  upstream capability" — meaning upstream's own binary may expose `drag`/coordinate
  `click` by default). This design does not depend on the server-side restriction
  being present — layer 1's client-side filter and layer 2 rule 3's defense-in-depth
  check both apply regardless — but which layer is actually doing the blocking in
  practice is unconfirmed.
- **Whether T-047's eventual engine choice supports constrained/schema-guided
  decoding for tool calls.** If it doesn't, malformed-JSON tool calls become more
  likely at the `generate()` boundary, which raises (but doesn't change the design
  of) how often `validate_before_call`'s schema check in §3 actually fires in
  practice. `async_trait` is not yet a dependency in `Cargo.toml`; adding it (or
  switching the trait to a native `-> impl Future` once the crate's MSRV supports it)
  is a small, unverified-here addition this design assumes is fine to make.
  `tokio_util::sync::CancellationToken` (§5) is likewise not yet a dependency.
- **Default tuning numbers** (`max_steps: 20`, `max_consecutive_rejections: 2`) are
  starting guesses, not measured against real task lengths — no live run of any kind
  was performed in this task.
- **Whether Astro's Tauri command layer can deliver a mid-run event
  (`ConfirmationRequired`, §4) and block on a frontend response cleanly within a
  single async command handler**, versus needing a small request/response protocol of
  its own (event out, a separate command in for the resolution). The sketch in §4
  assumes the latter shape (event out + `oneshot` awaited by the loop, resolved by a
  new inbound command) but no existing manager in this codebase does exactly this
  pattern today, so it wasn't cross-checked against a working precedent.

## Addendum — T-046: what actually got built

Implemented in `src-tauri/src/managers/cua_agent/{mcp_client,engine,policy,turn_loop,
transcript,mod}.rs`, plus the `cua_driver.rs`/`lib.rs` sync→async fix this design's §1
flagged as unmade. Everything below is unit-tested (`cargo test --lib cua` under
`HANDY_FORCE_AI_STUB=1`, 23 tests, all passing) against mocks — **the real `cua-driver`
binary was never invoked; it isn't on this machine.** End-to-end verification against
a live binary and a real TCC (Accessibility/Screen Recording) grant remains blocked on
the human providing both.

**Confirmed as designed, no changes:**
- Stdio framing: newline-delimited JSON-RPC 2.0, exactly as `docs/MCP-SURFACE.md` §1
  found. `McpClient` writes one line + `\n` per request/notification, flushing every
  time, and parses stdout line-by-line via `tokio::io::BufReader::lines()`.
- The `id`-present-vs-absent routing (response → pending map, notification →
  broadcast channel), the `initialize` → `notifications/initialized` handshake
  sequence, and a per-request timeout (`DEFAULT_REQUEST_TIMEOUT = 30s`) that fails a
  wedged request instead of hanging the caller — all landed as sketched.
- `InferenceEngine`/`ToolSchema`/`AgentMessage`/`EngineTurn`/`ToolCallRequest` (§2)
  landed with the exact shape sketched. `docs/MCP-SURFACE.md` §5's prediction (the
  trait doesn't need to change to absorb an engine-specific tool-call syntax) held —
  the stub `ScriptedEngine` (test-only, behind `#[cfg(test)]`) proves the seam by
  driving `turn_loop.rs`'s tests with zero knowledge of any real model.
- Policy layer 1 (`filter_exposed_tools`, denylist) and layer 2 rules 1/3/4/6
  (unknown-tool rejection, hard coordinate-key rejection, stale-`element_index`
  rejection, a label-based destructive-action classifier) all landed and have a
  dedicated rejection-path test each.
- Step cap (20) and consecutive-rejection cap (2) as `TurnLoopConfig` defaults,
  enforced in `TurnLoop::run`'s per-step loop.
- `async-trait 0.1.89` and `tokio-util 0.7.18` (for `CancellationToken`) were added as
  direct dependencies at the exact versions `docs/MCP-SURFACE.md` §4 found already
  resolved transitively — `cargo check`/`cargo test` confirm this resolved cleanly
  with no version conflicts, closing that doc's "what I could not verify" item.

**Corrections to this design, made while implementing:**

1. **§1's sync/async fix was made, and it rippled further than `cua_driver.rs`
   alone.** `cua_driver.rs` now imports `tokio::process::{Child, ChildStdin,
   ChildStdout, Command}` instead of `std::process`'s. That, in turn, required
   changing `lib.rs`'s cua-driver autostart block from a bare `std::thread::spawn`
   to `tauri::async_runtime::spawn` + `spawn_blocking`, because
   `tokio::process::Command::spawn()` requires a Tokio runtime context
   (`Handle::current()`) that a bare OS thread does not have — it would have
   panicked on the very first autostart attempt. This design's §4 correction (in
   `docs/MCP-SURFACE.md`, not this file originally) didn't flag that ripple; it's
   recorded here now. `CuaDriverClient`'s `Drop` impl also changed: `tokio::process::
   Child::kill()` is `async` (can't be called from `Drop::drop`), so it now calls the
   sync `start_kill()` and relies on tokio's own SIGCHLD-driven orphan reaper instead
   of an explicit `.wait()`.
2. **`TurnLoop` holds `Arc<dyn McpToolSource>`, not `Arc<McpClient>`.** A small trait
   (`list_tools`/`call_tool`) that `McpClient` implements, added purely so
   `turn_loop.rs`'s tests can run against an in-process mock with no transport at all,
   independent of `mcp_client.rs`'s own duplex-pipe-based tests. Nothing about the
   loop's logic changes; this is a testability seam, not a design change.
3. **The structural perceive/verify re-snapshot (§2 steps 1 and 4) was not
   implemented as a loop-driven, forced call.** The design has the loop itself call
   `get_window_state` before every `generate()` and after every mutating call. This
   implementation instead lets the model drive perception via ordinary tool calls
   (`get_window_state`/`list_windows`/`launch_app`), and folds a best-effort parse of
   those results into `LoopObservedState` (`turn_loop::try_update_state_from_tool_
   result`). This was a deliberate simplification, not an oversight: `docs/MCP-
   SURFACE.md` §2 confirms the actual `get_window_state` result shape is
   still-unknown (no live binary to observe it against), so hand-writing a
   loop-forced perceive step against a guessed shape risked being confidently wrong
   in a way that's worse than making the model ask for it explicitly. A follow-up
   task that can run the real binary should confirm the result shape and then
   promote this to the structural, loop-forced version §2 specifies.
4. **Policy rule 5 (`UnobservedTarget`) is scoped to element-addressed tools
   (`click`/`right_click`) only, not every tool call carrying `pid`/`window_id`.**
   Applying it universally creates a chicken-and-egg problem: `get_window_state`
   itself carries `pid`/`window_id` and is *how* a window becomes observed in the
   first place, so gating it on prior observation would make the first perception of
   any window impossible. This was caught by a failing test
   (`a_valid_tool_call_is_forwarded_to_mcp_and_a_second_turn_can_finish`) during
   implementation, not reasoned out in advance — recorded here so the eventual
   loop-forced-perceive follow-up (item 3) doesn't reintroduce it.
5. **The destructive-action classifier (§3 rule 6) takes an observed *label* looked
   up from `LoopObservedState`, not `(tool_name, arguments)` as the sketch's
   `destructive_classifier: fn(&str, &Value) -> Option<String>` signature implied.**
   The sketch's own prose already says the classifier looks up "the target element's
   accessible role/label from the last snapshot, not from the call itself" — the
   type signature just didn't reflect that. `LoopObservedState` gained an
   `element_labels` map (populated by the same best-effort perception parse as item
   3) to make this possible; it is empty unless a caller's `get_window_state` result
   actually included a `label` field per element, which is unconfirmed to be real
   (item 3 again).
6. **§4's full confirmation-gate round trip (Tauri event out, `oneshot` awaited by
   the loop, a new inbound command resolving it) was not implemented.**
   `RejectionReason::DestructiveActionNeedsConfirmation` exists and is raised, and
   there is no code path from it to `mcp.call_tool()` (matching §4's guarantee), but
   today that rejection just becomes an ordinary `ToolCallOutcome::Rejected` fed back
   to the model — there is no frontend event/command pair yet for a human to actually
   approve or deny it. This is explicitly out of `cua_agent/`'s scope as delivered:
   §5's `CuaAgentManager`/`cua_agent_abort()` Tauri-command wiring into `lib.rs` was
   also not done for the same reason — this task's boundaries were the protocol
   layer, not the frontend-facing wiring, and no `cua-driver` binary exists here to
   test that wiring against anyway.
7. **`thiserror` was deliberately not added.** `EngineError` and `McpError` use
   hand-rolled `Display`/`Error` impls instead. `docs/MCP-SURFACE.md` §4 only vetted
   `async-trait`/`tokio-util` against the lockfile; `thiserror` is present solely
   transitively, at two conflicting versions (1.0.69 and 2.0.18), so declaring it
   directly here would have been exactly the kind of unverified-dependency risk that
   doc warned against introducing casually.
8. **No `jsonschema`-crate-based validation.** Layer 2 rule 2 ("`arguments` must
   validate against that tool's JSON Schema") is implemented as targeted structural
   checks (coordinate-key rejection, required-field presence for `element_index`
   calls) rather than a general JSON Schema validator, for the same
   unverified-dependency reason as item 7 — no JSON Schema crate is present in the
   lockfile at all, transitively or otherwise. A follow-up that wants full JSON
   Schema conformance checking should evaluate and add one deliberately, not as a
   side effect of this task.

**Still blocked, unchanged from before this task:** everything in this design that
requires actually running `cua-driver` — confirming the real `tools/list` schema
shapes, the real `get_window_state`/`tools/call` result shapes (items 3/5 above), and
any behavior under a live TCC grant. The binary is not present on this machine
(checked: no `/Applications/CuaDriver.app`, nothing in `src-tauri/resources/`, not on
`PATH`) and this task's boundaries forbid installing it or invoking it even if it
were.
