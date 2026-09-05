//! The MCP client + turn-loop layer that sits on top of
//! `cua_driver::CuaDriverClient::take_stdio()` — see `docs/AGENT-LOOP.md` for
//! the design this implements, and the addendum at the bottom of that file
//! for what actually landed vs. what the design sketched.
//!
//! **Not yet wired into `lib.rs`.** This module tree is complete and tested
//! against mocks (no real `cua-driver` binary exists on this machine and the
//! task boundaries forbid invoking one), but nothing in `lib.rs` constructs
//! a `TurnLoop`/`CuaAgentManager` yet, and no new Tauri command exposes
//! `TurnLoop::run` to the frontend. That wiring — plus the confirmation-gate
//! event/command round trip `docs/AGENT-LOOP.md` §4 sketches — is follow-up
//! work, tracked in the doc addendum.

pub mod element_resolution;
pub mod engine;
pub mod lfm_engine;
pub mod mcp_client;
pub mod policy;
pub mod tool_call_parser;
pub mod transcript;
pub mod turn_loop;

// Re-exported for the future `lib.rs`/`CuaAgentManager` wiring the doc
// addendum describes — nothing in this codebase constructs a `TurnLoop` yet,
// so these are currently only consumed by this module tree's own tests.
// `#[allow(unused_imports)]` rather than deleting the re-export: pruning an
// intentionally-public surface just to silence a warning would make the next
// wiring task re-discover each name one compiler error at a time.
#[allow(unused_imports)]
pub use engine::{
    AgentMessage, EngineError, EngineTurn, InferenceEngine, ToolCallOutcome, ToolCallRequest,
    ToolSchema,
};
#[allow(unused_imports)]
pub use mcp_client::{
    McpClient, McpContentBlock, McpError, McpToolResult, McpToolSchema, ServerInfo,
};
#[allow(unused_imports)]
pub use policy::{LoopObservedState, RejectionReason, ToolCallPolicy};
#[allow(unused_imports)]
pub use turn_loop::{ConfirmationGate, McpToolSource, StopReason, TurnLoop, TurnLoopConfig};
#[allow(unused_imports)]
pub use element_resolution::{AXElement, Outcome, ResolutionQuery, ResolutionResult};
#[allow(unused_imports)]
pub use lfm_engine::LfmHttpEngine;
#[allow(unused_imports)]
pub use tool_call_parser::{ParseError, ParsedArgValue, ParsedToolCall};
