//! The MCP client + turn-loop layer that sits on top of
//! `cua_driver::CuaDriverClient::take_stdio()` — see `docs/AGENT-LOOP.md` for
//! the design this implements, and the addendum at the bottom of that file
//! for what actually landed vs. what the design sketched.
//!
//! **Wired into `lib.rs` as of T-065** (`docs/CUA-INTEGRATION.md` has the
//! full data-flow accounting): `manager.rs`'s `CuaAgentManager` is
//! constructed once in `lib.rs` alongside `CuaDriverClient`/`HttpVlmClient`,
//! managed as Tauri state, and driven by `cua_agent_start`/`cua_agent_abort`/
//! `cua_agent_status`/`cua_agent_resolve_confirmation` in `shortcut/mod.rs`.
//! This module tree is tested against mocks only — no real `cua-driver`
//! binary exists on this machine and the task boundaries forbid invoking
//! one, so the full chain from a Tauri command down to a real click is
//! wired, not proven end to end.

pub mod budget;
pub mod element_resolution;
pub mod engine;
pub mod gemma_engine;
pub mod lfm_engine;
pub mod manager;
pub mod mcp_client;
pub mod policy;
pub mod retry;
pub mod tool_call_parser;
pub mod transcript;
pub mod turn_loop;
pub mod visual_protocol;

#[allow(unused_imports)]
pub use visual_protocol::{
    parse_visual_targets, strip_tags_for_speech, tool_call_to_visual_target, VisualTarget,
};
// addendum describes — nothing in this codebase constructs a `TurnLoop` yet,
// so these are currently only consumed by this module tree's own tests.
// `#[allow(unused_imports)]` rather than deleting the re-export: pruning an
// intentionally-public surface just to silence a warning would make the next
// wiring task re-discover each name one compiler error at a time.
#[allow(unused_imports)]
pub use budget::{context_window_for, TokenBudget, DEFAULT_CONTEXT_WINDOW};
#[allow(unused_imports)]
pub use element_resolution::{AXElement, Outcome, ResolutionQuery, ResolutionResult};
#[allow(unused_imports)]
pub use engine::{
    AgentMessage, EngineError, EngineTurn, InferenceEngine, ToolCallOutcome, ToolCallRequest,
    ToolSchema,
};
#[allow(unused_imports)]
pub use gemma_engine::GemmaHttpEngine;
#[allow(unused_imports)]
pub use lfm_engine::LfmHttpEngine;
pub use manager::{
    CuaAgentConfirmationRequired, CuaAgentManager, CuaAgentRunFinished, CuaAgentRunStatus,
};
#[allow(unused_imports)]
pub use mcp_client::{
    McpClient, McpContentBlock, McpError, McpToolResult, McpToolSchema, ServerInfo,
};
#[allow(unused_imports)]
pub use policy::{LoopObservedState, RejectionReason, ToolCallPolicy};
#[allow(unused_imports)]
pub use retry::{RetryOutcome, RetryPolicy, Rng};
#[allow(unused_imports)]
pub use tool_call_parser::{ParseError, ParsedArgValue, ParsedToolCall};
#[allow(unused_imports)]
pub use turn_loop::{ConfirmationGate, McpToolSource, StopReason, TurnLoop, TurnLoopConfig};
