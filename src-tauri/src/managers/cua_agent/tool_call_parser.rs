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

use std::collections::HashMap;

use serde_json::Value;

const START_TOKEN: &str = "<|tool_call_start|>";
const END_TOKEN: &str = "<|tool_call_end|>";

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
}
