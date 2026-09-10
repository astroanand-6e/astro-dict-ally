//! `src/managers/cua_agent/tool_call_parser.rs` — parses LFM2.5-VL's
//! tool-call wire format, per T-063 item 2.
//!
//! **MEASURED verbatim in T-055** (`docs/LFM-VLM-EVAL.md`):
//! `<|tool_call_start|>[click(element_id='Submit')]<|tool_call_end|>` —
//! Pythonic special-token syntax, not JSON. This is a hand-rolled parser, not
//! a Python grammar; it accepts exactly the subset LFM was observed to
//! produce (a bracketed, comma-separated list of `name(key=value, ...)`
//! calls with string/int/float/bool literal values) and is deliberately
//! **lenient** about the surrounding special tokens — a 3B model's raw
//! output is untrusted input, and per this task's brief ("do NOT assume
//! well-formed output from a 3B model"), a missing/malformed
//! `<|tool_call_start|>`/`<|tool_call_end|>` wrapper should not by itself
//! prevent parsing a call list that's otherwise intact.
//!
//! What this does NOT attempt: nested tool calls, list/dict-valued
//! arguments, or arbitrary Python expressions as argument values — none of
//! those were observed in T-055's measurements, and guessing a grammar for
//! them would be exactly the kind of unverified assumption this task's
//! brief warns against.
//!
//! ## Gemma 4 12B (unified) — T-070
//!
//! `parse_gemma_tool_calls` below is a second, independent parser for a
//! **completely different wire format**, added alongside the LFM parser
//! above (not replacing it — `gemma_engine.rs` and `lfm_engine.rs` must be
//! able to coexist so the app can fall back from one brain to the other).
//! Gemma 4 12B's own `chat_template.jinja` (grepped directly from the cached
//! snapshot, see `docs/GEMMA-VLM-EVAL.md` §3) emits
//! `<|tool_call>call:name{key:<|"|>val<|"|>}<tool_call|>` — this is
//! `mlx_vlm.tool_parsers.gemma4`'s format, not LFM's Pythonic
//! `<|tool_call_start|>[...]<|tool_call_end|>` list syntax:
//!
//! - Start marker: `<|tool_call>call:`, function name immediately after,
//!   then `{`.
//! - Arguments: `key:<|"|>string_value<|"|>` for strings — **no quotes
//!   around the key**, and string values are wrapped in the literal 5-char
//!   escape token `<|"|>...<|"|>`, not a bare `"`. Non-string values
//!   (numbers/bools) are bare JSON literals.
//! - End marker: `<tool_call|>` — an asymmetric pair with the start marker
//!   (`<|tool_call>` reversed is not `<tool_call|>`), unlike LFM's matched
//!   `<|tool_call_start|>`/`<|tool_call_end|>`.
//!
//! Per T-070's brief, this must **fail closed**: a call whose argument
//! block never closes (`{` with no matching `}`) is rejected outright
//! rather than guessed at, even though (mirroring LFM's own leniency) a
//! missing/truncated *end* marker alone is tolerated — the model's own
//! streaming output can be cut off before it emits `<tool_call|>`, and that
//! by itself is not evidence the call itself is malformed.

use std::collections::HashMap;

use serde_json::Value;

const START_TOKEN: &str = "<|tool_call_start|>";
const END_TOKEN: &str = "<|tool_call_end|>";

const GEMMA_START_TOKEN: &str = "<|tool_call>call:";
const GEMMA_END_TOKEN: &str = "<tool_call|>";
const GEMMA_STR_ESCAPE: &str = "<|\"|>";

#[derive(Debug, Clone, PartialEq)]
pub enum ParsedArgValue {
    Str(String),
    Int(i64),
    Float(f64),
    Bool(bool),
}

impl ParsedArgValue {
    pub fn to_json(&self) -> Value {
        match self {
            ParsedArgValue::Str(s) => Value::String(s.clone()),
            ParsedArgValue::Int(i) => serde_json::json!(i),
            ParsedArgValue::Float(f) => serde_json::json!(f),
            ParsedArgValue::Bool(b) => serde_json::json!(b),
        }
    }

    /// True for anything that is not already an integer — per
    /// `docs/PERCEPTION-DESIGN.md` §3's amendment, exactly the values that
    /// must route through `element_resolution::resolve` before reaching
    /// `cua-driver`.
    pub fn is_non_integer(&self) -> bool {
        !matches!(self, ParsedArgValue::Int(_))
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            ParsedArgValue::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedToolCall {
    pub name: String,
    pub arguments: HashMap<String, ParsedArgValue>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ParseError {
    /// The text between (or, lacking markers, the whole text) had nothing
    /// call-shaped in it at all.
    EmptyCallList,
    UnbalancedBrackets(String),
    Syntax(String),
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::EmptyCallList => write!(f, "no tool call found in model output"),
            ParseError::UnbalancedBrackets(detail) => write!(f, "unbalanced brackets: {detail}"),
            ParseError::Syntax(detail) => write!(f, "syntax error: {detail}"),
        }
    }
}

impl std::error::Error for ParseError {}

/// Parses LFM's raw wire-format text into structured calls. See module doc
/// comment for exactly what's accepted.
pub fn parse_tool_calls(raw: &str) -> Result<Vec<ParsedToolCall>, ParseError> {
    let inner = extract_call_list_text(raw)?;
    parse_call_list(inner)
}

fn extract_call_list_text(raw: &str) -> Result<&str, ParseError> {
    // Lenient on the wrapper tokens themselves (see module doc comment) —
    // only the call list inside has to be well-formed.
    let after_start = match raw.find(START_TOKEN) {
        Some(idx) => &raw[idx + START_TOKEN.len()..],
        None => raw,
    };
    let before_end = match after_start.find(END_TOKEN) {
        Some(idx) => &after_start[..idx],
        None => after_start,
    };
    let trimmed = before_end.trim();
    if trimmed.is_empty() {
        return Err(ParseError::EmptyCallList);
    }
    Ok(trimmed)
}

fn parse_call_list(s: &str) -> Result<Vec<ParsedToolCall>, ParseError> {
    let s = s.trim();
    let inner = if let Some(rest) = s.strip_prefix('[') {
        rest.strip_suffix(']')
            .ok_or_else(|| ParseError::UnbalancedBrackets("missing closing ']'".to_string()))?
    } else if s.contains(']') {
        // Has a stray ']' with no opening '[' — malformed, not lenient-safe.
        return Err(ParseError::UnbalancedBrackets(
            "found ']' with no matching '['".to_string(),
        ));
    } else {
        // Lenient: a single bare call with no surrounding brackets at all.
        s
    };

    let call_strs = split_top_level(inner, ',')?;
    let non_empty: Vec<&str> = call_strs
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if non_empty.is_empty() {
        return Err(ParseError::EmptyCallList);
    }
    non_empty.into_iter().map(parse_single_call).collect()
}

/// Splits `s` on top-level occurrences of `sep` — one not nested inside
/// `(...)` or a quoted string. Shared by both the call-list split (on `,`
/// between calls) and the argument-list split (on `,` between `key=value`
/// pairs).
fn split_top_level(s: &str, sep: char) -> Result<Vec<String>, ParseError> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut in_str: Option<char> = None;
    let mut cur = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(quote) = in_str {
            cur.push(c);
            if c == '\\' {
                if let Some(&next) = chars.peek() {
                    cur.push(next);
                    chars.next();
                }
            } else if c == quote {
                in_str = None;
            }
            continue;
        }
        match c {
            '\'' | '"' => {
                in_str = Some(c);
                cur.push(c);
            }
            '(' => {
                depth += 1;
                cur.push(c);
            }
            ')' => {
                depth -= 1;
                if depth < 0 {
                    return Err(ParseError::UnbalancedBrackets("unexpected ')'".to_string()));
                }
                cur.push(c);
            }
            c if c == sep && depth == 0 => {
                out.push(std::mem::take(&mut cur));
            }
            _ => cur.push(c),
        }
    }
    if depth != 0 {
        return Err(ParseError::UnbalancedBrackets("unclosed '('".to_string()));
    }
    if in_str.is_some() {
        return Err(ParseError::Syntax(
            "unterminated string literal".to_string(),
        ));
    }
    if !cur.trim().is_empty() || out.is_empty() {
        out.push(cur);
    }
    Ok(out)
}

fn parse_single_call(s: &str) -> Result<ParsedToolCall, ParseError> {
    let open = s
        .find('(')
        .ok_or_else(|| ParseError::Syntax(format!("no '(' found in call {s:?}")))?;
    if !s.ends_with(')') {
        return Err(ParseError::UnbalancedBrackets(format!(
            "call {s:?} missing closing ')'"
        )));
    }
    let name = s[..open].trim();
    let mut name_chars = name.chars();
    let valid_name = match name_chars.next() {
        Some(first) if first.is_alphabetic() || first == '_' => {
            name_chars.all(|c| c.is_alphanumeric() || c == '_')
        }
        _ => false,
    };
    if !valid_name {
        return Err(ParseError::Syntax(format!("invalid tool name in {s:?}")));
    }

    let args_str = &s[open + 1..s.len() - 1];
    let arg_pairs = split_top_level(args_str, ',')?;
    let mut arguments = HashMap::new();
    for pair in arg_pairs {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        let eq = pair
            .find('=')
            .ok_or_else(|| ParseError::Syntax(format!("argument {pair:?} is not key=value")))?;
        let key = pair[..eq].trim().to_string();
        if key.is_empty() {
            return Err(ParseError::Syntax(format!(
                "empty argument name in {pair:?}"
            )));
        }
        let value_str = pair[eq + 1..].trim();
        let value = parse_value(value_str)?;
        arguments.insert(key, value);
    }

    Ok(ParsedToolCall {
        name: name.to_string(),
        arguments,
    })
}

fn parse_value(v: &str) -> Result<ParsedArgValue, ParseError> {
    if v.len() >= 2 {
        let bytes = v.as_bytes();
        let quote = bytes[0];
        if (quote == b'\'' || quote == b'"') && bytes[v.len() - 1] == quote {
            let inner = &v[1..v.len() - 1];
            return Ok(ParsedArgValue::Str(unescape(inner)));
        }
    }
    if v == "True" {
        return Ok(ParsedArgValue::Bool(true));
    }
    if v == "False" {
        return Ok(ParsedArgValue::Bool(false));
    }
    if let Ok(i) = v.parse::<i64>() {
        return Ok(ParsedArgValue::Int(i));
    }
    if let Ok(f) = v.parse::<f64>() {
        return Ok(ParsedArgValue::Float(f));
    }
    Err(ParseError::Syntax(format!("could not parse value {v:?}")))
}

fn unescape(s: &str) -> String {
    s.replace("\\'", "'")
        .replace("\\\"", "\"")
        .replace("\\\\", "\\")
}

/// Parses Gemma 4 12B's `<|tool_call>call:name{...}<tool_call|>` wire
/// format. See module doc comment "Gemma 4 12B (unified) — T-070" for the
/// exact shape and the fail-closed rules this follows. Scans for every
/// occurrence of the start marker so a response with more than one call
/// concatenated back to back still parses (not observed in
/// `docs/GEMMA-VLM-EVAL.md`'s samples, all single-call, but nothing about
/// the format rules it out).
pub fn parse_gemma_tool_calls(raw: &str) -> Result<Vec<ParsedToolCall>, ParseError> {
    let mut calls = Vec::new();
    let mut rest = raw;
    while let Some(start_idx) = rest.find(GEMMA_START_TOKEN) {
        let after_start = &rest[start_idx + GEMMA_START_TOKEN.len()..];
        let (call_text, remainder) = match after_start.find(GEMMA_END_TOKEN) {
            Some(end_idx) => (
                &after_start[..end_idx],
                &after_start[end_idx + GEMMA_END_TOKEN.len()..],
            ),
            // Lenient on the *end* marker only — a streamed response can be
            // cut off before `<tool_call|>` renders; the argument block's
            // own closing `}` (checked below) is what actually proves the
            // call is intact, not this wrapper token.
            None => (after_start, ""),
        };
        calls.push(parse_single_gemma_call(call_text)?);
        if remainder.is_empty() {
            break;
        }
        rest = remainder;
    }
    if calls.is_empty() {
        return Err(ParseError::EmptyCallList);
    }
    Ok(calls)
}

fn parse_single_gemma_call(call_text: &str) -> Result<ParsedToolCall, ParseError> {
    let call_text = call_text.trim();
    let open = call_text
        .find('{')
        .ok_or_else(|| ParseError::Syntax(format!("no '{{' found in call {call_text:?}")))?;
    let name = call_text[..open].trim();
    let mut name_chars = name.chars();
    let valid_name = match name_chars.next() {
        Some(first) if first.is_alphabetic() || first == '_' => {
            name_chars.all(|c| c.is_alphanumeric() || c == '_')
        }
        _ => false,
    };
    if !valid_name {
        return Err(ParseError::Syntax(format!(
            "invalid tool name in {call_text:?}"
        )));
    }
    // The closing '}' is NOT optional/lenient — per module docs, this is
    // the actual evidence the argument block is intact, unlike the
    // trailing `<tool_call|>` wrapper.
    let rest = call_text[open + 1..].trim_end();
    let args_str = rest.strip_suffix('}').ok_or_else(|| {
        ParseError::UnbalancedBrackets(format!("call {call_text:?} missing closing '}}'"))
    })?;

    let mut arguments = HashMap::new();
    for pair in split_gemma_args(args_str) {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        let colon = pair
            .find(':')
            .ok_or_else(|| ParseError::Syntax(format!("argument {pair:?} is not key:value")))?;
        let key = pair[..colon].trim().to_string();
        if key.is_empty() {
            return Err(ParseError::Syntax(format!(
                "empty argument name in {pair:?}"
            )));
        }
        let value_str = pair[colon + 1..].trim();
        arguments.insert(key, parse_gemma_value(value_str)?);
    }

    Ok(ParsedToolCall {
        name: name.to_string(),
        arguments,
    })
}

/// Splits a Gemma argument block on top-level commas — one not inside a
/// `<|"|>...<|"|>`-wrapped string value. Matches on the whole 5-char escape
/// token (not a bare `"`), since the token itself contains a literal `"`
/// character that would otherwise confuse a naive quote-toggle scan.
fn split_gemma_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_str = false;
    let mut i = 0usize;
    while i < s.len() {
        if s[i..].starts_with(GEMMA_STR_ESCAPE) {
            in_str = !in_str;
            cur.push_str(GEMMA_STR_ESCAPE);
            i += GEMMA_STR_ESCAPE.len();
            continue;
        }
        let ch = s[i..].chars().next().expect("i < s.len()");
        if !in_str && ch == ',' {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
        i += ch.len_utf8();
    }
    if !cur.trim().is_empty() || out.is_empty() {
        out.push(cur);
    }
    out
}

/// Parses one Gemma argument value: either a `<|"|>...<|"|>`-wrapped string,
/// or a bare JSON literal (int/float/bool). Per module docs, the format also
/// allows a bare `null`, but `ParsedArgValue` has no variant for it — rather
/// than inventing one to fabricate a value this crate can't represent, an
/// unparseable/null value is rejected outright (fail closed).
fn parse_gemma_value(v: &str) -> Result<ParsedArgValue, ParseError> {
    if let Some(inner) = v
        .strip_prefix(GEMMA_STR_ESCAPE)
        .and_then(|rest| rest.strip_suffix(GEMMA_STR_ESCAPE))
    {
        return Ok(ParsedArgValue::Str(inner.to_string()));
    }
    if v.contains(GEMMA_STR_ESCAPE) {
        // Started or ended a string escape without a matching partner —
        // malformed, not a bare literal either.
        return Err(ParseError::Syntax(format!(
            "unterminated string value {v:?}"
        )));
    }
    if v == "true" {
        return Ok(ParsedArgValue::Bool(true));
    }
    if v == "false" {
        return Ok(ParsedArgValue::Bool(false));
    }
    if let Ok(i) = v.parse::<i64>() {
        return Ok(ParsedArgValue::Int(i));
    }
    if let Ok(f) = v.parse::<f64>() {
        return Ok(ParsedArgValue::Float(f));
    }
    Err(ParseError::Syntax(format!(
        "could not parse Gemma value {v:?}"
    )))
}

/// Extracts `<think>...</think>` scratchpad if present, returning (thought, text_without_thought).
pub fn extract_hermes_thought(raw: &str) -> (Option<String>, String) {
    if let Some(start_idx) = raw.find("<think>") {
        let after_start = &raw[start_idx + "<think>".len()..];
        if let Some(end_idx) = after_start.find("</think>") {
            let thought = after_start[..end_idx].trim().to_string();
            let remainder = format!(
                "{}{}",
                &raw[..start_idx],
                &after_start[end_idx + "</think>".len()..]
            );
            return (Some(thought), remainder.trim().to_string());
        } else {
            let thought = after_start.trim().to_string();
            return (Some(thought), raw[..start_idx].trim().to_string());
        }
    }
    (None, raw.to_string())
}

/// Parses Hermes XML tool calls: `<tool_call>{"name": "...", "arguments": {...}}</tool_call>`
pub fn parse_hermes_tool_calls(raw: &str) -> Result<Vec<ParsedToolCall>, ParseError> {
    let mut calls = Vec::new();
    let mut rest = raw;

    while let Some(start_idx) = rest.find("<tool_call>") {
        let after_start = &rest[start_idx + "<tool_call>".len()..];
        let (call_json_str, remainder) = match after_start.find("</tool_call>") {
            Some(end_idx) => (
                &after_start[..end_idx],
                &after_start[end_idx + "</tool_call>".len()..],
            ),
            None => (after_start, ""),
        };

        if let Ok(val) = serde_json::from_str::<Value>(call_json_str.trim()) {
            if let Some(obj) = val.as_object() {
                if let Some(name_val) = obj.get("name").and_then(|n| n.as_str()) {
                    let mut arguments = HashMap::new();
                    let args_obj = obj
                        .get("arguments")
                        .and_then(|a| a.as_object())
                        .unwrap_or(obj);
                    for (k, v) in args_obj {
                        if k == "name" {
                            continue;
                        }
                        let parsed_val = match v {
                            Value::String(s) => ParsedArgValue::Str(s.clone()),
                            Value::Number(n) => {
                                if let Some(i) = n.as_i64() {
                                    ParsedArgValue::Int(i)
                                } else if let Some(f) = n.as_f64() {
                                    ParsedArgValue::Float(f)
                                } else {
                                    continue;
                                }
                            }
                            Value::Bool(b) => ParsedArgValue::Bool(*b),
                            _ => continue,
                        };
                        arguments.insert(k.clone(), parsed_val);
                    }
                    calls.push(ParsedToolCall {
                        name: name_val.to_string(),
                        arguments,
                    });
                }
            }
        }

        if remainder.is_empty() {
            break;
        }
        rest = remainder;
    }

    if calls.is_empty() {
        return Err(ParseError::EmptyCallList);
    }
    Ok(calls)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call<'a>(calls: &'a [ParsedToolCall], name: &str) -> &'a ParsedToolCall {
        calls.iter().find(|c| c.name == name).unwrap()
    }

    #[test]
    fn the_exact_t055_measured_shape_parses() {
        let raw = "<|tool_call_start|>[click(element_id='Submit')]<|tool_call_end|>";
        let calls = parse_tool_calls(raw).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "click");
        assert_eq!(
            calls[0].arguments.get("element_id"),
            Some(&ParsedArgValue::Str("Submit".to_string()))
        );
    }

    #[test]
    fn multiple_calls_in_one_list_all_parse() {
        let raw =
            "<|tool_call_start|>[click(element_id='Submit'), type(text='hello')]<|tool_call_end|>";
        let calls = parse_tool_calls(raw).unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(
            call(&calls, "type").arguments.get("text").unwrap().as_str(),
            Some("hello")
        );
    }

    #[test]
    fn integer_float_and_bool_arguments_parse() {
        let raw = "<|tool_call_start|>[scroll(element_index=3, amount=1.5, smooth=True)]<|tool_call_end|>";
        let calls = parse_tool_calls(raw).unwrap();
        let args = &calls[0].arguments;
        assert_eq!(args.get("element_index"), Some(&ParsedArgValue::Int(3)));
        assert_eq!(args.get("amount"), Some(&ParsedArgValue::Float(1.5)));
        assert_eq!(args.get("smooth"), Some(&ParsedArgValue::Bool(true)));
    }

    #[test]
    fn negative_integers_parse() {
        let raw = "<|tool_call_start|>[scroll(delta=-3)]<|tool_call_end|>";
        let calls = parse_tool_calls(raw).unwrap();
        assert_eq!(
            calls[0].arguments.get("delta"),
            Some(&ParsedArgValue::Int(-3))
        );
    }

    #[test]
    fn a_call_with_no_arguments_parses() {
        let raw = "<|tool_call_start|>[list_windows()]<|tool_call_end|>";
        let calls = parse_tool_calls(raw).unwrap();
        assert_eq!(calls[0].name, "list_windows");
        assert!(calls[0].arguments.is_empty());
    }

    #[test]
    fn an_escaped_quote_inside_a_string_argument_is_preserved() {
        let raw = r#"<|tool_call_start|>[click(element_id='Say \'hi\'')]<|tool_call_end|>"#;
        let calls = parse_tool_calls(raw).unwrap();
        assert_eq!(
            calls[0].arguments.get("element_id").unwrap().as_str(),
            Some("Say 'hi'")
        );
    }

    #[test]
    fn a_comma_inside_a_quoted_string_does_not_split_the_argument_list() {
        let raw = "<|tool_call_start|>[type(text='hello, world')]<|tool_call_end|>";
        let calls = parse_tool_calls(raw).unwrap();
        assert_eq!(
            calls[0].arguments.get("text").unwrap().as_str(),
            Some("hello, world")
        );
    }

    #[test]
    fn missing_start_and_end_tokens_still_parses_leniently() {
        // Real-world resilience: a 3B model that forgets the special tokens
        // but still emits a well-formed call list should not be discarded.
        let raw = "[click(element_id='Submit')]";
        let calls = parse_tool_calls(raw).unwrap();
        assert_eq!(calls[0].name, "click");
    }

    #[test]
    fn a_single_bare_call_with_no_brackets_at_all_still_parses() {
        let raw = "<|tool_call_start|>click(element_id='Submit')<|tool_call_end|>";
        let calls = parse_tool_calls(raw).unwrap();
        assert_eq!(calls[0].name, "click");
    }

    #[test]
    fn empty_model_output_is_rejected() {
        assert_eq!(parse_tool_calls(""), Err(ParseError::EmptyCallList));
        assert_eq!(
            parse_tool_calls("<|tool_call_start|><|tool_call_end|>"),
            Err(ParseError::EmptyCallList)
        );
    }

    #[test]
    fn plain_prose_with_no_call_shape_is_a_syntax_error_not_a_panic() {
        let raw = "<|tool_call_start|>I don't see a submit button<|tool_call_end|>";
        assert!(matches!(parse_tool_calls(raw), Err(ParseError::Syntax(_))));
    }

    #[test]
    fn a_missing_closing_paren_is_rejected() {
        let raw = "<|tool_call_start|>[click(element_id='Submit']<|tool_call_end|>";
        assert!(matches!(
            parse_tool_calls(raw),
            Err(ParseError::UnbalancedBrackets(_)) | Err(ParseError::Syntax(_))
        ));
    }

    #[test]
    fn a_missing_closing_bracket_is_rejected() {
        let raw = "<|tool_call_start|>[click(element_id='Submit')<|tool_call_end|>";
        assert!(matches!(
            parse_tool_calls(raw),
            Err(ParseError::UnbalancedBrackets(_))
        ));
    }

    #[test]
    fn an_unterminated_string_literal_is_rejected() {
        let raw = "<|tool_call_start|>[click(element_id='Submit)]<|tool_call_end|>";
        assert!(matches!(
            parse_tool_calls(raw),
            Err(ParseError::Syntax(_)) | Err(ParseError::UnbalancedBrackets(_))
        ));
    }

    #[test]
    fn a_call_missing_key_equals_value_shape_is_rejected() {
        let raw = "<|tool_call_start|>[click('Submit')]<|tool_call_end|>";
        assert!(matches!(parse_tool_calls(raw), Err(ParseError::Syntax(_))));
    }

    #[test]
    fn an_invalid_tool_name_is_rejected() {
        let raw = "<|tool_call_start|>[3click(element_id='Submit')]<|tool_call_end|>";
        assert!(matches!(parse_tool_calls(raw), Err(ParseError::Syntax(_))));
    }

    #[test]
    fn a_trailing_comma_in_the_call_list_is_tolerated() {
        let raw = "<|tool_call_start|>[click(element_id='Submit'),]<|tool_call_end|>";
        let calls = parse_tool_calls(raw).unwrap();
        assert_eq!(calls.len(), 1);
    }

    #[test]
    fn whitespace_and_newlines_around_everything_are_tolerated() {
        let raw = "<|tool_call_start|>\n  [ click( element_id = 'Submit' ) ]  \n<|tool_call_end|>";
        let calls = parse_tool_calls(raw).unwrap();
        assert_eq!(calls[0].name, "click");
        assert_eq!(
            calls[0].arguments.get("element_id").unwrap().as_str(),
            Some("Submit")
        );
    }

    #[test]
    fn is_non_integer_distinguishes_string_labels_from_integer_indices() {
        assert!(ParsedArgValue::Str("Submit".to_string()).is_non_integer());
        assert!(ParsedArgValue::Float(1.5).is_non_integer());
        assert!(ParsedArgValue::Bool(true).is_non_integer());
        assert!(!ParsedArgValue::Int(7).is_non_integer());
    }

    // --- Gemma 4 12B (unified) — T-070 ---
    // The 3 fixtures below are verbatim from `docs/GEMMA-VLM-EVAL.md` §3
    // ("Raw tool-call output — verbatim, for the Rust follow-up"), captured
    // directly against the real model, not invented for this test.

    #[test]
    fn gemma_fixture_close_button() {
        let raw =
            "<|tool_call>call:click{element_id:<|\"|>close_button_top_left<|\"|>}<tool_call|>";
        let calls = parse_gemma_tool_calls(raw).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "click");
        assert_eq!(
            calls[0].arguments.get("element_id"),
            Some(&ParsedArgValue::Str("close_button_top_left".to_string()))
        );
    }

    #[test]
    fn gemma_fixture_checkbox() {
        let raw =
            "<|tool_call>call:click{element_id:<|\"|>checkbox_to_agree_to_terms<|\"|>}<tool_call|>";
        let calls = parse_gemma_tool_calls(raw).unwrap();
        assert_eq!(
            calls[0].arguments.get("element_id"),
            Some(&ParsedArgValue::Str(
                "checkbox_to_agree_to_terms".to_string()
            ))
        );
    }

    #[test]
    fn gemma_fixture_reload_icon() {
        let raw = "<|tool_call>call:click{element_id:<|\"|>reload_icon<|\"|>}<tool_call|>";
        let calls = parse_gemma_tool_calls(raw).unwrap();
        assert_eq!(calls[0].name, "click");
        assert_eq!(
            calls[0].arguments.get("element_id"),
            Some(&ParsedArgValue::Str("reload_icon".to_string()))
        );
    }

    #[test]
    fn gemma_tolerates_a_missing_end_marker() {
        // A streamed response cut off before `<tool_call|>` renders — the
        // closing '}' still proves the call itself is intact.
        let raw = "<|tool_call>call:click{element_id:<|\"|>reload_icon<|\"|>}";
        let calls = parse_gemma_tool_calls(raw).unwrap();
        assert_eq!(calls[0].name, "click");
    }

    #[test]
    fn gemma_rejects_a_missing_closing_brace() {
        // Truncated mid-call — no '}' at all. Must fail closed, not guess.
        let raw = "<|tool_call>call:click{element_id:<|\"|>reload_icon<|\"|>";
        assert!(matches!(
            parse_gemma_tool_calls(raw),
            Err(ParseError::UnbalancedBrackets(_))
        ));
    }

    #[test]
    fn gemma_rejects_an_unterminated_string_escape() {
        // Only one half of the `<|"|>...<|"|>` pair present.
        let raw = "<|tool_call>call:click{element_id:<|\"|>reload_icon}<tool_call|>";
        assert!(matches!(
            parse_gemma_tool_calls(raw),
            Err(ParseError::Syntax(_))
        ));
    }

    #[test]
    fn gemma_rejects_a_missing_open_brace() {
        let raw = "<|tool_call>call:click<tool_call|>";
        assert!(matches!(
            parse_gemma_tool_calls(raw),
            Err(ParseError::Syntax(_))
        ));
    }

    #[test]
    fn gemma_rejects_empty_model_output() {
        assert_eq!(parse_gemma_tool_calls(""), Err(ParseError::EmptyCallList));
        assert_eq!(
            parse_gemma_tool_calls("I don't see a submit button"),
            Err(ParseError::EmptyCallList)
        );
    }

    #[test]
    fn gemma_parses_int_bool_and_float_arguments() {
        let raw = "<|tool_call>call:scroll{amount:3,smooth:true,ratio:1.5}<tool_call|>";
        let calls = parse_gemma_tool_calls(raw).unwrap();
        let args = &calls[0].arguments;
        assert_eq!(args.get("amount"), Some(&ParsedArgValue::Int(3)));
        assert_eq!(args.get("smooth"), Some(&ParsedArgValue::Bool(true)));
        assert_eq!(args.get("ratio"), Some(&ParsedArgValue::Float(1.5)));
    }

    #[test]
    fn gemma_rejects_a_bare_null_value_rather_than_fabricating_one() {
        // The wire format allows `null` per docs/GEMMA-VLM-EVAL.md, but
        // `ParsedArgValue` has no variant for it — fail closed rather than
        // silently dropping or fabricating a value.
        let raw = "<|tool_call>call:click{element_id:null}<tool_call|>";
        assert!(matches!(
            parse_gemma_tool_calls(raw),
            Err(ParseError::Syntax(_))
        ));
    }

    #[test]
    fn gemma_a_comma_inside_a_string_value_does_not_split_the_argument_list() {
        let raw = "<|tool_call>call:type{text:<|\"|>hello, world<|\"|>}<tool_call|>";
        let calls = parse_gemma_tool_calls(raw).unwrap();
        assert_eq!(
            calls[0].arguments.get("text").unwrap().as_str(),
            Some("hello, world")
        );
    }

    #[test]
    fn gemma_multiple_calls_back_to_back_all_parse() {
        let raw = "<|tool_call>call:click{element_id:<|\"|>a<|\"|>}<tool_call|><|tool_call>call:click{element_id:<|\"|>b<|\"|>}<tool_call|>";
        let calls = parse_gemma_tool_calls(raw).unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(
            calls[1].arguments.get("element_id").unwrap().as_str(),
            Some("b")
        );
    }

    #[test]
    fn hermes_thought_extraction_isolates_scratchpad() {
        let raw = "<think>User wants to search for movies on Netflix</think>Sure, let me check Netflix for you.";
        let (thought, clean) = extract_hermes_thought(raw);
        assert_eq!(
            thought.as_deref(),
            Some("User wants to search for movies on Netflix")
        );
        assert_eq!(clean, "Sure, let me check Netflix for you.");
    }

    #[test]
    fn hermes_tool_calls_parse_structured_json() {
        let raw =
            r#"<tool_call>{"name": "launch_app", "arguments": {"app_name": "Safari"}}</tool_call>"#;
        let calls = parse_hermes_tool_calls(raw).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "launch_app");
        assert_eq!(
            calls[0].arguments.get("app_name"),
            Some(&ParsedArgValue::Str("Safari".to_string()))
        );
    }
}
