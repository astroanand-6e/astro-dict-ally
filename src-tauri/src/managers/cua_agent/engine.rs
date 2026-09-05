//! The engine seam — `src/managers/cua_agent/engine.rs`, per `docs/AGENT-LOOP.md`
//! §2. `ToolSchema`/`AgentMessage`/`EngineTurn`/`ToolCallRequest` are the only
//! shapes that cross from the MCP side (`mcp_client.rs`, filtered by
//! `policy::filter_exposed_tools`) to the model side. `InferenceEngine` is the
//! trait T-047's chosen backend implements; nothing here assumes which one.

use serde::{Deserialize, Serialize};

/// Engine-agnostic tool schema. Built from `McpToolSchema` (`mcp_client.rs`)
/// after `policy::filter_exposed_tools` has already removed anything Astro
/// will never let the model call — an `InferenceEngine` never sees a raw,
/// unfiltered MCP tool.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolSchema {
    pub name: String,
    pub description: String,
    /// JSON Schema, passed through opaquely — `docs/MCP-SURFACE.md` §2
    /// confirms the exact `type`/`required` shape per field is not
    /// statically recoverable, so this stays a `Value` rather than a typed
    /// struct; nothing in this crate parses it beyond the policy layer's
    /// own structural checks (`policy::validate_before_call`).
    pub input_schema: serde_json::Value,
}

/// A single request the model made to call a tool. `call_id` is assumed
/// present per `docs/MCP-SURFACE.md` §5's caveat — an engine whose native
/// wire format has no per-call id (e.g. a bare Pythonic call-list) must
/// synthesize its own (`format!("{step}-{index}")` is a reasonable default)
/// purely to populate this field; that is the concrete engine's problem, not
/// this trait's.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCallRequest {
    pub call_id: String,
    pub name: String,
    pub arguments: serde_json::Value,
}

/// The result of a tool call, folded back into the conversation as a `Tool`
/// message. `Rejected` carries the policy's own reason string (not a
/// `RejectionReason` value — `engine.rs` does not depend on `policy.rs`'s
/// types, only on this crate's own `AgentMessage` shape, so the reason is
/// pre-formatted text by the time it lands here).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ToolCallOutcome {
    Ok { summary: String },
    Err { detail: String },
    Rejected { reason: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum AgentMessage {
    User {
        text: String,
    },
    Assistant {
        text: Option<String>,
        tool_calls: Vec<ToolCallRequest>,
    },
    Tool {
        call_id: String,
        result: ToolCallOutcome,
    },
    /// T-088: a note the loop itself injected — currently only
    /// `budget.rs::maybe_compact`'s folded-history summary — not something
    /// the user, model, or a tool actually said or produced. Added rather
    /// than reusing `User`/`Assistant`/`Tool` for that purpose; see
    /// `budget.rs`'s module doc comment for why compaction needs this at
    /// all (this crate has no separate system-role message today, unlike
    /// the Python sibling harness's `Message("system", ...)`).
    System {
        text: String,
    },
}

/// What the model produced this turn. `ClarifyingQuestion` is kept distinct
/// from `FinalAnswer` because the turn loop's stopping condition and the
/// refusal path both branch on it explicitly (`docs/AGENT-LOOP.md` §2, §4).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum EngineTurn {
    ToolCalls(Vec<ToolCallRequest>),
    FinalAnswer { text: String },
    ClarifyingQuestion { text: String },
}

/// Hand-rolled `Display`/`Error` rather than pulling in `thiserror` as a new
/// direct dependency — `docs/MCP-SURFACE.md` §4 only vetted `async-trait` and
/// `tokio-util` against the existing lockfile; `thiserror` is present only
/// transitively (at two conflicting versions), so declaring it directly here
/// would be exactly the kind of unverified-dependency risk that doc flagged.
#[derive(Debug, Clone)]
pub enum EngineError {
    Transport(String),
    Malformed(String),
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EngineError::Transport(s) => write!(f, "engine transport error: {s}"),
            EngineError::Malformed(s) => {
                write!(f, "engine returned a turn this trait could not parse: {s}")
            }
        }
    }
}

impl std::error::Error for EngineError {}

/// THE SEAM. T-047 picks the concrete implementation (local MLX process, an
/// HTTP-served model, a GGUF/llama.cpp path via `transcribe-cpp`, anything
/// else) — the turn loop only ever holds an `Arc<dyn InferenceEngine>` and
/// never touches how a completion is actually produced. Per
/// `docs/MCP-SURFACE.md` §5, the trait does not need to change to "absorb" an
/// engine-specific tool-call wire format (Gemma's presumed JSON-object
/// convention, LFM2.5-VL's `<|tool_call_start|>`-wrapped Pythonic list, or
/// anything else): that parsing happens entirely inside each engine's own
/// `generate()` body, which must produce the shared `EngineTurn` shape no
/// matter what it parsed to get there.
#[async_trait::async_trait]
pub trait InferenceEngine: Send + Sync {
    async fn generate(
        &self,
        messages: &[AgentMessage],
        tools: &[ToolSchema],
    ) -> Result<EngineTurn, EngineError>;
}

/// A deterministic, canned-response `InferenceEngine` — not a real model of
/// any kind. This is what `docs/T-046`'s task explicitly asked for in place
/// of an LFM/Gemma engine implementation ("a stub/mock engine is correct"):
/// it exists so `turn_loop.rs` can be unit-tested end to end without any
/// inference backend existing yet, proving the seam is load-bearing rather
/// than aspirational. Scripted via a `VecDeque` of turns to return in order;
/// panics (test-only failure, not a production path) if asked for more turns
/// than were scripted.
#[cfg(any(test, feature = "test-support"))]
pub struct ScriptedEngine {
    turns: std::sync::Mutex<std::collections::VecDeque<EngineTurn>>,
}

#[cfg(any(test, feature = "test-support"))]
impl ScriptedEngine {
    pub fn new(turns: Vec<EngineTurn>) -> Self {
        Self {
            turns: std::sync::Mutex::new(turns.into_iter().collect()),
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
#[async_trait::async_trait]
impl InferenceEngine for ScriptedEngine {
    async fn generate(
        &self,
        _messages: &[AgentMessage],
        _tools: &[ToolSchema],
    ) -> Result<EngineTurn, EngineError> {
        self.turns.lock().unwrap().pop_front().ok_or_else(|| {
            EngineError::Malformed("ScriptedEngine ran out of scripted turns".into())
        })
    }
}
