# Harness architecture — a fast Rust backend, in design like Codex/Hermes/OpenClaw, with abilities like Clicky — T-084

Research + design only. No `.rs`/`.py` file was touched to produce this document. Everything below is
checked against code that exists on this branch, plus the primary-source graph of Clicky's own Swift
repo (`graphify-clicky` MCP) and web research on the three Rust-harness references, each marked
`[hard]` (verified against a primary source, URL given) or `[soft]` (plausible, not independently
confirmed — flagged as such rather than invented).

**The one-paragraph version:** Astro does not need a new Rust harness. It has one —
`src-tauri/src/managers/cua_agent/` — and it already gets the two hardest design calls right: a clean
`InferenceEngine` trait seam (proven by a real model swap, T-070, that touched zero lines outside one
new file) and AX-tree-only grounding (proven by _removing_ a pixel-coordinate disambiguator, T-067,
after it measured 32% in-box / 0% on small targets). What it is missing is not architecture, it is three
specific loop-engineering essentials that a companion Python harness (`server/harness/`, T-073) already
implements and unit-tests: retry+backoff, a token budget, and context compaction. Port those three into
`turn_loop.rs`. Do not merge the two loops — they serve different jobs and should stay separate. Take
exactly one interaction idea from Clicky (point-and-explain, read-only) and refuse everything about its
grounding and its cloud dependency, both of which conflict directly with decisions Astro has already
made and shipped code against.

---

## 1. The three references, studied for the design lesson

### 1.1 OpenAI Codex CLI — `[hard]`

Rewritten from TypeScript to Rust between April 2025 and early 2026; the workspace (`codex-rs/`) is
now ~70 crates, ~95.7% Rust
([codex.danielvaughan.com](https://codex.danielvaughan.com/2026/03/28/codex-rs-rust-rewrite-architecture/),
[OpenAI's own writeup](https://openai.com/index/unrolling-the-codex-agent-loop/)). Layered principle:
several thin front ends (interactive TUI, non-interactive `exec`, an `app-server` daemon for IDE
integration) all converge on one shared engine crate (`codex-core`) that owns the turn-based agent
loop, tool dispatch through a tool router, the approval pipeline, and context compaction as first-class
concerns inside the core, not bolted on by each front end separately. The loop is event-driven: the TUI
subscribes to events emitted by the core and never calls into it synchronously
([SWE Quiz summary](https://www.swequiz.com/articles/openai-codex-architecture)).

**Design lesson, not a feature list:** one core engine, many thin front ends, and a strict
event-out/command-in boundary between the UI and the loop so the loop never blocks on a renderer. This
is not a new idea for Astro — `CuaAgentManager` already does exactly this (`tauri::async_runtime::spawn`
runs the loop, completion arrives as a `CuaAgentRunFinished` _event_, not a return value) — Codex is
confirmation that the shape Astro already chose is the shape the highest-profile Rust agent harness
converged on independently. The lesson to actually act on is **context compaction living inside the
core engine as a first-class concern**, which is exactly the essential Astro's `turn_loop.rs` is
missing (§3, §4).

### 1.2 Hermes (Nous Research) — `[hard]`

An open-source, local-first autonomous agent; Rust rewrite reported at 110,000+ LOC, 1,428 tests, 17
crates, ~16MB single binary, 10 LLM providers, 30+ tools, 17 platform adapters, "zero dependencies"
marketing framing, MIT license, no telemetry
([hermes-agent-rs](https://github.com/Lumio-Research/hermes-agent-rs),
[hermes-agent.org](https://hermes-agent.org/)). The headline architectural fact worth taking seriously
is the **10-provider LLM abstraction as the actual product moat** — the loop and tools are stable, the
provider seam is where all the swapping happens — plus **single static binary** as the distribution
story (relevant to Astro's own `bun run build:macos` single-app-bundle constraint).

**Design lesson:** the provider/engine trait is the single most valuable abstraction in the whole
system, worth protecting above almost everything else. Astro already has this (`InferenceEngine`,
`llm_client::send_chat_completion_with_schema`) and the ASTRO-RD doc (Appendix B §B.4) already names it
correctly: a brain swap is "a `base_url` change, not new code." Hermes is external confirmation this is
the right thing to keep clean, not a new pattern to adopt.

### 1.3 OpenClaw — `[soft]` on the framing, `[hard]` on what it actually is

Important correction to the task's framing: OpenClaw is not a Codex/Hermes-style agent _loop_. It is a
**security firewall that sits in front of any coding agent's tool calls** — "inspect, block, and audit
every tool call before it executes," 35 built-in rules (regex/keyword/template), Enforce-vs-Monitor
modes, a transparent proxy in front of Anthropic/OpenAI/Gemini APIs, real-time alerts, a rule dashboard
([HN launch](https://news.ycombinator.com/item?id=46854108),
[sparkishy/openclaw-harness](https://github.com/sparkishy/openclaw-harness),
[The New Stack: "OpenClaw and Hermes agree on what an agent is, disagree on what controls it"](https://thenewstack.io/openclaw-hermes-agent-harness/)).

**Design lesson:** the industry has independently converged on "a policy layer that inspects every tool
call before it executes, separate from the model that proposed it" as the safety primitive for agentic
tool use. That is not new information for Astro — `policy.rs` already _is_ this, in two layers
(structural denylist at `tools/list` time, runtime `validate_before_call` per call), and it already
predates this research task. OpenClaw is useful as an argument for why `policy.rs` must never be
weakened or treated as redundant with anything the model or the MCP server claims to enforce
(`policy.rs:12-17` already states this as a documented assumption) — external validation of a decision
already made, not a new one.

---

## 2. Clicky's abilities, from the primary source (`graphify-clicky`)

Clicky is Farza's app; the indexed source lives under `leanring-buddy/` (735 nodes, 1459 edges, 34
communities, 95% extracted-confidence). Queried directly via `graph_stats`, `god_nodes`, and
`query_graph` rather than reconstructed from memory. God nodes: `CompanionManager` (63 edges, the
central orchestrator), `BuddyDictationManager` (48 edges), three separate STT session classes
(`AssemblyAIStreamingTranscriptionSession`, `OpenAIAudioTranscriptionSession`,
`AppleSpeechTranscriptionSession`), `BlueCursorView`/`CompanionPanelView`/`OverlayWindowManager`
(overlay UX), `ClickyAnalytics`, `LocalModelAPI`, `ElementLocationDetector`.

What the graph shows Clicky actually does, concretely:

| ability                                  | mechanism (from the graph)                                                                                                                                            | grounding / dependency                                                                                                                          |
| ---------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| Push-to-talk dictation                   | `BuddyDictationManager` + `BuddyStreamingTranscriptionSession`, three swappable STT backends                                                                          | Apple on-device, or OpenAI/AssemblyAI cloud, per session type                                                                                   |
| "What am I looking at" / point-at-target | `CompanionManager.sendTranscriptToClaudeWithScreenshot()` → `ElementLocationDetector.callComputerUseAPI()` → `.parseCoordinateFromResponse()` returns a raw `CGPoint` | **Cloud** (a "computer use API," almost certainly Anthropic's `computer_20251124`-class tool) **and pixel coordinates**, not a labelled element |
| Cursor overlay pointing at the answer    | `OverlayWindowManager`, `BlueCursorView`, `setClickyCursorEnabled()`                                                                                                  | local UI only — this part is cheap and portable                                                                                                 |
| Optional local vision fallback           | `LocalModelAPI` (`analyzeImage`/`analyzeImageStreaming`), a `CompanionVisionModelClient` subclass                                                                     | on-device, but explicitly a fallback path, not the default                                                                                      |
| Voice replies                            | `ElevenLabsTTSClient`                                                                                                                                                 | **cloud**                                                                                                                                       |
| Permission onboarding                    | `WindowPositionManager` (`hasAccessibilityPermission`, `requestAccessibilityPermission`, `openAccessibilitySettings`), `.accessibilityPermissionRow`                  | local, OS-level                                                                                                                                 |
| Screen capture                           | `CompanionScreenCaptureUtility.captureAllScreensAsJPEG()` via `ScreenCaptureKit`                                                                                      | on-demand, local                                                                                                                                |

**This confirms, from primary source rather than the earlier HANDOFF-era note, exactly the conflict the
task asked to surface explicitly: Clicky's core "point at the thing" ability is pixel-coordinate output
from a cloud vision API (`callComputerUseAPI` → `CGPoint`), and its voice-out is cloud TTS.** Both
directly violate two things Astro has already decided and shipped code against: fully on-device, ever
(`docs/PROJECT-SUMMARY.md` §0: "no cloud ASR or TTS path was ever proposed or accepted"), and AX-tree +
set-of-mark addressing, never raw coordinates (HARNESS-PLAN §7 decision 4, and `element_resolution.rs`'s
own T-067 history of _removing_ a pixel-hint disambiguator after it measured badly). Nothing about
Clicky's grounding path is adoptable as-is; only the interaction shape is worth taking, reimplemented on
Astro's own AX+SoM stack.

**Top 3 abilities worth taking, all re-grounded on Astro's own stack:**

1. **Point-and-explain, read-only ("coach mode").** The _shape_ — "what am I looking at / what should I
   click" as a single-shot question that returns a labelled answer plus a visual indicator — is a good,
   cheap, low-risk interaction mode. Take the shape, refuse the mechanism: resolve the target through
   `element_resolution.rs` (AX tree, label match) instead of `callComputerUseAPI`'s pixel point, and
   never let this mode call a tool — it only answers and points the cursor overlay, exactly the
   Coach-vs-Act split HARNESS-PLAN §5.5 already specifies.
2. **The cursor/overlay UX itself** (`OverlayWindowManager`, `BlueCursorView`) — portable as-is, it is
   pure local UI. Worth an afternoon regardless of which brain is behind it.
3. **Permission-state introspection as first-class UI**, not a settings-page afterthought —
   `WindowPositionManager`'s accessibility-permission row pattern is a good reference for the
   Accessibility/Screen-Recording/Screen-Content/Mic grant rows the HARNESS-PLAN's hands sidecar (§5.2)
   will need anyway.

Explicitly **not** taken: the cloud vision computer-use call, cloud TTS, and the implicit trust that a
pixel point is a safe click target — Astro's own measurement (T-064/T-067) already showed that path
fails on exactly the small-target cases that matter.

---

## 3. What Astro already has in Rust, and how close it is

`src-tauri/src/managers/cua_agent/` (5,677 LOC across 11 files) is a working, unit-tested agent loop,
not a design sketch. Read in full for this task (turn_loop.rs, engine.rs, policy.rs, transcript.rs,
mcp_client.rs, tool_call_parser.rs, element_resolution.rs, manager.rs, lfm_engine.rs, gemma_engine.rs).

| loop-engineering essential    | present in `turn_loop.rs`?            | detail                                                                                                                                                                                                                                                                                |
| ----------------------------- | ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Step cap                      | **Yes**                               | `TurnLoopConfig::max_steps`, default 20 (`turn_loop.rs:51,60`); overflow → `StopReason::StepCapReached`                                                                                                                                                                               |
| N-consecutive-rejection abort | **Yes**                               | `max_consecutive_rejections`, default 2 (`turn_loop.rs:53-54,61`); counter resets on any accepted call; hit → `StopReason::RepeatedRejection`, proven by a test that asserts zero `mcp.call_tool` invocations                                                                         |
| Cooperative cancellation      | **Yes, but not a wall-clock timeout** | `tokio_util::sync::CancellationToken` checked at the top of every step and before every tool call → `StopReason::UserAborted`; explicitly documented as _cooperative_ — it stops the next step, never interrupts a call already in flight                                             |
| Whole-run wall-clock timeout  | **No**                                | the only real timeouts in the stack are per-request: `McpClient`'s 30s `DEFAULT_REQUEST_TIMEOUT` per `tools/call`, and `manager.rs`'s 120s `CONFIRMATION_TIMEOUT` on the human-confirmation gate. Nothing caps total run duration                                                     |
| Token budget                  | **No**                                | `Vec<AgentMessage>` grows unbounded for the life of a run; nothing counts or caps it                                                                                                                                                                                                  |
| Context compaction            | **No**                                | no truncation/folding logic anywhere in the module tree                                                                                                                                                                                                                               |
| Retry + backoff               | **No**, except one narrow case        | any `Err` from `engine.generate()` or `mcp.list_tools()` is an immediate terminal `StopReason::TransportError`. The one retry that exists is disambiguation re-prompting inside each engine (capped at 1), which is a different thing — model asked to clarify, not a transport retry |
| Fail-closed parsing           | **Yes**                               | malformed model output from either engine becomes `EngineError::Malformed`, folded to `StopReason::TransportError` — never fabricates a call                                                                                                                                          |
| Deterministic replay          | **No**, only an audit trail           | `transcript.rs` is durable, append-only JSONL, one file per run, but nothing replays a transcript back through the loop, and no seed governs any control-flow randomness (there is none to seed — no retry jitter, no compaction choices)                                             |

Three other findings load-bearing for §4/§5:

- **The `InferenceEngine` trait is a genuinely clean model-swap seam, proven, not asserted.** T-070
  added `gemma_engine.rs` as a second implementation and touched _zero_ lines in `turn_loop.rs`,
  `policy.rs`, `transcript.rs`, or `mcp_client.rs` (commit message states this explicitly: "produces the
  identical `EngineTurn`/`ToolCallRequest` shapes `lfm_engine.rs` does"). The seam is one async method:
  `async fn generate(&self, messages: &[AgentMessage], tools: &[ToolSchema]) -> Result<EngineTurn, EngineError>`.
- **The two concrete engines are ~90% copy-pasted.** `lfm_engine.rs` and `gemma_engine.rs` each
  reimplement the same skeleton (parse → implicit-bbox fallback → `element_resolution::resolve` →
  disambiguation retry) with only wire-format parsing and prompt wording differing. This is a DRY/
  maintenance concern, not a seam-integrity concern — the trait boundary itself stayed clean.
- **Grounding is already AX-tree-only, and got there by measurement, not by decree.** A VLM
  pixel-hint tiebreaker existed in `element_resolution.rs` and was _removed_ (T-067) after measuring
  32% in-box overall / 0 of 14 small targets. The resolver now returns `Outcome::Ambiguous` rather than
  guessing when ties remain — this is the same discipline Clicky's `callComputerUseAPI` path lacks.

`docs/CUA-INTEGRATION.md` (T-065) is stale on one point worth flagging in the same breath as citing it:
it says "nothing constructs a `TurnLoop` yet" and lists `TranscriptWriter` as unwired — that was true at
T-065; current `manager.rs` does construct a `TurnLoop` and does wire the transcript writer per run
(`manager.rs:222-249`). Trust the code over that doc's prose; the honest gaps today are the ones in the
table above, not the T-065-era ones.

---

## 4. The two-loops question — the single most useful call in this document

**Recommendation: `turn_loop.rs` (Rust) is canonical. `server/harness/` (Python, T-073) stays, but
narrowly re-scoped as an offline VLM-backend eval harness — it should never be wired to a real screen,
a real `cua-driver`, or production dictation, and it is not on that path today.**

Why it's not actually a competing production loop, once you read what it drives: `server/harness/`
calls `server/vlm/registry.py` adapters directly via a `tool_call()` primitive — no MCP client, no
`cua-driver`, no real screen capture, no AX tree. It is built to answer exactly the kind of question
T-069/T-071 needed answered ("does Gemma 4 12B's tool-call output parse, and is its bbox convention
what we assumed") fast, in a sync loop, without booting the Tauri app or a live accessibility grant.
That is a legitimate and different job from `turn_loop.rs`'s job, which is driving a real MCP transport
against a real desktop. Keep both, but say the quiet part in the doc that ships: they are not two
implementations of the same thing, they are a production loop and a bench harness that happens to share
vocabulary.

**What's missing from Rust that Python already proves out, in priority order:**

1. **Retry + backoff on transport errors.** Python's `call_with_retry` (exponential, capped, jittered,
   `is_retryable`-gated) is the one essential whose absence in Rust is a real production risk today: a
   single flaky HTTP response from the local VLM server (`HttpVlmClient::describe_screen`, which the
   engines call via `reqwest::blocking` under `spawn_blocking`) currently ends the entire run with
   `StopReason::TransportError`, no second attempt. A local model server timing out once on a cold model
   load is exactly the kind of transient failure retry-with-backoff exists for.
2. **Token budget.** Python's `TokenBudget` + `count_tokens` (chars/4 heuristic, per-model context
   window table) is unglamorous but real: Rust's `Vec<AgentMessage>` has no cap at all. This has not
   bitten yet only because `max_steps: 20` keeps runs short and Gemma's 256K window is generous — it
   will bite the moment either assumption changes (a longer-running background task, or a switch to
   LFM's smaller window).
3. **Context compaction.** Directly downstream of (2) — no budget tracking means no compaction trigger
   either. Python's `maybe_compact` (keep system + most-recent verbatim, fold the middle into one
   synthetic message at an 0.8×window trigger) is a reasonable algorithm to port once (2) exists to
   trigger it.

**What's deliberately _not_ worth porting as-is:**

- Python's `ParseFailureTurn`-as-a-recorded-turn vs Rust's `EngineError::Malformed`-as-an-error are
  functionally equivalent outcomes (the run stops, nothing fabricated) — the Python shape exists because
  that harness has no Tauri event bus and needs the transcript file to be the complete record; Rust
  already has both a transcript _and_ an event stream, so the extra turn-kind buys nothing there.
- Python's "deterministic replay" is honestly scoped as _harness control-flow_ determinism (which
  messages get folded, retry jitter) seeded by `random.Random(seed)` — it explicitly does **not** cover
  model-output determinism. Once (1)-(3) above are ported into Rust, the same caveat applies
  identically; this is a property that falls out of porting retry/compaction with a seeded RNG, not a
  separate mechanism to design.
- A whole-run wall-clock timeout is worth adding to Rust (Python has one), but it is a small, independent
  addition — not tied to the retry/budget/compaction work — and should not be conflated with the
  three essentials above.

---

## 5. Design proposal — staged, not a rewrite

Astro's Rust harness does not need a new crate layout; it needs the three essentials above ported into
the existing module, plus the perception/hands layer HARNESS-PLAN already specified. This section states
where each piece sits and what ships at each stage.

### 5.1 Module layout (extends what exists, does not replace it)

```
src-tauri/src/managers/cua_agent/
  mod.rs                  # unchanged — public surface
  turn_loop.rs            # + retry/backoff, token budget, compaction, whole-run timeout (§4)
  policy.rs               # unchanged — already the OpenClaw-shaped layer (§1.3)
  transcript.rs            # unchanged — already durable JSONL + wired
  engine.rs                # unchanged — the seam stays a single async method
  lfm_engine.rs             # unchanged, candidate for the shared-skeleton refactor (§3, DRY note)
  gemma_engine.rs           # unchanged, same candidate
  mcp_client.rs             # unchanged — standard JSON-RPC/stdio MCP, no gap found
  tool_call_parser.rs       # unchanged
  element_resolution.rs     # unchanged — AX-tree, 4-tier label match, already the right shape
  manager.rs                # unchanged wiring; extend only to surface new stop reasons
  budget.rs                 # NEW — TokenBudget + count_tokens, ported from server/harness/tokens.py
  retry.rs                  # NEW — RetryPolicy + call_with_retry, ported from server/harness/policy.py
  compaction.rs             # NEW — maybe_compact, ported from server/harness/policy.py
```

An optional follow-up, not urgent: factor `lfm_engine.rs`/`gemma_engine.rs`'s shared skeleton (parse →
implicit-bbox fallback → resolve → disambiguation retry) into a helper both engines call, leaving only
wire-format parsing and prompt text engine-specific. This is a cleanliness win, not a correctness one —
do it opportunistically, not as a blocking migration step.

### 5.2 Async runtime and concurrency — no change needed

Already tokio 1.43 (`process, io-util, rt, sync, time, macros`) plus `tokio-util` for
`CancellationToken`, wrapped by Tauri's own `async_runtime` shim. Concurrency model is single-active-run
(`manager.rs` errors if a run is already active), each run a spawned tokio task, blocking work
(`take_stdio`, screen capture, `reqwest::blocking`) offloaded via `spawn_blocking`. This is the right
shape and matches Codex's own event-out/command-in principle (§1.1) — nothing here needs to change for
the essentials in §4; retry/backoff and compaction are pure logic additions inside the existing loop
body, not a concurrency redesign.

### 5.3 The model boundary — already correct, just say so plainly

`InferenceEngine::generate` stays the seam. `llm_client.rs:214`'s
`send_chat_completion_with_schema` already speaks OpenAI-compatible chat completions with JSON-schema
structured output, so pointing a new brain at it (per ASTRO-RD Appendix B §B.4, T-081) is a `base_url`
change, not new code — Hermes's own architecture (§1.2) is the external argument for why this must never
be allowed to erode. Nothing in this task's scope proposes changing it.

### 5.4 The tool/MCP boundary — no gap found, no change proposed

`mcp_client.rs` is genuine JSON-RPC 2.0 over newline-delimited stdio, matching the documented MCP
surface. `tool_call_parser.rs`'s two hand-rolled parsers (LFM's Pythonic syntax, Gemma's token-wrapped
format) sit _before_ the MCP boundary — they parse the model's raw text, not the wire protocol — and
both already fail closed on structural breakage. This split (custom model-output parsing outside MCP,
standard MCP transport for the actual tool invocation) is correct and shouldn't move.

### 5.5 Where the perception layer plugs in

Per `docs/PERCEPTION-DESIGN.md`'s already-decided hybrid (screenshot-by-default, AX tree on demand):
that plug-in point is inside each engine's `generate()` body, upstream of `tool_call_parser`, exactly
where it lives today (`capture_screen_with_context()` called from both `lfm_engine.rs` and
`gemma_engine.rs`). No architectural change is proposed here; this section exists only to confirm the
seam identified in §3/§4 is the same seam perception already uses, so the retry/budget/compaction work
in §4 composes with it rather than needing its own hook.

### 5.6 Staged migration path

| stage                                   | what ships                                                                                                    | why this order                                                                                                                                                            |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **S0 — retry/backoff**                  | `retry.rs`, wired into `turn_loop.rs`'s calls to `engine.generate()` and `mcp.list_tools()`/`mcp.call_tool()` | Highest-value, lowest-risk: a local model/process hiccup should not end a whole run. Ships alone, testable in isolation exactly like Python's own `test_retry_backoff.py` |
| **S1 — token budget**                   | `budget.rs`, an optional `TurnLoopConfig::token_budget`, a new `StopReason::BudgetExceeded`                   | No behavior change unless a caller sets a budget — safe to land ahead of compaction                                                                                       |
| **S2 — compaction**                     | `compaction.rs`, triggered from the budget check added in S1                                                  | Depends on S1 existing to know when to fire; without it, compaction has nothing to trigger on                                                                             |
| **S3 — whole-run timeout**              | a `wall_clock_timeout` field alongside the existing per-request timeouts, checked once per step like Python's | Independent of S0-S2; can land any time, ordered last only because it's the least urgent gap                                                                              |
| **S4 — Clicky's one adoptable ability** | point-and-explain coach mode, AX-resolved, cursor-overlay UI, never calls a tool (HARNESS-PLAN §5.5)          | This is new product surface, not a loop fix — deliberately sequenced after the loop essentials so it inherits retry/budget/compaction rather than needing its own         |
| **S5 (optional, not urgent)**           | shared-skeleton refactor of `lfm_engine.rs`/`gemma_engine.rs`                                                 | Pure cleanliness; do opportunistically, not as a gate on anything above                                                                                                   |

Nothing in S0-S3 requires touching `policy.rs`, `element_resolution.rs`, `mcp_client.rs`, or
`transcript.rs` — this migration is additive to `turn_loop.rs` plus three small new files, not a
rewrite of anything.

---

## 6. Honest costs

**What a fast Rust core already buys, and Astro is already spending it correctly:**

- Single-binary distribution inside the Tauri app bundle — no separate runtime to ship or version-match,
  which is exactly why `cua-driver`'s `take_stdio()` seam and the `spawn_blocking` boundary matter: Rust
  owns process lifecycle for both the MCP child and blocking HTTP calls to the local model server.
- Latency: the loop itself (parse, policy check, transcript write) is not the bottleneck in this
  system — the local VLM inference call is, by a wide margin. Nothing in §4/§5 changes that; retry and
  compaction reduce _wasted_ latency (a run that dies on one flaky response and must be restarted from
  the frontend) rather than steady-state latency.
- Memory: `Arc<dyn InferenceEngine>` plus one `TurnLoop` per active run, single-active-run enforced —
  the cost model here was never "many concurrent loops," so nothing proposed changes Astro's memory
  footprint story.

**What this costs, stated plainly:**

- Two hand-rolled tool-call parsers (`parse_tool_calls`, `parse_gemma_tool_calls`) is real maintenance
  surface that grows linearly with every new engine backend — accepted cost of not having a single model
  provider whose tool-calling format Astro controls end to end.
- The retry/budget/compaction additions in §4/§5 are new code paths that need their own tests, mirroring
  Python's 21-test suite — budget roughly a day's work per stage given the ports are close to
  line-for-line translations of already-working, already-tested Python.
- Keeping two loops (§4) costs a small amount of vocabulary drift risk (the two `EngineTurn`/`Message`
  shapes are not identical, deliberately) — mitigated by treating Python's as strictly an eval tool that
  never touches a real screen, not by trying to unify the two.

**What Astro should explicitly NOT rewrite in Rust:**

- `server/harness/`'s job (fast, sync, no-Tauri-boot iteration on VLM backend tool-calling behavior) is
  actively useful _because_ it's not Rust — no `cargo build`, no app launch, immediate iteration for
  eval work like T-069/T-071's grounding NO-GO. Porting it to Rust would trade that iteration speed for
  no architectural gain, since it never talks to a real screen or MCP transport anyway.
- Clicky's cloud vision/cloud TTS paths — not a Rust-vs-Swift question at all, a policy question Astro
  already answered (fully on-device, no exceptions) and should not reopen for the sake of matching
  Clicky's abilities list.

---

## 7. Sources

- Rust code, read in full for this task: `src-tauri/src/managers/cua_agent/{mod,turn_loop,engine,
policy,transcript,mcp_client,tool_call_parser,element_resolution,manager,lfm_engine,gemma_engine}.rs`,
  `src-tauri/src/llm_client.rs`, `src-tauri/Cargo.toml`, `src-tauri/src/lib.rs` (wiring only).
- Python code, read in full for this task: `server/harness/{run,tasks,transcript,tools,policy,tokens,
engine,loop,__init__}.py` and its 21-test suite under `server/harness/tests/`.
- In-repo docs consulted: `docs/PROJECT-SUMMARY.md`, `docs/CUA-BRAIN.md`, `docs/PERCEPTION-DESIGN.md`,
  `docs/CUA-INTEGRATION.md` (flagged stale on the TurnLoop-construction point, §3).
- Session artifacts read first, as instructed: `ASTRO-HARNESS-PLAN.md` (§2, §7, §8),
  `ASTRO-RD-CONTROL-VOICE-HUB.md` Appendix B.
- Clicky primary source: `graphify-clicky` MCP (`graph_stats`, `god_nodes`, `query_graph` against the
  indexed `leanring-buddy/` Swift source), queried live for this task, not reconstructed from memory.
- External, all `[hard]` with URLs given in §1: Codex CLI's Rust rewrite (openai.com, pragmaticengineer,
  codex.danielvaughan.com, swequiz.com), Hermes (Nous Research; hermes-agent-rs, hermes-agent.org),
  OpenClaw (sparkishy/openclaw-harness, Hacker News launch, thenewstack.io).
