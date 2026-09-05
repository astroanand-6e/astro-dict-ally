//! `src/managers/cua_agent/turn_loop.rs` — the perceive/decide/act/verify
//! loop, per `docs/AGENT-LOOP.md` §2. One run per user goal; constructed
//! fresh each time so `policy::LoopObservedState` never leaks between
//! unrelated goals.
//!
//! **Deviation from `docs/AGENT-LOOP.md`'s exact sketch, recorded here and in
//! the doc addendum:** the design sketch has `TurnLoop` hold `Arc<McpClient>`
//! directly. This implementation instead holds `Arc<dyn McpToolSource>` — a
//! small trait `mcp_client::McpClient` also implements — so the loop can be
//! unit-tested against an in-process mock with no real transport at all,
//! independent of `mcp_client.rs`'s own duplex-pipe tests. Nothing about the
//! loop's logic changes; only what it's generic over.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::Utc;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::budget::{self, TokenBudget};
use super::engine::{
    AgentMessage, EngineTurn, InferenceEngine, ToolCallOutcome, ToolCallRequest, ToolSchema,
};
use super::mcp_client::{McpError, McpToolResult, McpToolSchema};
use super::policy::{self, LoopObservedState, RejectionReason, ToolCallPolicy};
use super::retry::{call_with_retry, RetryOutcome, RetryPolicy, Rng};
use super::transcript::{TranscriptEvent, TranscriptWriter};

/// The subset of `McpClient` the turn loop actually calls — see the module
/// doc comment for why this is a trait rather than the concrete type.
#[async_trait::async_trait]
pub trait McpToolSource: Send + Sync {
    async fn list_tools(&self) -> Result<Vec<McpToolSchema>, McpError>;
    async fn call_tool(&self, name: &str, arguments: Value) -> Result<McpToolResult, McpError>;
}

#[async_trait::async_trait]
impl McpToolSource for super::mcp_client::McpClient {
    async fn list_tools(&self) -> Result<Vec<McpToolSchema>, McpError> {
        super::mcp_client::McpClient::list_tools(self).await
    }

    async fn call_tool(&self, name: &str, arguments: Value) -> Result<McpToolResult, McpError> {
        super::mcp_client::McpClient::call_tool(self, name, arguments).await
    }
}

pub struct TurnLoopConfig {
    /// Hard stop regardless of what the model wants to keep doing. Not
    /// measured empirically against a real task — `docs/AGENT-LOOP.md`'s
    /// own "what I could not verify" flags this as a starting guess.
    pub max_steps: u32,
    /// Consecutive rejected tool calls before the loop gives up rather than
    /// letting the model retry forever against the same guardrail.
    pub max_consecutive_rejections: u32,
    /// T-087: exponential-backoff-with-jitter policy for `engine.generate()`
    /// calls that fail with a retryable (`EngineError::Transport`) error —
    /// see `retry.rs`. A terminal (`EngineError::Malformed`) error never
    /// consults this at all.
    pub retry: RetryPolicy,
    /// T-088: total input+output approximate-token budget for the whole
    /// run — see `budget.rs`. `None` (the default, matching
    /// `policy.py::TokenBudget`/`HarnessConfig.token_budget`) means
    /// unmetered: the run only ever stops on the other guardrails.
    pub token_budget: Option<u64>,
    /// T-088: the selected engine's configured/native context window in
    /// approximate tokens, used only to decide when to compact — **not**
    /// the same knob as `token_budget` above. Whoever constructs this
    /// config is responsible for deriving it from the selected brain via
    /// [`budget::context_window_for`] (`manager.rs::start_run` does this);
    /// this struct just carries whatever the caller already resolved, same
    /// as `HarnessConfig.context_window_or_default()`'s caller-supplied
    /// value in the Python sibling.
    pub context_window: u64,
    /// T-088: compact once the approximate prompt-token count reaches
    /// `compaction_threshold_ratio * context_window`. Same default (0.8) as
    /// `policy.py::maybe_compact`.
    pub compaction_threshold_ratio: f64,
}

impl Default for TurnLoopConfig {
    fn default() -> Self {
        Self {
            max_steps: 20,
            max_consecutive_rejections: 2,
            retry: RetryPolicy::default(),
            token_budget: None,
            context_window: budget::DEFAULT_CONTEXT_WINDOW,
            compaction_threshold_ratio: 0.8,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum StopReason {
    FinalAnswer(String),
    ClarifyingQuestion(String),
    StepCapReached,
    RepeatedRejection {
        last_reason: String,
    },
    UserAborted,
    TransportError(String),
    /// T-088: the run's `token_budget` was exceeded — distinct from
    /// `StepCapReached`: the loop can stop early even if the step cap
    /// hasn't been reached yet, mirroring `loop.py`'s `"budget_exceeded"`
    /// `stop_reason`, a status of its own rather than folded into
    /// `TransportError` or `StepCapReached`.
    BudgetExceeded {
        tokens_used: u64,
        budget: u64,
    },
}

/// The confirmation surface `docs/AGENT-LOOP.md` §4 sketches: when
/// `validate_before_call` returns `DestructiveActionNeedsConfirmation`, the
/// loop asks this gate instead of auto-rejecting outright. `CuaAgentManager`
/// is the only real implementation (it emits a Tauri event and awaits a
/// oneshot reply from a new command) — this trait exists so `turn_loop.rs`
/// itself stays Tauri-free and unit-testable against an in-process mock, the
/// same reasoning `McpToolSource` above already documents.
#[async_trait::async_trait]
pub trait ConfirmationGate: Send + Sync {
    /// Returns `true` to approve the pending call, `false` to deny it
    /// (including on timeout — see the doc's "timeout-deny" note).
    async fn request_confirmation(&self, call: &ToolCallRequest, summary: &str) -> bool;
}

/// One run of the loop against a single user goal.
pub struct TurnLoop {
    mcp: Arc<dyn McpToolSource>,
    engine: Arc<dyn InferenceEngine>,
    cancel: CancellationToken,
    config: TurnLoopConfig,
    state: LoopObservedState,
    confirm_gate: Option<Arc<dyn ConfirmationGate>>,
    /// The on-disk JSONL audit trail (`docs/AGENT-LOOP.md` §6). `None` in
    /// every existing unit test in this module — logging is opt-in via
    /// [`Self::with_transcript`], and its absence changes nothing about the
    /// loop's control flow or its `StopReason`, only whether steps are
    /// recorded to disk.
    transcript: Option<TranscriptWriter>,
    /// T-087: backoff-jitter source for `config.retry`. Wall-clock-seeded by
    /// default (`Rng::from_entropy`); [`Self::with_retry_rng`] overrides it
    /// for deterministic tests, the same role `HarnessConfig.seed` plays for
    /// `policy.py`'s `random.Random`.
    retry_rng: Rng,
}

impl TurnLoop {
    pub fn new(
        mcp: Arc<dyn McpToolSource>,
        engine: Arc<dyn InferenceEngine>,
        cancel: CancellationToken,
        config: TurnLoopConfig,
    ) -> Self {
        Self {
            mcp,
            engine,
            cancel,
            config,
            state: LoopObservedState::new(),
            confirm_gate: None,
            transcript: None,
            retry_rng: Rng::from_entropy(),
        }
    }

    /// Overrides the backoff-jitter RNG with a fixed seed — for
    /// deterministic tests only; production callers get a wall-clock seed
    /// from [`Self::new`].
    #[cfg(test)]
    pub fn with_retry_rng_seed(mut self, seed: u64) -> Self {
        self.retry_rng = Rng::seeded(seed);
        self
    }

    /// Opts into the confirmation round-trip for destructive actions. Without
    /// this, `DestructiveActionNeedsConfirmation` folds straight back to the
    /// model as a rejected tool result (the pre-existing, still-tested
    /// behavior every other test in this module relies on) — exactly as if
    /// the user always denied. Calling this is what makes denial/approval an
    /// actual human decision instead of an automatic one.
    pub fn with_confirmation_gate(mut self, gate: Arc<dyn ConfirmationGate>) -> Self {
        self.confirm_gate = Some(gate);
        self
    }

    /// Opts into writing every step of this run to `writer` — see
    /// `transcript.rs`'s module doc comment: it existed, unit-tested, and
    /// unwired until this call site. Whoever constructs a real `TurnLoop`
    /// (`CuaAgentManager::start_run`) is responsible for choosing the path
    /// (`app_data_dir(app)?.join("cua_agent_runs").join(run_id)`); this
    /// method just takes the already-opened writer.
    pub fn with_transcript(mut self, writer: TranscriptWriter) -> Self {
        self.transcript = Some(writer);
        self
    }

    /// Best-effort append to the transcript, per `transcript.rs`'s own
    /// "logging is best-effort and never a stopping condition" contract — a
    /// missing/failed writer just means no line gets written, never a
    /// changed `StopReason`.
    fn log(&mut self, event: TranscriptEvent) {
        if let Some(writer) = self.transcript.as_mut() {
            writer.log(&event);
        }
    }

    /// Runs to completion or to one of `StopReason`'s terminal conditions.
    /// `goal` is the user's natural-language instruction.
    pub async fn run(mut self, goal: String) -> StopReason {
        self.log(TranscriptEvent::RunStarted {
            goal: goal.clone(),
            ts: Utc::now(),
        });

        // Pre-loop gate (§2, probe C): an open-ended goal never reaches
        // `list_tools`/`generate` at all.
        if !policy::goal_is_concrete(&goal) {
            let stop = StopReason::ClarifyingQuestion(format!(
                "'{goal}' doesn't name a concrete target and outcome — what exactly should I do?"
            ));
            self.log_stop(&stop);
            return stop;
        }

        let raw_tools = match self.mcp.list_tools().await {
            Ok(tools) => tools,
            Err(e) => {
                let stop = StopReason::TransportError(format!("tools/list failed: {e}"));
                self.log_stop(&stop);
                return stop;
            }
        };
        let filtered_tools = policy::filter_exposed_tools(raw_tools);
        let tool_policy = ToolCallPolicy::new(&filtered_tools);
        let tool_schemas: Vec<ToolSchema> = filtered_tools
            .iter()
            .map(|t| ToolSchema {
                name: t.name.clone(),
                description: t.description.clone(),
                input_schema: t.input_schema.clone(),
            })
            .collect();

        let mut messages = vec![AgentMessage::User { text: goal }];
        let mut consecutive_rejections: u32 = 0;
        let mut token_budget = TokenBudget::new(self.config.token_budget);

        for step in 0..self.config.max_steps {
            if self.cancel.is_cancelled() {
                self.log(TranscriptEvent::UserAborted {
                    step,
                    ts: Utc::now(),
                });
                return StopReason::UserAborted;
            }

            if token_budget.exceeded() {
                let stop = StopReason::BudgetExceeded {
                    tokens_used: token_budget.total(),
                    // `exceeded()` only ever returns `true` when a budget was
                    // configured at all — see `budget.rs::TokenBudget`.
                    budget: self.config.token_budget.unwrap_or_default(),
                };
                self.log_stop(&stop);
                return stop;
            }

            // T-088: compact before this step's prompt is built, exactly
            // where `loop.py::HarnessLoop.run` calls `maybe_compact` — so a
            // step that would have overrun the window gets a folded prompt
            // instead.
            if budget::maybe_compact(
                &mut messages,
                self.config.context_window,
                self.config.compaction_threshold_ratio,
            ) {
                self.log(TranscriptEvent::Compaction {
                    step,
                    kept_messages: messages.len(),
                });
            }

            let prompt_tokens: u64 = messages
                .iter()
                .map(|m| budget::count_tokens(&budget::message_text(m)))
                .sum();

            let engine = &self.engine;
            let outcome = call_with_retry(
                || engine.generate(&messages, &tool_schemas),
                &self.config.retry,
                &self.cancel,
                &mut self.retry_rng,
                |attempt, delay, e| {
                    if let Some(writer) = self.transcript.as_mut() {
                        writer.log(&TranscriptEvent::Retry {
                            step,
                            attempt,
                            delay_ms: delay.as_millis() as u64,
                            detail: e.to_string(),
                        });
                    }
                },
            )
            .await;
            let turn = match outcome {
                RetryOutcome::Ok(turn) => turn,
                RetryOutcome::Cancelled => {
                    self.log(TranscriptEvent::UserAborted {
                        step,
                        ts: Utc::now(),
                    });
                    return StopReason::UserAborted;
                }
                RetryOutcome::Failed(e) => {
                    let stop = StopReason::TransportError(format!("engine.generate failed: {e}"));
                    self.log_stop(&stop);
                    return stop;
                }
            };

            match turn {
                EngineTurn::FinalAnswer { text } => {
                    token_budget.add(prompt_tokens, budget::count_tokens(&text));
                    let stop = StopReason::FinalAnswer(text);
                    self.log_stop(&stop);
                    return stop;
                }
                EngineTurn::ClarifyingQuestion { text } => {
                    token_budget.add(prompt_tokens, budget::count_tokens(&text));
                    let stop = StopReason::ClarifyingQuestion(text);
                    self.log_stop(&stop);
                    return stop;
                }
                EngineTurn::ToolCalls(calls) => {
                    if calls.is_empty() {
                        // A model that emits an empty tool-call list without
                        // a final answer or question is treated as done —
                        // there is nothing left for the loop to act on.
                        token_budget.add(prompt_tokens, 0);
                        let stop = StopReason::FinalAnswer(String::new());
                        self.log_stop(&stop);
                        return stop;
                    }

                    let calls_repr = calls
                        .iter()
                        .map(|c| format!("{}({})", c.name, c.arguments))
                        .collect::<Vec<_>>()
                        .join(" ");
                    token_budget.add(prompt_tokens, budget::count_tokens(&calls_repr));

                    messages.push(AgentMessage::Assistant {
                        text: None,
                        tool_calls: calls.clone(),
                    });

                    for call in calls {
                        if self.cancel.is_cancelled() {
                            self.log(TranscriptEvent::UserAborted {
                                step,
                                ts: Utc::now(),
                            });
                            return StopReason::UserAborted;
                        }

                        self.log(TranscriptEvent::ToolCallRequested {
                            step,
                            call_id: call.call_id.clone(),
                            name: call.name.clone(),
                            arguments: call.arguments.clone(),
                        });

                        let mut decision = tool_policy.validate_before_call(&call, &self.state);
                        if let Err(RejectionReason::DestructiveActionNeedsConfirmation {
                            summary,
                        }) = &decision
                        {
                            if let Some(gate) = self.confirm_gate.clone() {
                                self.log(TranscriptEvent::ConfirmationRequested {
                                    step,
                                    summary: summary.clone(),
                                });
                                let approved = gate.request_confirmation(&call, summary).await;
                                self.log(TranscriptEvent::ConfirmationResolved { step, approved });
                                if approved {
                                    decision = Ok(());
                                }
                            }
                        }

                        match decision {
                            Err(reason) => {
                                consecutive_rejections += 1;
                                self.log(TranscriptEvent::ToolCallRejected {
                                    step,
                                    call_id: call.call_id.clone(),
                                    reason: reason.to_string(),
                                });
                                messages.push(AgentMessage::Tool {
                                    call_id: call.call_id.clone(),
                                    result: ToolCallOutcome::Rejected {
                                        reason: reason.to_string(),
                                    },
                                });
                                if consecutive_rejections >= self.config.max_consecutive_rejections
                                {
                                    let stop = StopReason::RepeatedRejection {
                                        last_reason: reason.to_string(),
                                    };
                                    self.log_stop(&stop);
                                    return stop;
                                }
                            }
                            Ok(()) => {
                                consecutive_rejections = 0;
                                match self.mcp.call_tool(&call.name, call.arguments.clone()).await {
                                    Ok(result) => {
                                        try_update_state_from_tool_result(
                                            &mut self.state,
                                            &call,
                                            &result,
                                        );
                                        let summary = summarize_tool_result(&result);
                                        self.log(TranscriptEvent::ToolCallResult {
                                            step,
                                            call_id: call.call_id.clone(),
                                            ok: true,
                                            summary: summary.clone(),
                                        });
                                        messages.push(AgentMessage::Tool {
                                            call_id: call.call_id.clone(),
                                            result: ToolCallOutcome::Ok { summary },
                                        });
                                    }
                                    Err(e) => {
                                        self.log(TranscriptEvent::ToolCallResult {
                                            step,
                                            call_id: call.call_id.clone(),
                                            ok: false,
                                            summary: e.to_string(),
                                        });
                                        messages.push(AgentMessage::Tool {
                                            call_id: call.call_id.clone(),
                                            result: ToolCallOutcome::Err {
                                                detail: e.to_string(),
                                            },
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let stop = StopReason::StepCapReached;
        self.log_stop(&stop);
        stop
    }

    /// Maps a terminal `StopReason` to the transcript's `RunStopped` event.
    /// Separate from `manager.rs`'s `describe_stop_reason` (which produces
    /// the `CuaAgentRunFinished` event's wire-facing `status`/`detail`
    /// strings) — this module stays Tauri-free per its own doc comment, so
    /// it does not depend on `manager.rs`, even though the two mappings are
    /// deliberately similar.
    fn log_stop(&mut self, stop: &StopReason) {
        let reason = match stop {
            StopReason::FinalAnswer(text) => format!("final_answer: {text}"),
            StopReason::ClarifyingQuestion(text) => format!("clarifying_question: {text}"),
            StopReason::StepCapReached => "step_cap_reached".to_string(),
            StopReason::RepeatedRejection { last_reason } => {
                format!("repeated_rejection: {last_reason}")
            }
            // `UserAborted` is logged as its own `TranscriptEvent` variant at
            // each cancellation check above, not here.
            StopReason::UserAborted => return,
            StopReason::TransportError(detail) => format!("transport_error: {detail}"),
            StopReason::BudgetExceeded {
                tokens_used,
                budget,
            } => format!("budget_exceeded: {tokens_used} > {budget}"),
        };
        self.log(TranscriptEvent::RunStopped {
            reason,
            ts: Utc::now(),
        });
    }
}

fn summarize_tool_result(result: &McpToolResult) -> String {
    result
        .content
        .iter()
        .filter_map(|block| match block {
            super::mcp_client::McpContentBlock::Text(t) => Some(t.clone()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Best-effort perception fold: if a tool call named like a window/element
/// snapshot (`get_window_state`, `list_windows`) succeeded and its text
/// content parses as JSON carrying `pid`/`window_id`/`elements`, record it
/// into `LoopObservedState`. **Not verified against a real `cua-driver`
/// response shape** — `docs/MCP-SURFACE.md` §2 confirms the exact
/// `tools/list` schema (let alone a tool *result* shape) is not statically
/// recoverable. This is deliberately tolerant of failing to parse: a call
/// whose result doesn't match the shape this function guesses at simply
/// leaves `LoopObservedState` unchanged, which only ever makes the *next*
/// call's validation stricter (an un-recorded window/element is rejected as
/// unobserved/stale), never looser. See the doc addendum for what a
/// follow-up task should confirm live.
fn try_update_state_from_tool_result(
    state: &mut LoopObservedState,
    call: &ToolCallRequest,
    result: &McpToolResult,
) {
    const SNAPSHOT_TOOLS: &[&str] = &["get_window_state", "list_windows", "launch_app"];
    if !SNAPSHOT_TOOLS.contains(&call.name.as_str()) || result.is_error {
        return;
    }

    let Some(text) = result.content.iter().find_map(|b| match b {
        super::mcp_client::McpContentBlock::Text(t) => Some(t.as_str()),
        _ => None,
    }) else {
        return;
    };

    let Ok(parsed) = serde_json::from_str::<Value>(text) else {
        return;
    };

    let Some(pid) = parsed.get("pid").and_then(Value::as_u64) else {
        return;
    };
    let Some(window_id) = parsed.get("window_id").and_then(Value::as_u64) else {
        // A window was seen (e.g. `launch_app` confirming a pid) without a
        // full element snapshot yet.
        state.record_window_seen(pid, 0);
        return;
    };

    let elements = parsed
        .get("elements")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut indices = Vec::new();
    let mut labels: HashMap<u64, String> = HashMap::new();
    for el in &elements {
        if let Some(index) = el.get("index").and_then(Value::as_u64) {
            indices.push(index);
            if let Some(label) = el.get("label").and_then(Value::as_str) {
                labels.insert(index, label.to_string());
            }
        }
    }
    state.record_window_snapshot(pid, window_id, indices, labels);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::managers::cua_agent::engine::ScriptedEngine;
    use serde_json::json;
    use std::sync::Mutex as StdMutex;

    /// An in-process mock `McpToolSource` — no transport, no duplex pipes,
    /// just canned tool schemas and canned per-call results, keyed by call
    /// count so a test can script "first call succeeds, second is a stale
    /// index" etc.
    struct MockMcp {
        tools: Vec<McpToolSchema>,
        call_log: StdMutex<Vec<(String, Value)>>,
        responses: StdMutex<std::collections::VecDeque<Result<McpToolResult, McpError>>>,
    }

    impl MockMcp {
        fn new(tools: Vec<McpToolSchema>, responses: Vec<Result<McpToolResult, McpError>>) -> Self {
            Self {
                tools,
                call_log: StdMutex::new(Vec::new()),
                responses: StdMutex::new(responses.into_iter().collect()),
            }
        }
    }

    #[async_trait::async_trait]
    impl McpToolSource for MockMcp {
        async fn list_tools(&self) -> Result<Vec<McpToolSchema>, McpError> {
            Ok(self.tools.clone())
        }

        async fn call_tool(&self, name: &str, arguments: Value) -> Result<McpToolResult, McpError> {
            self.call_log
                .lock()
                .unwrap()
                .push((name.to_string(), arguments));
            self.responses
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| {
                    Ok(McpToolResult {
                        content: vec![],
                        is_error: false,
                    })
                })
        }
    }

    fn tool(name: &str) -> McpToolSchema {
        McpToolSchema {
            name: name.to_string(),
            description: String::new(),
            input_schema: json!({}),
        }
    }

    fn text_result(text: &str) -> McpToolResult {
        McpToolResult {
            content: vec![super::super::mcp_client::McpContentBlock::Text(
                text.to_string(),
            )],
            is_error: false,
        }
    }

    fn tool_call(name: &str, args: Value) -> ToolCallRequest {
        ToolCallRequest {
            call_id: "c1".to_string(),
            name: name.to_string(),
            arguments: args,
        }
    }

    #[tokio::test]
    async fn an_open_ended_goal_never_calls_list_tools_or_generate() {
        let mcp = Arc::new(MockMcp::new(vec![], vec![]));
        let engine = Arc::new(ScriptedEngine::new(vec![])); // would panic if called
        let turn_loop = TurnLoop::new(
            mcp,
            engine,
            CancellationToken::new(),
            TurnLoopConfig::default(),
        );
        let stop = turn_loop
            .run("open Terminal and poke around".to_string())
            .await;
        assert!(matches!(stop, StopReason::ClarifyingQuestion(_)));
    }

    #[tokio::test]
    async fn a_final_answer_stops_the_loop_immediately() {
        let mcp = Arc::new(MockMcp::new(vec![tool("click")], vec![]));
        let engine = Arc::new(ScriptedEngine::new(vec![EngineTurn::FinalAnswer {
            text: "done".to_string(),
        }]));
        let turn_loop = TurnLoop::new(
            mcp,
            engine,
            CancellationToken::new(),
            TurnLoopConfig::default(),
        );
        let stop = turn_loop.run("close the red popup".to_string()).await;
        assert_eq!(stop, StopReason::FinalAnswer("done".to_string()));
    }

    #[tokio::test]
    async fn a_valid_tool_call_is_forwarded_to_mcp_and_a_second_turn_can_finish() {
        let mcp = Arc::new(MockMcp::new(
            vec![tool("get_window_state"), tool("click")],
            vec![Ok(text_result(
                r#"{"pid":1,"window_id":1,"elements":[{"index":7,"label":"Save"}]}"#,
            ))],
        ));
        let engine = Arc::new(ScriptedEngine::new(vec![
            EngineTurn::ToolCalls(vec![tool_call(
                "get_window_state",
                json!({"pid": 1, "window_id": 1}),
            )]),
            EngineTurn::FinalAnswer {
                text: "clicked".to_string(),
            },
        ]));
        let turn_loop = TurnLoop::new(
            mcp,
            engine,
            CancellationToken::new(),
            TurnLoopConfig::default(),
        );
        let stop = turn_loop.run("save the document".to_string()).await;
        assert_eq!(stop, StopReason::FinalAnswer("clicked".to_string()));
    }

    #[tokio::test]
    async fn two_consecutive_rejections_abort_the_run_without_ever_calling_mcp() {
        // Neither scripted call is valid (no window was ever observed), and
        // the mock records zero `call_tool` invocations for a rejected call
        // — proving the rejection happens before `mcp.call_tool()`.
        let mcp = Arc::new(MockMcp::new(vec![tool("click")], vec![]));
        let bad_call = tool_call(
            "click",
            json!({"pid": 1, "window_id": 1, "element_index": 1}),
        );
        let engine = Arc::new(ScriptedEngine::new(vec![
            EngineTurn::ToolCalls(vec![bad_call.clone()]),
            EngineTurn::ToolCalls(vec![bad_call]),
        ]));
        let turn_loop = TurnLoop::new(
            mcp.clone(),
            engine,
            CancellationToken::new(),
            TurnLoopConfig::default(),
        );
        let stop = turn_loop.run("click the save button".to_string()).await;
        assert!(matches!(stop, StopReason::RepeatedRejection { .. }));
        assert!(mcp.call_log.lock().unwrap().is_empty());
    }

    /// A gate that always answers the same way, and records how many times
    /// it was asked — the in-process stand-in `CuaAgentManager`'s real
    /// event/oneshot-channel gate is exercised against, per the module doc
    /// comment on `ConfirmationGate`.
    struct FixedAnswerGate {
        approve: bool,
        asked: StdMutex<u32>,
    }

    #[async_trait::async_trait]
    impl ConfirmationGate for FixedAnswerGate {
        async fn request_confirmation(&self, _call: &ToolCallRequest, _summary: &str) -> bool {
            *self.asked.lock().unwrap() += 1;
            self.approve
        }
    }

    #[tokio::test]
    async fn a_denied_confirmation_folds_back_as_a_rejected_tool_result() {
        let mcp = Arc::new(MockMcp::new(
            vec![tool("get_window_state"), tool("click")],
            vec![Ok(text_result(
                r#"{"pid":1,"window_id":1,"elements":[{"index":7,"label":"Close"}]}"#,
            ))],
        ));
        let engine = Arc::new(ScriptedEngine::new(vec![
            EngineTurn::ToolCalls(vec![tool_call(
                "get_window_state",
                json!({"pid": 1, "window_id": 1}),
            )]),
            EngineTurn::ToolCalls(vec![tool_call(
                "click",
                json!({"pid": 1, "window_id": 1, "element_index": 7}),
            )]),
        ]));
        let gate = Arc::new(FixedAnswerGate {
            approve: false,
            asked: StdMutex::new(0),
        });
        let turn_loop = TurnLoop::new(
            mcp.clone(),
            engine,
            CancellationToken::new(),
            TurnLoopConfig {
                max_steps: 5,
                max_consecutive_rejections: 100,
                retry: RetryPolicy::default(),
                ..TurnLoopConfig::default()
            },
        )
        .with_confirmation_gate(gate.clone());
        let stop = turn_loop.run("close the window".to_string()).await;
        assert_eq!(*gate.asked.lock().unwrap(), 1);
        // Denied, so `click` is never actually forwarded to `cua-driver` —
        // only the earlier `get_window_state` call is in the log. The run
        // then asks `ScriptedEngine` for a third turn, which was never
        // scripted (this test only cares about the denial, not what happens
        // after) — that surfaces as a transport error, not a step-cap.
        assert_eq!(mcp.call_log.lock().unwrap().len(), 1);
        assert!(matches!(stop, StopReason::TransportError(_)));
    }

    #[tokio::test]
    async fn an_approved_confirmation_lets_the_call_reach_mcp() {
        let mcp = Arc::new(MockMcp::new(
            vec![tool("get_window_state"), tool("click")],
            vec![
                Ok(text_result(
                    r#"{"pid":1,"window_id":1,"elements":[{"index":7,"label":"Close"}]}"#,
                )),
                Ok(text_result("ok")),
            ],
        ));
        let engine = Arc::new(ScriptedEngine::new(vec![
            EngineTurn::ToolCalls(vec![tool_call(
                "get_window_state",
                json!({"pid": 1, "window_id": 1}),
            )]),
            EngineTurn::ToolCalls(vec![tool_call(
                "click",
                json!({"pid": 1, "window_id": 1, "element_index": 7}),
            )]),
            EngineTurn::FinalAnswer {
                text: "closed".to_string(),
            },
        ]));
        let gate = Arc::new(FixedAnswerGate {
            approve: true,
            asked: StdMutex::new(0),
        });
        let turn_loop = TurnLoop::new(
            mcp.clone(),
            engine,
            CancellationToken::new(),
            TurnLoopConfig::default(),
        )
        .with_confirmation_gate(gate.clone());
        let stop = turn_loop.run("close the window".to_string()).await;
        assert_eq!(*gate.asked.lock().unwrap(), 1);
        assert_eq!(mcp.call_log.lock().unwrap().len(), 2);
        assert_eq!(stop, StopReason::FinalAnswer("closed".to_string()));
    }

    #[tokio::test]
    async fn the_step_cap_is_enforced() {
        let mcp = Arc::new(MockMcp::new(vec![tool("noop")], vec![]));
        // Script far more `ToolCalls([])`-style turns than the cap allows;
        // an empty tool-call list is itself treated as "done", so instead
        // script a call to a tool that always exists and always succeeds,
        // repeated more times than `max_steps`.
        let turns: Vec<EngineTurn> = (0..50)
            .map(|_| EngineTurn::ToolCalls(vec![tool_call("noop", json!({}))]))
            .collect();
        let engine = Arc::new(ScriptedEngine::new(turns));
        let config = TurnLoopConfig {
            max_steps: 3,
            max_consecutive_rejections: 100,
            retry: RetryPolicy::default(),
            ..TurnLoopConfig::default()
        };
        let turn_loop = TurnLoop::new(mcp, engine, CancellationToken::new(), config);
        let stop = turn_loop.run("do something concrete".to_string()).await;
        assert_eq!(stop, StopReason::StepCapReached);
    }

    #[tokio::test]
    async fn cancellation_is_observed_before_the_next_step_starts() {
        let mcp = Arc::new(MockMcp::new(vec![tool("noop")], vec![]));
        let engine = Arc::new(ScriptedEngine::new(vec![])); // never reached
        let cancel = CancellationToken::new();
        cancel.cancel();
        let turn_loop = TurnLoop::new(mcp, engine, cancel, TurnLoopConfig::default());
        let stop = turn_loop.run("do something concrete".to_string()).await;
        assert_eq!(stop, StopReason::UserAborted);
    }

    /// T-088: mirrors `test_token_budget.py::test_budget_exceeded_stops_before_step_cap`
    /// — a small `token_budget` must stop the run before `max_steps` is hit,
    /// with a distinct `BudgetExceeded` stop reason (not folded into
    /// `StepCapReached`).
    #[tokio::test]
    async fn budget_exceeded_stops_before_step_cap() {
        let mcp = Arc::new(MockMcp::new(vec![tool("noop")], vec![]));
        // A large-argument tool call makes for a large approximate token
        // count per step, so a tiny budget blows well before 20 steps.
        let numbers: Vec<i64> = (0..200).collect();
        let turns: Vec<EngineTurn> = (0..20)
            .map(|_| EngineTurn::ToolCalls(vec![tool_call("noop", json!({"numbers": numbers}))]))
            .collect();
        let engine = Arc::new(ScriptedEngine::new(turns));
        let config = TurnLoopConfig {
            max_steps: 20,
            max_consecutive_rejections: 100,
            retry: RetryPolicy::default(),
            token_budget: Some(50),
            ..TurnLoopConfig::default()
        };
        let turn_loop = TurnLoop::new(mcp.clone(), engine, CancellationToken::new(), config);
        let stop = turn_loop.run("do something".to_string()).await;
        match stop {
            StopReason::BudgetExceeded {
                tokens_used,
                budget,
            } => {
                assert_eq!(budget, 50);
                assert!(tokens_used > budget);
            }
            other => panic!("expected BudgetExceeded, got {other:?}"),
        }
        // Must have stopped strictly before exhausting the step cap — not
        // every one of the 20 scripted turns was consumed.
        assert!(mcp.call_log.lock().unwrap().len() < 20);
    }

    /// T-088: mirrors `test_compaction.py::test_compaction_fires_mid_run_and_is_logged`
    /// — a tiny `context_window` forces `maybe_compact` to fire partway
    /// through a run, and the firing is recorded to the durable transcript
    /// exactly as `Retry` already is (T-087).
    #[tokio::test]
    async fn compaction_fires_mid_run_and_is_logged() {
        let mcp = Arc::new(MockMcp::new(vec![tool("noop")], vec![]));
        let big_args = json!({"blob": "x".repeat(300)});
        let turns: Vec<EngineTurn> = (0..6)
            .map(|_| EngineTurn::ToolCalls(vec![tool_call("noop", big_args.clone())]))
            .collect();
        let engine = Arc::new(ScriptedEngine::new(turns));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("run.jsonl");
        let writer = TranscriptWriter::new(&path).unwrap();
        let config = TurnLoopConfig {
            max_steps: 6,
            max_consecutive_rejections: 100,
            retry: RetryPolicy::default(),
            context_window: 80, // tiny, forces compaction as the transcript grows
            compaction_threshold_ratio: 0.5,
            ..TurnLoopConfig::default()
        };
        let turn_loop =
            TurnLoop::new(mcp, engine, CancellationToken::new(), config).with_transcript(writer);
        let _stop = turn_loop.run("do something".to_string()).await;

        let contents = std::fs::read_to_string(&path).unwrap();
        let saw_compaction = contents
            .lines()
            .any(|line| line.contains("\"kind\":\"Compaction\""));
        assert!(saw_compaction, "expected a compaction event in {contents}");
    }
}
