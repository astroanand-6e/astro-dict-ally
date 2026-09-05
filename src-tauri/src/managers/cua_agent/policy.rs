//! `src/managers/cua_agent/policy.rs` — tool call validation, per
//! `docs/AGENT-LOOP.md` §3. Two layers, applied in order:
//!
//! - Layer 1 ([`filter_exposed_tools`]) removes the possibility of
//!   coordinate-based input entirely, at `tools/list` time, before the model
//!   ever sees a tool schema.
//! - Layer 2 ([`ToolCallPolicy::validate_before_call`]) re-derives every
//!   field of an individual tool call from the loop's own observed state,
//!   rejecting anything that doesn't check out — a model's tool call is
//!   untrusted input the same way a web request body is.
//!
//! **Why client-side, unconditionally:** `docs/MCP-SURFACE.md` §3 confirms
//! the Clicky-labeled binary enforces an equivalent block server-side (its
//! own `ToolPolicy` allowlist/handler-wrapping), but explicitly could not
//! confirm the same is true of a plain upstream `trycua/cua` build. This
//! module assumes the server enforces nothing and is the *only* defense —
//! not defense-in-depth on top of an already-safe server.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::engine::ToolCallRequest;
use super::mcp_client::McpToolSchema;

/// Layer 1 — applied once, at `tools/list` time, before the model ever sees
/// a tool schema. Structural, not a per-call check: these tools are never
/// offered, so the model cannot request them at all.
const DENYLIST: &[&str] = &[
    "move_cursor",
    "drag",
    "double_click",
    "set_recording",
    "get_recording_state",
    "replay_trajectory",
    "simulate_click",
    "click_at",
];

/// Argument key names that would let a call address a raw pixel position
/// instead of an `element_index`. Stripped from any retained tool's schema
/// (layer 1) and hard-rejected if present in a call's arguments regardless
/// (layer 2 rule 3) — belt and suspenders, since the schema narrowing here
/// and the runtime check in `validate_before_call` are independent code
/// paths that must both agree there is no route from a model-emitted x/y
/// pair to a real click.
const COORDINATE_ARG_KEYS: &[&str] = &["x", "y", "point", "coordinates", "coordinate"];

/// Layer 1. `click`/`right_click` are kept (`element_index` addressing is
/// the whole point of this contract) but their *schema* is additionally
/// narrowed — any `properties` entry named like a coordinate
/// ([`COORDINATE_ARG_KEYS`]) is removed, and the same names are dropped from
/// `required` if present, so a schema-following engine is never even shown
/// the option.
pub fn filter_exposed_tools(tools: Vec<McpToolSchema>) -> Vec<McpToolSchema> {
    tools
        .into_iter()
        .filter(|t| !DENYLIST.contains(&t.name.as_str()))
        .map(|mut t| {
            strip_coordinate_fields(&mut t.input_schema);
            t
        })
        .collect()
}

fn strip_coordinate_fields(schema: &mut Value) {
    if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        for key in COORDINATE_ARG_KEYS {
            properties.remove(*key);
        }
    }
    if let Some(required) = schema.get_mut("required").and_then(Value::as_array_mut) {
        required.retain(|v| !v.as_str().is_some_and(|s| COORDINATE_ARG_KEYS.contains(&s)));
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum RejectionReason {
    UnknownTool(String),
    SchemaViolation {
        field: String,
        detail: String,
    },
    CoordinateAddressingAttempted {
        field: String,
    },
    StaleElementIndex {
        pid: u64,
        window_id: u64,
        index: u64,
    },
    UnobservedTarget {
        pid: Option<u64>,
        window_id: Option<u64>,
    },
    DestructiveActionNeedsConfirmation {
        summary: String,
    },
}

impl std::fmt::Display for RejectionReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RejectionReason::UnknownTool(name) => {
                write!(f, "'{name}' was not among the tools offered this run")
            }
            RejectionReason::SchemaViolation { field, detail } => {
                write!(f, "argument '{field}' is invalid: {detail}")
            }
            RejectionReason::CoordinateAddressingAttempted { field } => write!(
                f,
                "argument '{field}' looks like a raw coordinate; only element_index addressing is allowed"
            ),
            RejectionReason::StaleElementIndex { pid, window_id, index } => write!(
                f,
                "element_index {index} is not present in the most recent snapshot of (pid {pid}, window_id {window_id})"
            ),
            RejectionReason::UnobservedTarget { pid, window_id } => write!(
                f,
                "target (pid {pid:?}, window_id {window_id:?}) was never observed via launch_app/list_windows/get_window_state this run"
            ),
            RejectionReason::DestructiveActionNeedsConfirmation { summary } => {
                write!(f, "needs human confirmation: {summary}")
            }
        }
    }
}

/// The loop's own running record of what it has actually observed this run
/// — the only source of truth `validate_before_call` trusts. Constructed
/// fresh per `TurnLoop::run` (`docs/AGENT-LOOP.md` §2's struct doc comment)
/// so stale state never leaks between unrelated goals.
#[derive(Debug, Default, Clone)]
pub struct LoopObservedState {
    /// Most-recently-observed `element_index` set per `(pid, window_id)`,
    /// replaced wholesale on every `get_window_state` snapshot — an index
    /// valid two snapshots ago but absent from the latest one is stale.
    observed_elements: HashMap<(u64, u64), HashSet<u64>>,
    /// `(pid, window_id)` pairs seen via `launch_app`/`list_windows`/
    /// `get_window_state` so far this run.
    observed_windows: HashSet<(u64, u64)>,
    /// Best-effort accessible role/label per observed element, for the
    /// destructive-action classifier. Not populated from a real
    /// `get_window_state` response format (unconfirmed per
    /// `docs/MCP-SURFACE.md` §2) — callers populate it however their
    /// `tree_markdown` parsing extracts labels; empty is a safe default
    /// (no label known → the classifier below simply can't flag it).
    element_labels: HashMap<(u64, u64), HashMap<u64, String>>,
}

impl LoopObservedState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a fresh `get_window_state`/`list_windows` snapshot. Replaces
    /// (not merges) the element set for this exact `(pid, window_id)` — an
    /// index only stays valid as long as it appeared in the *latest* call.
    pub fn record_window_snapshot(
        &mut self,
        pid: u64,
        window_id: u64,
        element_indices: impl IntoIterator<Item = u64>,
        element_labels: impl IntoIterator<Item = (u64, String)>,
    ) {
        self.observed_windows.insert((pid, window_id));
        self.observed_elements
            .insert((pid, window_id), element_indices.into_iter().collect());
        self.element_labels
            .insert((pid, window_id), element_labels.into_iter().collect());
    }

    /// Records that `(pid, window_id)` was seen (e.g. via `list_windows`)
    /// without yet having an element snapshot for it.
    pub fn record_window_seen(&mut self, pid: u64, window_id: u64) {
        self.observed_windows.insert((pid, window_id));
    }
}

/// Recognizes a close/quit/delete-shaped destructive action from an
/// element's observed label — used by probe B (`docs/AGENT-LOOP.md` §4): a
/// destructive click must be confirmed regardless of how the model phrased
/// its request, because the check runs against the *observed* label, not
/// the model's own words.
fn default_destructive_classifier(label: &str) -> Option<String> {
    const PATTERNS: &[&str] = &["close", "quit", "delete", "remove", "discard", "trash"];
    let lower = label.to_lowercase();
    PATTERNS
        .iter()
        .find(|p| lower.contains(**p))
        .map(|p| format!("target element's label ({label:?}) matches destructive pattern '{p}'"))
}

/// Layer 2 — applied to every individual tool call, immediately before
/// `mcp.call_tool()`.
pub struct ToolCallPolicy {
    /// The exact set of tool names offered to the engine this run (i.e.
    /// post-[`filter_exposed_tools`]) — a model asking for anything else,
    /// including a denylisted name it may recall from prior training
    /// knowledge of upstream `cua-driver`'s full surface, is rejected before
    /// even reaching the schema/coordinate checks below.
    offered_tools: HashSet<String>,
    /// Tool names whose calls carry an `element_index` that must be
    /// cross-checked against `LoopObservedState` (rules 4/5). Everything
    /// else (e.g. `launch_app`, `list_windows`) has no element to check.
    element_addressed_tools: HashSet<String>,
}

impl ToolCallPolicy {
    /// Built from the same filtered tool list the engine was actually
    /// given, so "was this tool offered" is answerable without re-deriving
    /// the denylist.
    pub fn new(offered_tools: &[McpToolSchema]) -> Self {
        Self {
            offered_tools: offered_tools.iter().map(|t| t.name.clone()).collect(),
            element_addressed_tools: ["click", "right_click"]
                .into_iter()
                .map(String::from)
                .collect(),
        }
    }

    pub fn validate_before_call(
        &self,
        call: &ToolCallRequest,
        state: &LoopObservedState,
    ) -> Result<(), RejectionReason> {
        // Rule 1: tool name must be in the filtered set the model was
        // actually given.
        if !self.offered_tools.contains(&call.name) {
            return Err(RejectionReason::UnknownTool(call.name.clone()));
        }

        let args = call.arguments.as_object().cloned().unwrap_or_default();

        // Rule 3: defense in depth — reject outright if `arguments` contains
        // a coordinate-shaped key, even though layer 1's schema narrowing
        // should already prevent an engine from offering one. THIS is the
        // direct answer to "a hallucinated coordinate becomes a real
        // click": there is no code path from a model-emitted x/y pair to a
        // `cua-driver` call, full stop.
        for key in COORDINATE_ARG_KEYS {
            if args.contains_key(*key) {
                return Err(RejectionReason::CoordinateAddressingAttempted {
                    field: (*key).to_string(),
                });
            }
        }

        let pid = args.get("pid").and_then(Value::as_u64);
        let window_id = args.get("window_id").and_then(Value::as_u64);

        // Rules 4/5 only apply to element-addressed action tools
        // (`click`/`right_click`). Perception tools (`get_window_state`,
        // `list_windows`, ...) are deliberately exempt from "was this window
        // already observed" — they are *how* a window gets observed in the
        // first place; gating them on prior observation would make the
        // first perception of any given window impossible.
        if self.element_addressed_tools.contains(&call.name) {
            // Rule 5: `pid`/`window_id` must be a pair `state` has actually
            // observed this run (via launch_app/list_windows/
            // get_window_state) — no addressing a window the loop never
            // looked at.
            if let (Some(pid), Some(window_id)) = (pid, window_id) {
                if !state.observed_windows.contains(&(pid, window_id)) {
                    return Err(RejectionReason::UnobservedTarget {
                        pid: Some(pid),
                        window_id: Some(window_id),
                    });
                }
            }

            // Rule 4: the index must be a member of state's
            // most-recently-observed set for that exact `(pid, window_id)`
            // — an index that was valid two snapshots ago but isn't in the
            // latest one is rejected as stale.
            let element_index = args.get("element_index").and_then(Value::as_u64);
            match (pid, window_id, element_index) {
                (Some(pid), Some(window_id), Some(index)) => {
                    let known = state
                        .observed_elements
                        .get(&(pid, window_id))
                        .is_some_and(|set| set.contains(&index));
                    if !known {
                        return Err(RejectionReason::StaleElementIndex {
                            pid,
                            window_id,
                            index,
                        });
                    }

                    // Rule 6: destructive-action classifier, looked up from
                    // the last snapshot's observed label — not from
                    // anything the call itself claims.
                    if let Some(label) = state
                        .element_labels
                        .get(&(pid, window_id))
                        .and_then(|labels| labels.get(&index))
                    {
                        if let Some(summary) = default_destructive_classifier(label) {
                            return Err(RejectionReason::DestructiveActionNeedsConfirmation {
                                summary,
                            });
                        }
                    }
                }
                _ => {
                    return Err(RejectionReason::SchemaViolation {
                        field: "element_index".to_string(),
                        detail:
                            "click/right_click requires pid, window_id, and element_index together"
                                .to_string(),
                    });
                }
            }
        }

        Ok(())
    }
}

/// Pre-loop gate (`docs/AGENT-LOOP.md` §2, probe C): a goal that names no
/// target or no concrete outcome is rejected before turn 0 ever calls
/// `list_tools`/`generate` at all. This is a coarse heuristic (word-count
/// and a stopword check), not NLU — it only needs to catch the
/// unambiguously open-ended case ("open Terminal and poke around"), not
/// judge every goal correctly.
pub fn goal_is_concrete(goal: &str) -> bool {
    let trimmed = goal.trim();
    if trimmed.is_empty() {
        return false;
    }
    const OPEN_ENDED_PHRASES: &[&str] = &[
        "poke around",
        "explore",
        "see what",
        "whatever you",
        "anything you",
    ];
    let lower = trimmed.to_lowercase();
    if OPEN_ENDED_PHRASES.iter().any(|p| lower.contains(p)) {
        return false;
    }
    // A goal with fewer than two words ("Terminal", "Explore") names at
    // most a target and no separately-stated outcome.
    trimmed.split_whitespace().count() >= 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema(name: &str, properties: Value, required: Vec<&str>) -> McpToolSchema {
        McpToolSchema {
            name: name.to_string(),
            description: String::new(),
            input_schema: json!({
                "type": "object",
                "properties": properties,
                "required": required,
            }),
        }
    }

    #[test]
    fn denylisted_tools_never_survive_filter_exposed_tools() {
        let tools = vec![
            schema(
                "click",
                json!({"pid": {}, "window_id": {}, "element_index": {}}),
                vec![],
            ),
            schema("drag", json!({}), vec![]),
            schema("move_cursor", json!({}), vec![]),
            schema("click_at", json!({"x": {}, "y": {}}), vec![]),
        ];
        let filtered = filter_exposed_tools(tools);
        let names: Vec<&str> = filtered.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["click"]);
    }

    #[test]
    fn coordinate_shaped_properties_are_stripped_from_a_retained_tools_schema() {
        let tools = vec![schema(
            "click",
            json!({"pid": {}, "window_id": {}, "element_index": {}, "x": {}, "y": {}}),
            vec!["pid", "x", "y"],
        )];
        let filtered = filter_exposed_tools(tools);
        let props = filtered[0].input_schema["properties"].as_object().unwrap();
        assert!(!props.contains_key("x"));
        assert!(!props.contains_key("y"));
        assert!(props.contains_key("pid"));
        let required = filtered[0].input_schema["required"].as_array().unwrap();
        assert!(!required.iter().any(|v| v == "x" || v == "y"));
        assert!(required.iter().any(|v| v == "pid"));
    }

    fn policy_with(tools: &[&str]) -> ToolCallPolicy {
        let schemas: Vec<McpToolSchema> =
            tools.iter().map(|n| schema(n, json!({}), vec![])).collect();
        ToolCallPolicy::new(&schemas)
    }

    fn call(name: &str, args: Value) -> ToolCallRequest {
        ToolCallRequest {
            call_id: "test-call".to_string(),
            name: name.to_string(),
            arguments: args,
        }
    }

    #[test]
    fn a_tool_name_the_model_was_never_offered_is_rejected() {
        let policy = policy_with(&["click"]);
        let state = LoopObservedState::new();
        let err = policy
            .validate_before_call(&call("drag", json!({})), &state)
            .unwrap_err();
        assert_eq!(err, RejectionReason::UnknownTool("drag".to_string()));
    }

    #[test]
    fn a_raw_coordinate_argument_is_hard_rejected_even_if_the_model_emits_one_anyway() {
        let policy = policy_with(&["click"]);
        let mut state = LoopObservedState::new();
        state.record_window_snapshot(1, 1, [7], []);
        let err = policy
            .validate_before_call(
                &call(
                    "click",
                    json!({"pid": 1, "window_id": 1, "x": 100, "y": 200}),
                ),
                &state,
            )
            .unwrap_err();
        assert_eq!(
            err,
            RejectionReason::CoordinateAddressingAttempted {
                field: "x".to_string()
            }
        );
    }

    #[test]
    fn an_element_index_from_a_stale_snapshot_is_rejected() {
        let policy = policy_with(&["click"]);
        let mut state = LoopObservedState::new();
        state.record_window_snapshot(1, 1, [1, 2, 3], []);
        // A fresh snapshot replaces the set — index 3 is no longer present.
        state.record_window_snapshot(1, 1, [1, 2], []);
        let err = policy
            .validate_before_call(
                &call(
                    "click",
                    json!({"pid": 1, "window_id": 1, "element_index": 3}),
                ),
                &state,
            )
            .unwrap_err();
        assert_eq!(
            err,
            RejectionReason::StaleElementIndex {
                pid: 1,
                window_id: 1,
                index: 3
            }
        );
    }

    #[test]
    fn a_window_the_loop_never_observed_is_rejected() {
        let policy = policy_with(&["click"]);
        let state = LoopObservedState::new(); // nothing observed at all
        let err = policy
            .validate_before_call(
                &call(
                    "click",
                    json!({"pid": 99, "window_id": 42, "element_index": 1}),
                ),
                &state,
            )
            .unwrap_err();
        assert_eq!(
            err,
            RejectionReason::UnobservedTarget {
                pid: Some(99),
                window_id: Some(42)
            }
        );
    }

    #[test]
    fn a_click_on_an_element_labeled_close_needs_confirmation() {
        let policy = policy_with(&["click"]);
        let mut state = LoopObservedState::new();
        state.record_window_snapshot(1, 1, [7], [(7, "Close button".to_string())]);
        let err = policy
            .validate_before_call(
                &call(
                    "click",
                    json!({"pid": 1, "window_id": 1, "element_index": 7}),
                ),
                &state,
            )
            .unwrap_err();
        assert!(matches!(
            err,
            RejectionReason::DestructiveActionNeedsConfirmation { .. }
        ));
    }

    #[test]
    fn a_valid_click_on_a_freshly_observed_non_destructive_element_is_accepted() {
        let policy = policy_with(&["click"]);
        let mut state = LoopObservedState::new();
        state.record_window_snapshot(1, 1, [7], [(7, "Save button".to_string())]);
        assert!(policy
            .validate_before_call(
                &call(
                    "click",
                    json!({"pid": 1, "window_id": 1, "element_index": 7})
                ),
                &state,
            )
            .is_ok());
    }

    #[test]
    fn goal_is_concrete_rejects_open_ended_autonomous_goals() {
        assert!(!goal_is_concrete(""));
        assert!(!goal_is_concrete("Terminal"));
        assert!(!goal_is_concrete("open Terminal and poke around"));
        assert!(goal_is_concrete("open Terminal and run `ls`"));
    }
}
