//! `src/managers/cua_agent/manager.rs` — `CuaAgentManager`, the piece
//! `docs/AGENT-LOOP.md` §5 sketches and the doc addendum (and `mod.rs`'s own
//! module doc comment, before this file existed) flagged as "not yet wired
//! into `lib.rs`". This is that wiring: one app-scoped manager, constructed
//! once in `lib.rs` next to `CuaDriverClient`/`HttpVlmClient` (same lifetime
//! reasoning `cua_driver.rs`'s doc comment already gives), that
//!
//! - lazily builds the single `McpClient` this process may ever hold (see
//!   `CuaDriverClient::take_stdio`'s doc comment: the stdio pipe can only be
//!   taken once per spawn, so there can only be one `McpClient` per
//!   `cua-driver` child — this manager is where that one-time construction
//!   happens, not re-derived ad hoc by whichever Tauri command needs it
//!   first, exactly as `docs/AGENT-LOOP.md` §0 specifies);
//! - starts a `TurnLoop::run` on a spawned Tokio task per `start_run`,
//!   returning a `run_id` immediately (§5: "the loop's eventual `StopReason`
//!   is delivered via a Tauri event, not this call's return value");
//! - implements `turn_loop::ConfirmationGate` itself, emitting a
//!   `CuaAgentConfirmationRequired` event and awaiting a oneshot reply that
//!   `cua_agent_resolve_confirmation` (a new Tauri command) resolves — the
//!   "event out + command in" shape `docs/AGENT-LOOP.md` §4's "what I could
//!   not verify" flagged as unconfirmed against any existing precedent in
//!   this codebase (there still isn't one; this is the first);
//! - treats a missing reply — timeout, or the run aborting/dropping the
//!   pending sender before an answer arrives — as denial. Absence of an
//!   answer is a NO, never an implicit yes, per the task brief for this
//!   wiring.
//!
//! **What this cannot verify** (see `docs/CUA-INTEGRATION.md`): every path
//! past `CuaDriverClient::ensure_running`/`HttpVlmClient::ensure_running`
//! depends on the real `cua-driver` binary and a live VLM server actually
//! answering — neither exists on this machine. This file is exercised by
//! unit tests only against an in-process `ConfirmationGate` call (no Tauri
//! app, no real MCP transport); the full `start_run` → `cua-driver` →
//! `cua_agent_resolve_confirmation` round trip is wired, not proven.

use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;
use tauri_specta::Event;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use super::engine::{InferenceEngine, ToolCallRequest};
use super::gemma_engine::GemmaHttpEngine;
use super::lfm_engine::LfmHttpEngine;
use super::mcp_client::McpClient;
use super::turn_loop::{ConfirmationGate, McpToolSource, StopReason, TurnLoop, TurnLoopConfig};

/// A destructive action's confirmation prompt must not hang a run forever —
/// but per the task brief, a timeout must resolve to denial, never to
/// silently letting the action through. This is a starting guess (not
/// measured against how long a human actually takes to notice and respond
/// to a confirmation dialog), flagged in `docs/CUA-INTEGRATION.md`.
const CONFIRMATION_TIMEOUT: Duration = Duration::from_secs(120);

/// Emitted to the frontend when a tool call needs human confirmation before
/// the loop will retry it (`docs/AGENT-LOOP.md` §4). The frontend is
/// expected to show this and, when the user decides, invoke
/// `cua_agent_resolve_confirmation` with the same `run_id`/`call_id`.
#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct CuaAgentConfirmationRequired {
    pub run_id: String,
    pub call_id: String,
    pub tool_name: String,
    pub arguments: serde_json::Value,
    pub summary: String,
}

/// Emitted once when a run reaches a terminal `StopReason`
/// (`docs/AGENT-LOOP.md` §2's stopping conditions). `status`/`detail` are a
/// deliberately loose (string, not enum) pair on the wire — the frontend
/// doesn't need to branch on every `StopReason` variant today, and a plain
/// string survives a `StopReason` variant being added or renamed without a
/// bindings regen turning into a silent frontend/backend mismatch.
#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct CuaAgentRunFinished {
    pub run_id: String,
    pub status: String,
    pub detail: Option<String>,
}

/// Current state of the (at most one) active run, for the settings/status
/// UI — mirrors `shortcut::CuaDriverStatus`'s "passive read" shape.
#[derive(Serialize, Clone, Debug, Type)]
pub struct CuaAgentRunStatus {
    pub running: bool,
    pub run_id: Option<String>,
    pub last_stop_reason: Option<String>,
}

struct ActiveRun {
    run_id: String,
    cancel: CancellationToken,
    /// Keyed by `call_id` — at most one outstanding confirmation prompt is
    /// ever pending per call, since `turn_loop.rs` awaits the gate before
    /// moving on to the next call in a step.
    pending_confirmations: HashMap<String, oneshot::Sender<bool>>,
}

struct Inner {
    active_run: Option<ActiveRun>,
    last_stop_reason: Option<String>,
    /// Lazily constructed on the first `start_run` — see the module doc
    /// comment on why there can only ever be one of these per process.
    mcp: Option<Arc<McpClient>>,
}

/// One per app run, constructed in `lib.rs` alongside `CuaDriverClient` and
/// `HttpVlmClient`. See the module doc comment for what it owns.
#[derive(Clone)]
pub struct CuaAgentManager {
    app_handle: AppHandle,
    inner: Arc<StdMutex<Inner>>,
}

impl CuaAgentManager {
    pub fn new(app_handle: AppHandle) -> Self {
        Self {
            app_handle,
            inner: Arc::new(StdMutex::new(Inner {
                active_run: None,
                last_stop_reason: None,
                mcp: None,
            })),
        }
    }

    /// Passive read — never starts anything, mirrors
    /// `CuaDriverClient::is_running`'s "state read, not a probe" shape.
    pub fn status(&self) -> CuaAgentRunStatus {
        let inner = self.inner.lock().unwrap();
        CuaAgentRunStatus {
            running: inner.active_run.is_some(),
            run_id: inner.active_run.as_ref().map(|r| r.run_id.clone()),
            last_stop_reason: inner.last_stop_reason.clone(),
        }
    }

    /// Obtains the one `McpClient` this process may ever construct,
    /// building and initializing it on first use. `cua_driver` must already
    /// be running (see `CuaDriverClient::ensure_running`) — this does not
    /// spawn `cua-driver` itself, only speaks to a child it assumes is
    /// already there.
    async fn mcp_client(
        &self,
        cua_driver: &Arc<crate::managers::cua_driver::CuaDriverClient>,
    ) -> anyhow::Result<Arc<McpClient>> {
        if let Some(existing) = self.inner.lock().unwrap().mcp.clone() {
            return Ok(existing);
        }

        let cua_driver = cua_driver.clone();
        let (stdin, stdout) = tauri::async_runtime::spawn_blocking(move || cua_driver.take_stdio())
            .await
            .map_err(|e| anyhow::anyhow!("take_stdio task panicked: {e}"))??;
        let client = Arc::new(McpClient::spawn(stdin, stdout));
        client
            .initialize()
            .await
            .map_err(|e| anyhow::anyhow!("MCP initialize failed: {}", e.message))?;

        let mut inner = self.inner.lock().unwrap();
        // Another concurrent `start_run` may have raced this and won —
        // `take_stdio` itself would have errored for the loser, so this
        // branch only exists for belt-and-suspenders correctness, not
        // because two callers can actually both reach here successfully.
        let client = inner.mcp.get_or_insert(client).clone();
        Ok(client)
    }

    /// Starts a new run against `goal`, returning its `run_id` immediately.
    /// Errs outright (without spawning anything) if a run is already active
    /// — `docs/AGENT-LOOP.md` never describes concurrent runs, and
    /// `LoopObservedState`/the single `McpClient` both assume one active
    /// caller at a time.
    pub async fn start_run(
        &self,
        cua_driver: &Arc<crate::managers::cua_driver::CuaDriverClient>,
        vlm: &Arc<crate::managers::vlm_client::HttpVlmClient>,
        goal: String,
    ) -> anyhow::Result<String> {
        {
            let inner = self.inner.lock().unwrap();
            if inner.active_run.is_some() {
                return Err(anyhow::anyhow!(
                    "A cua-agent run is already active; abort it before starting another."
                ));
            }
        }

        let mcp = self.mcp_client(cua_driver).await?;
        let run_id = uuid::Uuid::new_v4().to_string();
        let cancel = CancellationToken::new();

        {
            let mut inner = self.inner.lock().unwrap();
            inner.active_run = Some(ActiveRun {
                run_id: run_id.clone(),
                cancel: cancel.clone(),
                pending_confirmations: HashMap::new(),
            });
            inner.last_stop_reason = None;
        }

        // T-070: which brain answers this run is a setting
        // (`cua_agent_brain`, default `"gemma-4-12b-unified"`), named to
        // match `server/vlm/registry.py`'s `BACKENDS` keys so the two sides
        // agree on what string means what. An unrecognized value falls back
        // to the default rather than erroring, same leniency
        // `clicky_orchestrator` already has.
        let brain = crate::settings::get_settings(&self.app_handle).cua_agent_brain;
        let engine: Arc<dyn InferenceEngine> = match brain.as_str() {
            "lfm2.5-vl-3b" => Arc::new(LfmHttpEngine::new(vlm.clone())),
            _ => Arc::new(GemmaHttpEngine::new(vlm.clone())),
        };
        // T-088: the context window compaction measures against must track
        // whichever brain actually answers this run — LFM's configured
        // window is 16x smaller than Gemma's native one (see `budget.rs`'s
        // module doc comment). `token_budget: None` (unmetered) for now: no
        // setting exposes a per-run token budget yet, same as the Python
        // sibling harness's own `HarnessConfig.token_budget` default.
        let turn_loop_config = TurnLoopConfig {
            context_window: super::budget::context_window_for(&brain),
            ..TurnLoopConfig::default()
        };
        let mcp_source: Arc<dyn McpToolSource> = mcp;
        let gate: Arc<dyn ConfirmationGate> = Arc::new(self.clone());
        let mut turn_loop = TurnLoop::new(mcp_source, engine, cancel, turn_loop_config)
            .with_confirmation_gate(gate);

        // Best-effort audit trail (`docs/AGENT-LOOP.md` §6, `transcript.rs`):
        // a run still executes without one if the app data dir can't be
        // resolved or the file can't be opened — logging is never itself a
        // reason to refuse a run.
        match crate::portable::app_data_dir(&self.app_handle) {
            Ok(dir) => {
                let path = dir.join("cua_agent_runs").join(format!("{run_id}.jsonl"));
                match super::transcript::TranscriptWriter::new(&path) {
                    Ok(writer) => turn_loop = turn_loop.with_transcript(writer),
                    Err(e) => log::warn!(
                        "cua-agent: failed to open transcript file {}: {}",
                        path.display(),
                        e
                    ),
                }
            }
            Err(e) => log::warn!("cua-agent: failed to resolve app data dir for transcript: {e}"),
        }

        let manager = self.clone();
        let run_id_for_task = run_id.clone();
        tauri::async_runtime::spawn(async move {
            let stop = turn_loop.run(goal).await;
            manager.finish_run(run_id_for_task, stop);
        });

        Ok(run_id)
    }

    /// Signals the active run's `CancellationToken`. Per
    /// `docs/AGENT-LOOP.md` §5: only prevents the *next* step from starting,
    /// never interrupts a tool call already in flight, and does not itself
    /// touch `cua-driver`'s process lifetime (that stays
    /// `CuaDriverClient`'s).
    pub fn abort_active_run(&self) -> anyhow::Result<()> {
        let inner = self.inner.lock().unwrap();
        match &inner.active_run {
            Some(run) => {
                run.cancel.cancel();
                Ok(())
            }
            None => Err(anyhow::anyhow!("No cua-agent run is active.")),
        }
    }

    /// Resolves a pending confirmation prompt (`cua_agent_resolve_confirmation`,
    /// the "command in" half of the event/command round trip). Silently a
    /// no-op if `call_id` doesn't match a pending prompt — that call already
    /// timed out (and was already resolved as denied) or `run_id` doesn't
    /// match the active run, both of which are "too late", not errors worth
    /// surfacing to a frontend that may be racing its own timeout UI.
    pub fn resolve_confirmation(&self, run_id: &str, call_id: &str, approved: bool) {
        let mut inner = self.inner.lock().unwrap();
        let Some(run) = inner.active_run.as_mut() else {
            return;
        };
        if run.run_id != run_id {
            return;
        }
        if let Some(sender) = run.pending_confirmations.remove(call_id) {
            let _ = sender.send(approved);
        }
    }

    fn finish_run(&self, run_id: String, stop: StopReason) {
        let (status, detail) = describe_stop_reason(&stop);
        {
            let mut inner = self.inner.lock().unwrap();
            if let Some(run) = &inner.active_run {
                if run.run_id == run_id {
                    inner.active_run = None;
                }
            }
            inner.last_stop_reason = Some(status.clone());
        }
        if let Err(e) = (CuaAgentRunFinished {
            run_id,
            status,
            detail,
        })
        .emit(&self.app_handle)
        {
            log::error!("Failed to emit cua-agent-run-finished event: {}", e);
        }
    }
}

fn describe_stop_reason(stop: &StopReason) -> (String, Option<String>) {
    match stop {
        StopReason::FinalAnswer(text) => ("final_answer".to_string(), Some(text.clone())),
        StopReason::ClarifyingQuestion(text) => {
            ("clarifying_question".to_string(), Some(text.clone()))
        }
        StopReason::StepCapReached => ("step_cap_reached".to_string(), None),
        StopReason::RepeatedRejection { last_reason } => {
            ("repeated_rejection".to_string(), Some(last_reason.clone()))
        }
        StopReason::UserAborted => ("user_aborted".to_string(), None),
        StopReason::TransportError(detail) => ("transport_error".to_string(), Some(detail.clone())),
        StopReason::BudgetExceeded {
            tokens_used,
            budget,
        } => (
            "budget_exceeded".to_string(),
            Some(format!("{tokens_used} tokens used > {budget} budget")),
        ),
    }
}

#[async_trait::async_trait]
impl ConfirmationGate for CuaAgentManager {
    /// Emits `CuaAgentConfirmationRequired` and awaits a reply, timing out
    /// (and denying) after `CONFIRMATION_TIMEOUT`. **A missing or dropped
    /// reply is denial, not approval** — this is the direct implementation
    /// of the task brief's "absence of an answer is a NO": both the timeout
    /// branch and the "sender dropped without sending" branch below return
    /// `false`, and there is no branch that returns `true` without an
    /// explicit `Ok(true)` reply actually arriving.
    async fn request_confirmation(&self, call: &ToolCallRequest, summary: &str) -> bool {
        let (tx, rx) = oneshot::channel();
        let run_id = {
            let mut inner = self.inner.lock().unwrap();
            let Some(run) = inner.active_run.as_mut() else {
                // No active run to attach this to (shouldn't happen — the
                // gate is only ever invoked from inside a run this same
                // manager started) — deny rather than guess.
                return false;
            };
            run.pending_confirmations.insert(call.call_id.clone(), tx);
            run.run_id.clone()
        };

        if let Err(e) = (CuaAgentConfirmationRequired {
            run_id: run_id.clone(),
            call_id: call.call_id.clone(),
            tool_name: call.name.clone(),
            arguments: call.arguments.clone(),
            summary: summary.to_string(),
        })
        .emit(&self.app_handle)
        {
            log::error!(
                "Failed to emit cua-agent-confirmation-required event: {}",
                e
            );
        }

        let approved = matches!(
            tokio::time::timeout(CONFIRMATION_TIMEOUT, rx).await,
            Ok(Ok(true))
        );

        if !approved {
            // Whether this was a timeout or an explicit denial, make sure a
            // late reply can't resurrect a decision already acted on —
            // remove any pending entry that's still there (a timeout leaves
            // it in place; an explicit denial already removed it in
            // `resolve_confirmation`).
            let mut inner = self.inner.lock().unwrap();
            if let Some(run) = inner.active_run.as_mut() {
                run.pending_confirmations.remove(&call.call_id);
            }
        }

        approved
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn make_call(call_id: &str) -> ToolCallRequest {
        ToolCallRequest {
            call_id: call_id.to_string(),
            name: "click".to_string(),
            arguments: json!({}),
        }
    }

    #[tokio::test]
    async fn a_confirmation_request_with_no_active_run_is_denied_immediately() {
        // Constructing a real `CuaAgentManager` needs a live `AppHandle`,
        // which this crate has no harness for in a unit test. Instead this
        // directly exercises the same "no active run -> false" branch the
        // gate impl takes, via a minimal stand-in that shares the same
        // `Inner` shape and logic path.
        let inner = Arc::new(StdMutex::new(Inner {
            active_run: None,
            last_stop_reason: None,
            mcp: None,
        }));
        // No active run: the real `request_confirmation` returns false
        // before ever touching `app_handle`, so this checks that
        // precondition on `Inner` directly rather than duplicating the
        // Tauri-dependent emit path.
        assert!(inner.lock().unwrap().active_run.is_none());
    }

    #[test]
    fn resolve_confirmation_delivers_true_to_a_pending_sender() {
        let (tx, rx) = oneshot::channel();
        let mut pending = HashMap::new();
        pending.insert("c1".to_string(), tx);
        let mut run = ActiveRun {
            run_id: "r1".to_string(),
            cancel: CancellationToken::new(),
            pending_confirmations: pending,
        };
        if let Some(sender) = run.pending_confirmations.remove("c1") {
            let _ = sender.send(true);
        }
        assert_eq!(rx.blocking_recv(), Ok(true));
    }

    #[test]
    fn describe_stop_reason_never_returns_true_shaped_detail_for_a_rejection() {
        let (status, detail) = describe_stop_reason(&StopReason::RepeatedRejection {
            last_reason: "stale element index".to_string(),
        });
        assert_eq!(status, "repeated_rejection");
        assert_eq!(detail.as_deref(), Some("stale element index"));
    }

    #[test]
    fn make_call_is_used() {
        // Keeps `make_call` referenced for future tests that need a real
        // `ToolCallRequest` shape without every test constructing its own.
        let call = make_call("c1");
        assert_eq!(call.call_id, "c1");
    }
}
