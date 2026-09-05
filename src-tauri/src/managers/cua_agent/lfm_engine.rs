//! `src/managers/cua_agent/lfm_engine.rs` — `LfmHttpEngine`, the
//! `InferenceEngine` (`engine.rs`) that joins the turn loop
//! (`turn_loop.rs`, T-046) to the local VLM HTTP server
//! (`server/vlm/serve_http.py`, T-060) via `vlm_client::HttpVlmClient`
//! (T-056). Per T-063 item 1, this is the keystone seam: every other piece
//! in this crate was already tested against mocks (`ScriptedEngine`); this
//! is the first concrete engine that actually calls out to a model.
//!
//! One `generate()` call does, in order:
//! 1. **Perceive** — `screen_capture::capture_screen_with_context()`
//!    (fixture -> native ScreenCaptureKit -> `screencapture` shell-out, per
//!    that module's own priority).
//! 2. **Describe** — `HttpVlmClient::describe_screen()`, sending the
//!    screenshot plus a prompt built from `messages`/`tools`.
//! 3. **Parse** — two paths, tried in order, because **the wire format T-055
//!    measured and the wire format T-060 actually shipped are not the same
//!    thing** (a real discrepancy between artifacts this task inherited, not
//!    invented — see `docs/CUA-INTEGRATION.md` for the full accounting):
//!    - a) [`tool_call_parser::parse_tool_calls`] on `raw`, for LFM's
//!      `<|tool_call_start|>[...]\|tool_call_end|>` Pythonic syntax T-055
//!      measured directly against the model. `docs/VLM-SERVER.md`'s own
//!      "what this does not do" section says a tool-schema/structured-call
//!      contract on `/describe` is an explicit future negotiation, not
//!      something T-060 built — so in practice this path is future-proofing,
//!      not what the server returns today.
//!    - b) failing that, an **implicit single click** synthesized from what
//!      `/describe` actually returns per the ratified contract: a
//!      `tool_call` bbox object (`center_px`) plus a self-labeled entry in
//!      the model's raw text (`"label": "Save"`, per `docs/VLM-SERVER.md`'s
//!      measured example). [`implicit_click_from_bbox_response`] builds a
//!      synthetic `click(element_id=<label>)` call from this; the bbox
//!      center is extracted only to confirm the response is bbox-shaped —
//!      it is never used as the click's actual coordinates
//!      (`policy.rs` hard-rejects a raw coordinate argument on any real
//!      call) and, since T-067, is no longer threaded into
//!      `element_resolution` as a tiebreak hint either — T-064 measured that
//!      hint at 32% in-box / 0-of-14 on small targets
//!      (`docs/LFM-GROUNDING-REAL.md`), so the disambiguator that consumed
//!      it was removed outright (`docs/ELEMENT-RESOLUTION.md`). This assumes
//!      the caller always wants "click" — `/describe` has no field naming
//!      the intended action, so that assumption is disclosed in
//!      `docs/CUA-INTEGRATION.md`, not hidden here.
//!    A response with neither shape present is treated as prose — folded
//!    into `EngineTurn::FinalAnswer`/`ClarifyingQuestion` by the crude
//!    "ends with '?'" heuristic in [`classify_plain_text`], **not measured
//!    against a real model** (see `docs/CUA-INTEGRATION.md`).
//! 4. **Resolve** — every non-integer argument in a parsed call (per T-055,
//!    the model names a visible *label*, e.g. `element_id='Submit'`, never
//!    the internal index) is routed through `element_resolution::resolve`
//!    against the AX tree the capture step returned, honoring the
//!    AMBIGUOUS contract: on a tie, this re-prompts the VLM once with the
//!    candidate list rather than guessing; a second ambiguous/not-found
//!    result becomes an `EngineError`, not a silent pick.
//!
//! **What this cannot verify** (see `docs/CUA-INTEGRATION.md` for the full
//! list): no real `cua-driver`/AX permission exists on this machine, so
//! every seam past `capture_screen_with_context()`'s fixture route is
//! wired against the documented contracts (`docs/VLM-SERVER.md`,
//! `docs/LFM-VLM-EVAL.md`, T-059's native capture JSON shape) rather than a
//! live round trip.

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

/// How many times a single `generate()` call will re-prompt the VLM after
/// an AMBIGUOUS resolution before giving up. T-063's brief: "on a tie,
/// re-prompt the model with the candidate list; never guess" — one retry,
/// not unlimited, so a model that keeps repeating the same ambiguous label
/// can't loop `generate()` forever.
const MAX_DISAMBIGUATION_RETRIES: u32 = 1;

pub struct LfmHttpEngine {
    vlm: Arc<HttpVlmClient>,
    step_counter: AtomicU32,
}

impl LfmHttpEngine {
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
        // `capture_screen_with_context` may do blocking file/FFI IO and
        // `describe_screen` uses `reqwest::blocking` internally (see
        // `vlm_client.rs`'s own `run_off_tokio`) — both must run off the
        // tokio reactor thread the same way `cua_driver.rs`'s spawn does.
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

/// One resolved parse attempt: the call(s) the response implies, plus the
/// bbox center point the fallback path (item 3b) validated the response
/// against — kept for now as parse-provenance/debugging context only; since
/// T-067 nothing downstream feeds it into `element_resolution` as a
/// disambiguator hint anymore (see module docs item 3b). `None` calls means
/// "no actionable call found this turn" (a plain-text response).
struct ParsedResponse {
    calls: Vec<ParsedToolCall>,
    #[allow(dead_code)]
    hint_point: Option<(f64, f64)>,
}

/// Implements module docs item 3: try the Pythonic tool-call wire format
/// first, fall back to the bbox+label shape `/describe` actually returns per
/// `docs/VLM-SERVER.md`, else `None` (plain prose).
fn extract_parsed_response(response: &DescribeResponse) -> Option<ParsedResponse> {
    if let Ok(calls) = tool_call_parser::parse_tool_calls(&response.raw) {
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

/// Builds a synthetic `click(element_id=<label>)` call from `/describe`'s
/// actual, ratified response shape: a `tool_call` bbox object carrying
/// `center_px`, plus a self-labeled entry in the model's raw text
/// (`"label": "Save"`, the shape `docs/VLM-SERVER.md`'s measured example
/// shows the model producing unprompted). Returns `None` if either half is
/// missing — a bbox with no recoverable label can't be resolved against the
/// AX tree by name, and per this crate's own rule (`policy.rs`), a raw pixel
/// point is never itself a valid click argument.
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

/// Hand-rolled `"label": "..."` scanner — deliberately not a `regex` crate
/// dependency (per `engine.rs`'s own doc comment, a new direct dependency
/// beyond what T-063's brief already vetted is exactly the risk to avoid).
/// Finds the first `"label"` key and reads the JSON string value that
/// follows its `:`, honoring `\"` escapes; returns `None` if the shape does
/// not match (missing colon, missing/unterminated string).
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
impl InferenceEngine for LfmHttpEngine {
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
                    // One re-prompt with the candidate list, per the
                    // AMBIGUOUS contract — never guess.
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

impl LfmHttpEngine {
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

/// Resolves one parsed call's arguments into a `ToolCallRequest`, routing
/// every non-integer (string) argument value through
/// `element_resolution::resolve` first (per T-055/`docs/PERCEPTION-DESIGN.md`
/// §3's amendment). Integer/float/bool arguments pass through unchanged.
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
            // `ResolutionQuery` no longer has a grounding hint-point field at
            // all (T-067 removed `element_resolution`'s grounding-based
            // disambiguator — see docs/ELEMENT-RESOLUTION.md — after T-064
            // measured it at 32% in-box / 0-of-14 on small targets). The bbox
            // center this module parses out of `/describe`'s response
            // (`ParsedResponse::hint_point`, below) is no longer threaded
            // into element resolution at all; it now only proves the
            // response was bbox-shaped en route to the synthesized `click`
            // call's label. See module docs item 3b.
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

/// Best-effort frontmost-window context, extracted from the native route's
/// free `shareable_content_json` (see `screen_capture.rs`). **Heuristic, not
/// verified against a live capture**: picks the first window with
/// `layer == 0` (normal, non-overlay windows) and `is_on_screen == true`,
/// assuming `SCShareableContent.windows` is already front-to-back ordered —
/// `native_screen_capture.swift` does not document or guarantee that
/// ordering explicitly. See `docs/CUA-INTEGRATION.md` for what a follow-up
/// task should confirm live.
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

    /// A stable string form for `ResolutionQuery`/`AXElement.window_id`
    /// (both `String`-typed, matching the Python reference's fixtures).
    /// Falls back to a fixed placeholder when no real window_id is known
    /// (e.g. no `shareable_content_json` at all — the fixture capture
    /// route) so every flattened element still gets a consistent id to
    /// disambiguate against.
    fn window_id_str(&self) -> String {
        match self.window_id {
            Some(id) => id.to_string(),
            None => "unknown-window".to_string(),
        }
    }
}

/// Builds the prompt sent to `/describe`. Deliberately simple — no agreed
/// prompt-engineering contract exists yet (`docs/LFM-VLM-EVAL.md` covers
/// only the raw tool-call wire format, not prompt construction), so this is
/// a plain, functional prompt: the running conversation plus the tool
/// names/descriptions the loop currently offers. **Not tuned or evaluated
/// against the real model** — a follow-up task should replace this once
/// prompt quality is measured rather than assumed.
fn build_prompt(messages: &[AgentMessage], tools: &[ToolSchema]) -> String {
    let mut out = String::new();
    out.push_str("You control this computer's screen through the following tools:\n");
    for tool in tools {
        out.push_str(&format!("- {}: {}\n", tool.name, tool.description));
    }
    out.push_str(
        "\nWhen you act, reply with exactly one tool call wrapped in \
         <|tool_call_start|>[...]<|tool_call_end|>, e.g. \
         <|tool_call_start|>[click(element_id='Submit')]<|tool_call_end|>. \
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

/// A response with no parseable tool call is treated as prose. **Crude
/// heuristic, not measured against a real model** (see module doc comment):
/// text ending in '?' is a clarifying question, anything else is a final
/// answer.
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

    #[test]
    fn frontmost_window_falls_back_to_a_placeholder_id_with_no_shareable_content() {
        let window = FrontmostWindow::from_shareable_content(None);
        assert_eq!(window.window_id_str(), "unknown-window");
        assert_eq!(window.pid, None);
    }

    #[test]
    fn extract_label_field_reads_the_first_labeled_grounding_entry() {
        // The exact shape `docs/VLM-SERVER.md` measured: a self-labeled bbox
        // list the model produced unprompted.
        let raw = r#"[{"image_id": 0, "bbox_2d": [55, 65, 227, 164], "label": "Save"}]"#;
        assert_eq!(extract_label_field(raw), Some("Save".to_string()));
    }

    #[test]
    fn extract_label_field_handles_an_escaped_quote_in_the_label() {
        let raw = r#"{"label": "Say \"hi\""}"#;
        assert_eq!(extract_label_field(raw), Some("Say \"hi\"".to_string()));
    }

    #[test]
    fn extract_label_field_returns_none_with_no_label_key() {
        assert_eq!(extract_label_field("just plain text, no bbox here"), None);
    }

    #[test]
    fn implicit_click_from_bbox_response_builds_a_click_call_with_a_hint_point() {
        let response = DescribeResponse {
            text: String::new(),
            tool_call: Some(serde_json::json!({
                "type": "bbox",
                "bbox_normalized_1000": [55.0, 65.0, 227.0, 164.0],
                "bbox_px": [44.0, 32.5, 181.6, 82.0],
                "center_px": [112.8, 57.25],
                "image_size_px": [800, 500],
                "note": "measured error bar",
            })),
            raw: r#"[{"bbox_2d": [55, 65, 227, 164], "label": "Save"}]"#.to_string(),
        };
        let (call, hint) =
            implicit_click_from_bbox_response(&response).expect("should synthesize a call");
        assert_eq!(call.name, "click");
        assert_eq!(
            call.arguments.get("element_id"),
            Some(&ParsedArgValue::Str("Save".to_string()))
        );
        assert_eq!(hint, (112.8, 57.25));
    }

    #[test]
    fn implicit_click_from_bbox_response_is_none_without_a_tool_call() {
        let response = DescribeResponse {
            text: "Sure, here's what's on screen.".to_string(),
            tool_call: None,
            raw: "Sure, here's what's on screen.".to_string(),
        };
        assert!(implicit_click_from_bbox_response(&response).is_none());
    }

    #[test]
    fn extract_parsed_response_prefers_the_pythonic_tool_call_syntax_when_present() {
        let response = DescribeResponse {
            text: String::new(),
            tool_call: Some(serde_json::json!({"center_px": [1.0, 2.0]})),
            raw: "<|tool_call_start|>[click(element_id='Submit')]<|tool_call_end|>".to_string(),
        };
        let parsed = extract_parsed_response(&response).expect("should parse");
        assert_eq!(parsed.calls.len(), 1);
        assert_eq!(parsed.calls[0].name, "click");
        // The Pythonic path never carries a hint point — only the bbox
        // fallback does.
        assert_eq!(parsed.hint_point, None);
    }

    #[test]
    fn extract_parsed_response_falls_back_to_the_bbox_shape() {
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
    fn resolve_call_leaves_integer_arguments_untouched() {
        let call = ParsedToolCall {
            name: "scroll".to_string(),
            arguments: [(
                "amount".to_string(),
                tool_call_parser::ParsedArgValue::Int(3),
            )]
            .into_iter()
            .collect(),
        };
        let window = FrontmostWindow {
            pid: None,
            window_id: None,
        };
        let request = resolve_call(&call, &[], &window, "0-0".to_string()).unwrap();
        assert_eq!(request.arguments["amount"], serde_json::json!(3));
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
        // Index 1, not 0 — `flatten_native_ax_tree` assigns index 0 to the
        // tree's root node (the window itself) and walks children from there.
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
}
