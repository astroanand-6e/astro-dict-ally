//! `src/managers/cua_agent/visual_protocol.rs` — Visual Guidance Protocol
//!
//! Reverse-engineered from Farza's Clicky (`clicky-farza` 10011b710 / 100a22bb0)
//! and OpenClicky via Ghidra MCP disassembly.
//!
//! Provides coordinate parsing, visual bounding boxes, and tag scrubbing
//! so that spoken TTS remains natural and unpolluted by coordinates.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

use super::tool_call_parser::{ParsedArgValue, ParsedToolCall};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum VisualTarget {
    Point {
        x: u32,
        y: u32,
        label: Option<String>,
        screen: Option<u32>,
    },
    Rect {
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        label: Option<String>,
    },
    Scribble {
        points: Vec<(u32, u32)>,
        label: Option<String>,
    },
    None,
}

static POINT_REGEX: OnceLock<Regex> = OnceLock::new();
static RECT_REGEX: OnceLock<Regex> = OnceLock::new();
static SCRIBBLE_REGEX: OnceLock<Regex> = OnceLock::new();
static THINK_REGEX: OnceLock<Regex> = OnceLock::new();
static TOOL_CALL_REGEX: OnceLock<Regex> = OnceLock::new();

fn point_re() -> &'static Regex {
    POINT_REGEX.get_or_init(|| {
        Regex::new(r"\[POINT:(?:none|(\d+)\s*,\s*(\d+)(?::([^\]:\s][^\]:]*?))?(?::screen(\d+))?)\]")
            .expect("valid POINT regex")
    })
}

fn rect_re() -> &'static Regex {
    RECT_REGEX.get_or_init(|| {
        Regex::new(r"\[RECT:(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)(?::([^\]:\s][^\]:]*?))?\]")
            .expect("valid RECT regex")
    })
}

fn scribble_re() -> &'static Regex {
    SCRIBBLE_REGEX.get_or_init(|| {
        Regex::new(r"\[SCRIBBLE:((?:\d+,\d+;?)+)(?::([^\]:\s][^\]:]*?))?\]")
            .expect("valid SCRIBBLE regex")
    })
}

fn think_re() -> &'static Regex {
    THINK_REGEX.get_or_init(|| Regex::new(r"(?s)<think>.*?</think>").expect("valid THINK regex"))
}

fn tool_call_re() -> &'static Regex {
    TOOL_CALL_REGEX.get_or_init(|| {
        Regex::new(r"(?s)<tool_call>.*?</tool_call>|<\|tool_call.*?<.*?\|>")
            .expect("valid TOOL_CALL regex")
    })
}

/// Parses any Clicky visual target tags from raw model output.
pub fn parse_visual_targets(text: &str) -> Vec<VisualTarget> {
    let mut targets = Vec::new();

    // Check [POINT:...]
    for caps in point_re().captures_iter(text) {
        if caps.get(0).map_or(false, |m| m.as_str().contains(":none]")) {
            targets.push(VisualTarget::None);
            continue;
        }
        if let (Some(x_m), Some(y_m)) = (caps.get(1), caps.get(2)) {
            if let (Ok(x), Ok(y)) = (x_m.as_str().parse::<u32>(), y_m.as_str().parse::<u32>()) {
                let label = caps.get(3).map(|m| m.as_str().trim().to_string());
                let screen = caps.get(4).and_then(|m| m.as_str().parse::<u32>().ok());
                targets.push(VisualTarget::Point {
                    x,
                    y,
                    label,
                    screen,
                });
            }
        }
    }

    // Check [RECT:...]
    for caps in rect_re().captures_iter(text) {
        if let (Some(x_m), Some(y_m), Some(w_m), Some(h_m)) =
            (caps.get(1), caps.get(2), caps.get(3), caps.get(4))
        {
            if let (Ok(x), Ok(y), Ok(w), Ok(h)) = (
                x_m.as_str().parse::<u32>(),
                y_m.as_str().parse::<u32>(),
                w_m.as_str().parse::<u32>(),
                h_m.as_str().parse::<u32>(),
            ) {
                let label = caps.get(5).map(|m| m.as_str().trim().to_string());
                targets.push(VisualTarget::Rect { x, y, w, h, label });
            }
        }
    }

    // Check [SCRIBBLE:...]
    for caps in scribble_re().captures_iter(text) {
        if let Some(pts_m) = caps.get(1) {
            let mut points = Vec::new();
            for pair in pts_m.as_str().split(';') {
                let mut parts = pair.split(',');
                if let (Some(xs), Some(ys)) = (parts.next(), parts.next()) {
                    if let (Ok(x), Ok(y)) = (xs.trim().parse::<u32>(), ys.trim().parse::<u32>()) {
                        points.push((x, y));
                    }
                }
            }
            if !points.is_empty() {
                let label = caps.get(2).map(|m| m.as_str().trim().to_string());
                targets.push(VisualTarget::Scribble { points, label });
            }
        }
    }

    targets
}

/// Converts a Hermes/Gemma ParsedToolCall into a VisualTarget if it represents visual guidance.
pub fn tool_call_to_visual_target(call: &ParsedToolCall) -> Option<VisualTarget> {
    match call.name.as_str() {
        "point_element" => {
            let label = call
                .arguments
                .get("label")
                .and_then(|v| v.as_str())
                .map(ToString::to_string);
            let screen = call.arguments.get("screen").and_then(|v| match v {
                ParsedArgValue::Int(i) => Some(*i as u32),
                _ => None,
            });
            if let (Some(ParsedArgValue::Int(x)), Some(ParsedArgValue::Int(y))) =
                (call.arguments.get("x"), call.arguments.get("y"))
            {
                return Some(VisualTarget::Point {
                    x: *x as u32,
                    y: *y as u32,
                    label,
                    screen,
                });
            }
            None
        }
        "highlight_region" => {
            let label = call
                .arguments
                .get("label")
                .and_then(|v| v.as_str())
                .map(ToString::to_string);
            if let (
                Some(ParsedArgValue::Int(x)),
                Some(ParsedArgValue::Int(y)),
                Some(ParsedArgValue::Int(w)),
                Some(ParsedArgValue::Int(h)),
            ) = (
                call.arguments.get("x"),
                call.arguments.get("y"),
                call.arguments.get("w"),
                call.arguments.get("h"),
            ) {
                return Some(VisualTarget::Rect {
                    x: *x as u32,
                    y: *y as u32,
                    w: *w as u32,
                    h: *h as u32,
                    label,
                });
            }
            None
        }
        _ => None,
    }
}

/// Strips all visual guidance tags, Hermes `<think>` blocks, and tool call envelopes,
/// leaving clean spoken sentences for TTS synthesis (Kokoro / Chatterbox).
pub fn strip_tags_for_speech(raw: &str) -> String {
    let without_think = think_re().replace_all(raw, "");
    let without_tool = tool_call_re().replace_all(&without_think, "");
    let without_points = point_re().replace_all(&without_tool, "");
    let without_rects = rect_re().replace_all(&without_points, "");
    let without_scribbles = scribble_re().replace_all(&without_rects, "");

    // Normalize multiple spaces / line breaks
    let mut cleaned = String::with_capacity(without_scribbles.len());
    let mut last_was_ws = false;
    for ch in without_scribbles.trim().chars() {
        if ch.is_whitespace() {
            if !last_was_ws {
                cleaned.push(' ');
                last_was_ws = true;
            }
        } else {
            cleaned.push(ch);
            last_was_ws = false;
        }
    }
    cleaned
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_exact_ghidra_clicky_point() {
        let input = "Click on the settings icon here [POINT:285,11:source control] to continue.";
        let targets = parse_visual_targets(input);
        assert_eq!(targets.len(), 1);
        assert_eq!(
            targets[0],
            VisualTarget::Point {
                x: 285,
                y: 11,
                label: Some("source control".to_string()),
                screen: None,
            }
        );
    }

    #[test]
    fn parses_rect_with_dimensions() {
        let input = "Check this box [RECT:100,200,300,400:search area]";
        let targets = parse_visual_targets(input);
        assert_eq!(targets.len(), 1);
        assert_eq!(
            targets[0],
            VisualTarget::Rect {
                x: 100,
                y: 200,
                w: 300,
                h: 400,
                label: Some("search area".to_string()),
            }
        );
    }

    #[test]
    fn parses_point_none() {
        let input = "I don't see that on screen [POINT:none]";
        let targets = parse_visual_targets(input);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0], VisualTarget::None);
    }

    #[test]
    fn strips_tags_and_thoughts_for_tts() {
        let input = "<think>The user wants to open Xcode</think>You can find it right here [POINT:285,11:xcode] in your dock.";
        let spoken = strip_tags_for_speech(input);
        assert_eq!(spoken, "You can find it right here in your dock.");
    }
}
