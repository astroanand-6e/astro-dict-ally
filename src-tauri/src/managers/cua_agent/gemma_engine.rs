//! `src/managers/cua_agent/gemma_engine.rs` — `GemmaHttpEngine`, the second
//! concrete `InferenceEngine` (`engine.rs`), added by T-070 alongside
//! `lfm_engine.rs`'s `LfmHttpEngine` — **not replacing it**. `manager.rs`
//! picks between the two at `start_run` time based on the
//! `cua_agent_brain` setting, so the app can fall back to LFM if Gemma
//! proves unworkable in practice.
//!
//! **Why this task exists despite T-069's negative grounding result**
//! (`docs/GEMMA-VLM-EVAL.md`: Gemma 4 12B scored 6%/12% in-box vs LFM's
//! 32%/29% on single-shot bbox grounding): that number does not gate this
//! decision. The click path here never sends the model raw coordinates —
//! `turn_loop.rs` hands the model an element list and only ever accepts
//! `element_index`/labels back (`policy.rs` hard-rejects a raw x/y
//! argument). The decisive fact is context size: a real AX tree is ~59,400
//! tokens (`docs/CUA-BRAIN.md` §3), against LFM's 16,384-token window —
//! LFM cannot hold one. Gemma 4 12B's 256K context can. This engine exists
//! to let the turn loop actually use that headroom; it is not a grounding
//! upgrade.
//!
//! Structurally this mirrors `lfm_engine.rs` almost exactly (same
//! perceive/describe/parse/resolve shape, same
//! `element_resolution`/AMBIGUOUS-retry contract, same "never trust a raw
//! coordinate" rule) — the only real differences are:
//! 1. **Parsing**: [`tool_call_parser::parse_gemma_tool_calls`] instead of
//!    [`tool_call_parser::parse_tool_calls`] — Gemma's wire format
//!    (`<|tool_call>call:name{...}<tool_call|>`) is unrelated to LFM's
//!    Pythonic one; see that module's doc comment for both.
//! 2. **Prompt wording**: tells the model to emit Gemma's own wire shape,
//!    not LFM's.
//!
//! Everything downstream of `InferenceEngine` (`policy.rs`, the
//! confirmation gate, `TranscriptWriter`, `mcp_client.rs`,
//! `element_resolution.rs`) needed NO changes — this engine produces the
//! exact same `EngineTurn`/`ToolCallRequest` shapes `LfmHttpEngine` does.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::managers::screen_capture::{self, ScreenCaptureContext};
use crate::managers::vlm_client::{DescribeResponse, HttpVlmClient};

use super::element_resolution::{self, AXElement, Outcome, ResolutionQuery};
use super::engine::{
    AgentMessage, EngineError, EngineTurn, InferenceEngine, ToolCallRequest, ToolSchema,
};
use super::tool_call_parser::{self, ParsedArgValue, ParsedToolCall};

/// Same reasoning as `lfm_engine::MAX_DISAMBIGUATION_RETRIES` — one retry,
/// not unlimited.
const MAX_DISAMBIGUATION_RETRIES: u32 = 1;

pub struct GemmaHttpEngine {
    vlm: Arc<HttpVlmClient>,
    step_counter: AtomicU32,
}

impl GemmaHttpEngine {
    pub fn new(vlm: Arc<HttpVlmClient>) -> Self {
        Self {
            vlm,
            step_counter: AtomicU32::new(0),
        }
    }

    async fn describe(
        &self,
        prompt: String,
    ) -> Result<(ScreenCaptureContext, DescribeResponse), EngineError> {
        let vlm = self.vlm.clone();
        // Same off-tokio-thread reasoning as `LfmHttpEngine::describe`:
        // both the native capture and `reqwest::blocking` inside
        // `describe_screen` do blocking IO.
        tauri::async_runtime::spawn_blocking(move || {
            let context = screen_capture::capture_screen_with_context()
                .map_err(|e| EngineError::Transport(format!("screen capture failed: {e}")))?;
            let response = vlm
                .describe_screen(&context.png, &prompt)
                .map_err(|e| EngineError::Transport(format!("VLM request failed: {e}")))?;
            Ok::<_, EngineError>((context, response))
        })
        .await
        .map_err(|e| EngineError::Transport(format!("engine task panicked: {e}")))?
    }
}

/// See `lfm_engine::ParsedResponse` — identical shape and reasoning, kept as
/// a separate type rather than shared so this engine's parse path stays
/// self-contained (no coupling to `lfm_engine`'s private internals).
struct ParsedResponse {
    calls: Vec<ParsedToolCall>,
    #[allow(dead_code)]
    hint_point: Option<(f64, f64)>,
}

/// Try Gemma's own wire format first; fall back to the same bbox+label
/// shape `/describe` actually returns (per `docs/VLM-SERVER.md`) that
/// `lfm_engine.rs` falls back to — the server-side response contract is
/// backend-agnostic, so this fallback applies equally here.
fn extract_parsed_response(response: &DescribeResponse) -> Option<ParsedResponse> {
    if let Ok(calls) = tool_call_parser::parse_gemma_tool_calls(&response.raw) {
        if !calls.is_empty() {
            return Some(ParsedResponse {
                calls,
                hint_point: None,
            });
        }
    }
    implicit_click_from_bbox_response(response).map(|(call, hint)| ParsedResponse {
        calls: vec![call],
        hint_point: Some(hint),
    })
}

/// Identical to `lfm_engine::implicit_click_from_bbox_response` — see that
/// function's doc comment for the full reasoning (a raw pixel point is
/// never itself a valid click argument; the bbox center only proves the
/// response was bbox-shaped en route to a label-based `click` call).
fn implicit_click_from_bbox_response(
    response: &DescribeResponse,
) -> Option<(ParsedToolCall, (f64, f64))> {
    let tool_call = response.tool_call.as_ref()?;
    let center = tool_call.get("center_px")?.as_array()?;
    let (x, y) = match center.as_slice() {
        [x, y] => (x.as_f64()?, y.as_f64()?),
        _ => return None,
    };
    let label =
        extract_label_field(&response.raw).or_else(|| extract_label_field(&response.text))?;

    let mut arguments = std::collections::HashMap::new();
    arguments.insert("element_id".to_string(), ParsedArgValue::Str(label));
    Some((
        ParsedToolCall {
            name: "click".to_string(),
            arguments,
        },
        (x, y),
    ))
}

/// Identical to `lfm_engine::extract_label_field` — see that function.
fn extract_label_field(text: &str) -> Option<String> {
    let key_pos = text.find("\"label\"")?;
    let after_key = &text[key_pos + "\"label\"".len()..];
    let colon_pos = after_key.find(':')?;
    let after_colon = after_key[colon_pos + 1..].trim_start();
    let mut chars = after_colon.char_indices();
    let (_, first) = chars.next()?;
    if first != '"' {
        return None;
    }
    let mut out = String::new();
    let mut escaped = false;
    for (_, c) in chars {
        if escaped {
            out.push(c);
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '"' => return Some(out),
            other => out.push(other),
        }
    }
    None
}

#[async_trait]
impl InferenceEngine for GemmaHttpEngine {
    async fn generate(
        &self,
        messages: &[AgentMessage],
        tools: &[ToolSchema],
    ) -> Result<EngineTurn, EngineError> {
        let step = self.step_counter.fetch_add(1, Ordering::SeqCst);
        let prompt = build_prompt(messages, tools);
        let (context, response) = self.describe(prompt).await?;

        let Some(parsed) = extract_parsed_response(&response) else {
            return Ok(classify_plain_text(&response.raw));
        };

        let window =
            FrontmostWindow::from_shareable_content(context.shareable_content_json.as_deref());
        let elements = match &context.ax_tree_json {
            Some(json) => {
                let tree: Value = serde_json::from_str(json).map_err(|e| {
                    EngineError::Malformed(format!("ax_tree_json did not parse as JSON: {e}"))
                })?;
                element_resolution::flatten_native_ax_tree(&tree, &window.window_id_str())
            }
            None => Vec::new(),
        };

        let mut tool_calls = Vec::with_capacity(parsed.calls.len());
        for (index, call) in parsed.calls.into_iter().enumerate() {
            let call_id = format!("{step}-{index}");
            let resolved = resolve_call(&call, &elements, &window, call_id.clone());
            match resolved {
                Ok(request) => tool_calls.push(request),
                Err(ResolveOutcome::Ambiguous(candidates_summary)) => {
                    return self
                        .retry_with_disambiguation(messages, tools, &candidates_summary)
                        .await;
                }
                Err(ResolveOutcome::Failed(detail)) => {
                    return Err(EngineError::Malformed(detail));
                }
            }
        }

        Ok(EngineTurn::ToolCalls(tool_calls))
    }
}

impl GemmaHttpEngine {
    async fn retry_with_disambiguation(
        &self,
        messages: &[AgentMessage],
        tools: &[ToolSchema],
        candidates_summary: &str,
    ) -> Result<EngineTurn, EngineError> {
        let mut retries = 0;
        let mut summary = candidates_summary.to_string();
        loop {
            if retries >= MAX_DISAMBIGUATION_RETRIES {
                return Err(EngineError::Malformed(format!(
                    "element label stayed ambiguous after {retries} re-prompt(s): {summary}"
                )));
            }
            retries += 1;
            let step = self.step_counter.fetch_add(1, Ordering::SeqCst);
            let prompt = format!(
                "{}\n\nThe label you named matches more than one element on screen. \
                 Reply with exactly one tool call, using one of these candidates: {summary}",
                build_prompt(messages, tools)
            );
            let (context, response) = self.describe(prompt).await?;
            let Some(parsed) = extract_parsed_response(&response) else {
                return Ok(classify_plain_text(&response.raw));
            };
            let window =
                FrontmostWindow::from_shareable_content(context.shareable_content_json.as_deref());
            let elements = match &context.ax_tree_json {
                Some(json) => {
                    let tree: Value = serde_json::from_str(json).map_err(|e| {
                        EngineError::Malformed(format!("ax_tree_json did not parse as JSON: {e}"))
                    })?;
                    element_resolution::flatten_native_ax_tree(&tree, &window.window_id_str())
                }
                None => Vec::new(),
            };

            let mut tool_calls = Vec::with_capacity(parsed.calls.len());
            let mut still_ambiguous = None;
            for (index, call) in parsed.calls.into_iter().enumerate() {
                let call_id = format!("{step}-{index}");
                match resolve_call(&call, &elements, &window, call_id) {
                    Ok(request) => tool_calls.push(request),
                    Err(ResolveOutcome::Ambiguous(next_summary)) => {
                        still_ambiguous = Some(next_summary);
                        break;
                    }
                    Err(ResolveOutcome::Failed(detail)) => {
                        return Err(EngineError::Malformed(detail))
                    }
                }
            }
            match still_ambiguous {
                Some(next_summary) => summary = next_summary,
                None => return Ok(EngineTurn::ToolCalls(tool_calls)),
            }
        }
    }
}

#[derive(Debug)]
enum ResolveOutcome {
    Ambiguous(String),
    Failed(String),
}

/// Identical resolution rule to `lfm_engine::resolve_call` — every
/// non-integer argument value is routed through `element_resolution`, never
/// trusted as a raw coordinate.
fn resolve_call(
    call: &ParsedToolCall,
    elements: &[AXElement],
    window: &FrontmostWindow,
    call_id: String,
) -> Result<ToolCallRequest, ResolveOutcome> {
    let mut arguments = serde_json::Map::new();
    for (key, value) in &call.arguments {
        if let Some(label) = value.as_str().filter(|_| value.is_non_integer()) {
            if elements.is_empty() {
                return Err(ResolveOutcome::Failed(format!(
                    "'{}' named element {label:?} by label but no AX tree was available this turn \
                     to resolve it against — refusing to guess an element_index",
                    call.name
                )));
            }
            let query = ResolutionQuery::new(label).with_active_window(window.window_id_str());
            let result = element_resolution::resolve(elements, &query);
            match result.outcome {
                Outcome::Match => {
                    let best = result.best.expect("Match outcome always carries `best`");
                    arguments.insert(
                        "element_index".to_string(),
                        serde_json::json!(best.element.element_index),
                    );
                    if let Some(pid) = window.pid {
                        arguments.insert("pid".to_string(), serde_json::json!(pid));
                    }
                    if let Some(window_id) = window.window_id {
                        arguments.insert("window_id".to_string(), serde_json::json!(window_id));
                    }
                }
                Outcome::Ambiguous => {
                    let summary = summarize_candidates(&result);
                    return Err(ResolveOutcome::Ambiguous(summary));
                }
                Outcome::NotFound => {
                    return Err(ResolveOutcome::Failed(format!(
                        "'{}' named element {label:?}, which matched nothing on screen: {}",
                        call.name, result.reason
                    )));
                }
            }
        } else {
            arguments.insert(key.clone(), value.to_json());
        }
    }

    Ok(ToolCallRequest {
        call_id,
        name: call.name.clone(),
        arguments: Value::Object(arguments),
    })
}

fn summarize_candidates(result: &element_resolution::ResolutionResult) -> String {
    result
        .candidates
        .iter()
        .map(|c| {
            format!(
                "element_index {} ({}, matched via {})",
                c.element.element_index, c.element.role, c.matched_field
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Identical to `lfm_engine::FrontmostWindow` — see that struct's doc
/// comment for the heuristic and its caveats.
struct FrontmostWindow {
    pid: Option<u64>,
    window_id: Option<u64>,
}

impl FrontmostWindow {
    fn from_shareable_content(json: Option<&str>) -> Self {
        let Some(json) = json else {
            return Self {
                pid: None,
                window_id: None,
            };
        };
        let Ok(parsed) = serde_json::from_str::<Value>(json) else {
            return Self {
                pid: None,
                window_id: None,
            };
        };
        let Some(windows) = parsed.get("windows").and_then(Value::as_array) else {
            return Self {
                pid: None,
                window_id: None,
            };
        };
        let frontmost = windows.iter().find(|w| {
            let layer_is_normal = w.get("layer").and_then(Value::as_i64) == Some(0);
            let on_screen = w
                .get("is_on_screen")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            layer_is_normal && on_screen
        });
        match frontmost {
            Some(w) => Self {
                pid: w.get("owner_pid").and_then(Value::as_u64),
                window_id: w.get("window_id").and_then(Value::as_u64),
            },
            None => Self {
                pid: None,
                window_id: None,
            },
        }
    }

    fn window_id_str(&self) -> String {
        match self.window_id {
            Some(id) => id.to_string(),
            None => "unknown-window".to_string(),
        }
    }
}

/// Builds the prompt sent to `/describe`. Same structure as
/// `lfm_engine::build_prompt`, but tells the model to answer in Gemma's own
/// wire shape (`<|tool_call>call:name{...}<tool_call|>`) instead of LFM's
/// Pythonic one — see `tool_call_parser.rs`'s module doc comment for where
/// this shape was measured (`docs/GEMMA-VLM-EVAL.md` §3).
fn build_prompt(messages: &[AgentMessage], tools: &[ToolSchema]) -> String {
    let mut out = String::new();
    out.push_str("You control this computer's screen through the following tools:\n");
    for tool in tools {
        out.push_str(&format!("- {}: {}\n", tool.name, tool.description));
    }
    out.push_str(
        "\nWhen you act, reply with exactly one tool call wrapped as \
         <|tool_call>call:name{key:<|\"|>value<|\"|>}<tool_call|>, e.g. \
         <|tool_call>call:click{element_id:<|\"|>Submit<|\"|>}<tool_call|>. \
         Name elements by their visible on-screen label, not a coordinate or index.\n\n",
    );
    out.push_str("Conversation so far:\n");
    for message in messages {
        match message {
            AgentMessage::System { text } => out.push_str(&format!("System: {text}\n")),
            AgentMessage::User { text } => out.push_str(&format!("User: {text}\n")),
            AgentMessage::Assistant { text, tool_calls } => {
                if let Some(text) = text {
                    out.push_str(&format!("Assistant: {text}\n"));
                }
                for call in tool_calls {
                    out.push_str(&format!(
                        "Assistant called: {}({})\n",
                        call.name, call.arguments
                    ));
                }
            }
            AgentMessage::Tool { result, .. } => match result {
                super::engine::ToolCallOutcome::Ok { summary } => {
                    out.push_str(&format!("Tool result: {summary}\n"))
                }
                super::engine::ToolCallOutcome::Err { detail } => {
                    out.push_str(&format!("Tool error: {detail}\n"))
                }
                super::engine::ToolCallOutcome::Rejected { reason } => {
                    out.push_str(&format!("Tool call rejected: {reason}\n"))
                }
            },
        }
    }
    out
}

/// Identical to `lfm_engine::classify_plain_text` — same crude, unmeasured
/// heuristic (see that function's doc comment).
fn classify_plain_text(text: &str) -> EngineTurn {
    let trimmed = text.trim();
    if trimmed.ends_with('?') {
        EngineTurn::ClarifyingQuestion {
            text: trimmed.to_string(),
        }
    } else {
        EngineTurn::FinalAnswer {
            text: trimmed.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_plain_text_treats_a_question_mark_as_a_clarifying_question() {
        assert_eq!(
            classify_plain_text("Which window do you mean?"),
            EngineTurn::ClarifyingQuestion {
                text: "Which window do you mean?".to_string()
            }
        );
    }

    #[test]
    fn classify_plain_text_treats_anything_else_as_a_final_answer() {
        assert_eq!(
            classify_plain_text("Done, the file was saved."),
            EngineTurn::FinalAnswer {
                text: "Done, the file was saved.".to_string()
            }
        );
    }

    #[test]
    fn extract_parsed_response_prefers_gemmas_own_wire_format_when_present() {
        let response = DescribeResponse {
            text: String::new(),
            tool_call: Some(serde_json::json!({"center_px": [1.0, 2.0]})),
            raw: "<|tool_call>call:click{element_id:<|\"|>Submit<|\"|>}<tool_call|>".to_string(),
        };
        let parsed = extract_parsed_response(&response).expect("should parse");
        assert_eq!(parsed.calls.len(), 1);
        assert_eq!(parsed.calls[0].name, "click");
        // Gemma's own wire path never carries a hint point — only the bbox
        // fallback does.
        assert_eq!(parsed.hint_point, None);
    }

    #[test]
    fn extract_parsed_response_falls_back_to_the_bbox_shape_when_gemma_wire_format_is_absent() {
        let response = DescribeResponse {
            text: String::new(),
            tool_call: Some(serde_json::json!({"center_px": [10.0, 20.0]})),
            raw: r#"[{"bbox_2d": [1, 2, 3, 4], "label": "Delete"}]"#.to_string(),
        };
        let parsed = extract_parsed_response(&response).expect("should fall back to bbox parsing");
        assert_eq!(parsed.calls[0].name, "click");
        assert_eq!(parsed.hint_point, Some((10.0, 20.0)));
    }

    #[test]
    fn extract_parsed_response_is_none_for_plain_prose() {
        let response = DescribeResponse {
            text: "Nothing to click here.".to_string(),
            tool_call: None,
            raw: "Nothing to click here.".to_string(),
        };
        assert!(extract_parsed_response(&response).is_none());
    }

    #[test]
    fn extract_parsed_response_does_not_fabricate_a_call_from_malformed_gemma_output() {
        // Truncated mid-call, no closing '}' — the Gemma parser fails
        // closed, and there is no bbox tool_call to fall back to either.
        let response = DescribeResponse {
            text: "".to_string(),
            tool_call: None,
            raw: "<|tool_call>call:click{element_id:<|\"|>Sub".to_string(),
        };
        assert!(extract_parsed_response(&response).is_none());
    }

    #[test]
    fn resolve_call_resolves_a_string_label_against_the_ax_tree() {
        let tree = serde_json::json!({
            "role": "AXWindow",
            "children": [
                {"role": "AXButton", "title": "Submit", "x": 0.0, "y": 0.0, "width": 10.0, "height": 10.0},
            ]
        });
        let elements = element_resolution::flatten_native_ax_tree(&tree, "win-1");
        let call = ParsedToolCall {
            name: "click".to_string(),
            arguments: [(
                "element_id".to_string(),
                tool_call_parser::ParsedArgValue::Str("Submit".to_string()),
            )]
            .into_iter()
            .collect(),
        };
        let window = FrontmostWindow {
            pid: Some(1),
            window_id: Some(2),
        };
        let request = resolve_call(&call, &elements, &window, "0-0".to_string()).unwrap();
        assert_eq!(request.arguments["element_index"], serde_json::json!(1));
        assert_eq!(request.arguments["pid"], serde_json::json!(1));
        assert_eq!(request.arguments["window_id"], serde_json::json!(2));
        assert!(!request
            .arguments
            .as_object()
            .unwrap()
            .contains_key("element_id"));
    }

    #[test]
    fn resolve_call_refuses_to_guess_when_the_ax_tree_is_missing() {
        let call = ParsedToolCall {
            name: "click".to_string(),
            arguments: [(
                "element_id".to_string(),
                tool_call_parser::ParsedArgValue::Str("Submit".to_string()),
            )]
            .into_iter()
            .collect(),
        };
        let window = FrontmostWindow {
            pid: None,
            window_id: None,
        };
        let err = resolve_call(&call, &[], &window, "0-0".to_string()).unwrap_err();
        assert!(matches!(err, ResolveOutcome::Failed(_)));
    }

    #[test]
    fn resolve_call_reports_ambiguous_rather_than_guessing() {
        let tree = serde_json::json!({
            "role": "AXWindow",
            "children": [
                {"role": "AXButton", "title": "Open"},
                {"role": "AXButton", "title": "Open"},
            ]
        });
        let elements = element_resolution::flatten_native_ax_tree(&tree, "win-1");
        let call = ParsedToolCall {
            name: "click".to_string(),
            arguments: [(
                "element_id".to_string(),
                tool_call_parser::ParsedArgValue::Str("Open".to_string()),
            )]
            .into_iter()
            .collect(),
        };
        let window = FrontmostWindow {
            pid: None,
            window_id: None,
        };
        let err = resolve_call(&call, &elements, &window, "0-0".to_string()).unwrap_err();
        assert!(matches!(err, ResolveOutcome::Ambiguous(_)));
    }

    #[test]
    fn frontmost_window_picks_the_layer_zero_on_screen_window() {
        let json = serde_json::json!({
            "windows": [
                {"window_id": 99, "layer": 1, "is_on_screen": true, "owner_pid": 111},
                {"window_id": 42, "layer": 0, "is_on_screen": true, "owner_pid": 222},
            ],
            "applications": []
        })
        .to_string();
        let window = FrontmostWindow::from_shareable_content(Some(&json));
        assert_eq!(window.window_id, Some(42));
        assert_eq!(window.pid, Some(222));
    }
}
