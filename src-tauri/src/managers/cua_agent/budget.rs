//! `src/managers/cua_agent/budget.rs` — T-088, ported from the Python
//! sibling harness's `server/harness/tokens.py` + the `TokenBudget`/
//! `maybe_compact` halves of `server/harness/policy.py`, which
//! `docs/HARNESS-ARCHITECTURE.md` (T-084) names as gaps (2) and (3): today
//! `turn_loop.rs`'s `Vec<AgentMessage>` grows without limit for the life of a
//! run, with no token accounting and no way to fold old turns before the
//! model's context window is blown.
//!
//! **Tokenizer:** same chars-per-token-~4 heuristic as `tokens.py` —
//! deliberately approximate (`tokens.py`'s own docstring: "a monotonic proxy
//! for 'getting close to the window', not a byte-exact count"), and only
//! needs to be consistent within a single run, which is what both the
//! budget check and the compaction trigger below actually need.
//!
//! **Context window, per engine — the live hazard this task flagged:** the
//! brain is selectable at runtime (`settings.rs`'s `cua_agent_brain`, T-070),
//! and each brain has its own real context window. Both numbers below (T-090)
//! are measured directly from each model's own cached HuggingFace
//! `config.json` — `text_config.max_position_embeddings` in both cases — not
//! from any doc or planning note:
//!
//! - `LiquidAI/LFM2.5-VL-3B-MLX-4bit` (local HF cache):
//!   `text_config.max_position_embeddings` = **128000**.
//! - `mlx-community/gemma-4-12B-it-4bit` (local HF cache):
//!   `text_config.max_position_embeddings` = **262144**.
//!
//! T-088 originally hardcoded LFM's window as 16,384 — that figure traces to
//! an external planning doc, not to this `config.json` field, and made
//! compaction fire ~8x too early for LFM runs (0.8 × 16,384 ≈ 13k tokens,
//! instead of 0.8 × 128,000 ≈ 102k). `tokens.py`'s own `MODEL_CONTEXT_WINDOWS`
//! documents its values as "guesses at the model's actual advertised window,
//! not measured" (32768 for LFM, 16384 for Gemma) — this module does not
//! port those either, for the same reason.
//!
//! **No per-engine context-window constant exists anywhere else in this
//! repo to import instead.** `docs/CUA-BRAIN.md` §6 (T-070 follow-up) already
//! ran `grep -rn "16384\|16_384\|context_window\|n_ctx\|context_length"`
//! across both `src-tauri/` and `server/` and found nothing but that doc's
//! own prose — a previous task already spent effort looking for a
//! context-window knob that turns out not to exist anywhere in the codebase.
//! Rather than invent one, [`context_window_for`] below is the same kind of
//! small hardcoded lookup `tokens.py` uses, just with values measured from
//! `config.json` and a comment trail back to where those values actually
//! come from.

use super::engine::{AgentMessage, ToolCallOutcome};

pub const CHARS_PER_TOKEN: usize = 4;

/// Same role as `tokens.py`'s `DEFAULT_CONTEXT_WINDOW`: what an unrecognized
/// `cua_agent_brain` value falls back to. Kept deliberately smaller than
/// either known brain's real window (T-090: both are now measured in the
/// hundreds of thousands, see below) so an unrecognized brain string fails
/// toward compacting too eagerly rather than too late.
pub const DEFAULT_CONTEXT_WINDOW: u64 = 16_384;

/// Per-engine configured/native context window, keyed by the exact
/// `cua_agent_brain` setting string (`settings.rs::default_cua_agent_brain`,
/// `manager.rs::start_run`) — see the module doc comment for where these two
/// numbers come from (each brain's own cached `config.json`,
/// `text_config.max_position_embeddings`) and why they deliberately differ
/// from `tokens.py`'s own guesses.
pub fn context_window_for(brain: &str) -> u64 {
    match brain {
        // LiquidAI/LFM2.5-VL-3B-MLX-4bit config.json, text_config.max_position_embeddings.
        "lfm2.5-vl-3b" => 128_000,
        // mlx-community/gemma-4-12B-it-4bit config.json, text_config.max_position_embeddings.
        "gemma-4-12b-unified" => 262_144,
        _ => DEFAULT_CONTEXT_WINDOW,
    }
}

/// Approximate token count for `text`. Never zero for non-empty text, so an
/// empty budget/compaction check never divides by/against zero — identical
/// contract to `tokens.py::count_tokens`.
pub fn count_tokens(text: &str) -> u64 {
    if text.is_empty() {
        return 0;
    }
    (text.chars().count() / CHARS_PER_TOKEN).max(1) as u64
}

/// Per-run token accounting. `budget` of `None` means unmetered — same
/// default `policy.py::TokenBudget` and `HarnessConfig.token_budget` use.
#[derive(Debug, Clone, Default)]
pub struct TokenBudget {
    budget: Option<u64>,
    tokens_in: u64,
    tokens_out: u64,
}

impl TokenBudget {
    pub fn new(budget: Option<u64>) -> Self {
        Self {
            budget,
            tokens_in: 0,
            tokens_out: 0,
        }
    }

    pub fn total(&self) -> u64 {
        self.tokens_in + self.tokens_out
    }

    pub fn add(&mut self, tokens_in: u64, tokens_out: u64) {
        self.tokens_in += tokens_in;
        self.tokens_out += tokens_out;
    }

    /// Strictly-greater, matching `policy.py::TokenBudget.exceeded` — a run
    /// that lands exactly on the budget is allowed to finish that step.
    pub fn exceeded(&self) -> bool {
        self.budget.is_some_and(|b| self.total() > b)
    }
}

/// Approximate flattened text for one `AgentMessage`, used both for token
/// counting and for folding into a compaction summary below. Deliberately
/// not the same string each engine's own prompt formatter builds
/// (`gemma_engine.rs`/`lfm_engine.rs` each have their own, wire-format-
/// specific rendering) — this is a monotonic proxy only, same bar
/// `tokens.py` sets for `count_tokens` itself.
pub fn message_text(message: &AgentMessage) -> String {
    match message {
        AgentMessage::System { text } => text.clone(),
        AgentMessage::User { text } => text.clone(),
        AgentMessage::Assistant { text, tool_calls } => {
            let mut out = text.clone().unwrap_or_default();
            for call in tool_calls {
                out.push_str(&format!(" {}({})", call.name, call.arguments));
            }
            out
        }
        AgentMessage::Tool { result, .. } => match result {
            ToolCallOutcome::Ok { summary } => summary.clone(),
            ToolCallOutcome::Err { detail } => detail.clone(),
            ToolCallOutcome::Rejected { reason } => reason.clone(),
        },
    }
}

/// Same cap `policy.py::maybe_compact` uses on the folded summary text.
const FOLDED_SUMMARY_CHAR_LIMIT: usize = 2000;

/// If the approximate total prompt-token count is at or above
/// `threshold_ratio * context_window`, compact in place: keep the first
/// message and the single most recent message verbatim, and fold everything
/// in between into one summary message. Returns whether it compacted, so
/// the caller (`turn_loop.rs`) knows whether to emit a `Compaction`
/// transcript event.
///
/// **Deviation from `policy.py::maybe_compact`, documented here because it's
/// load-bearing:** the Python harness always seeds `messages[0]` with a
/// literal system-role prompt (`loop.py::SYSTEM_PROMPT`), so "keep the
/// system prompt" and "keep `messages[0]`" are the same thing there. This
/// crate's `AgentMessage` has no separate system role — `turn_loop.rs` seeds
/// the run with `AgentMessage::User { text: goal }` as `messages[0]`, and
/// each engine's own prompt formatter (not a stored message) injects tool
/// instructions per call. So here "always keep the system prompt and the
/// most recent turn" is read as: **always keep `messages[0]` (whatever its
/// role — the user's original goal in every real run, but a literal
/// `System` message in the unit tests below that mirror `test_compaction.py`
/// directly) and the most recent message**, verbatim, no matter how many
/// times compaction fires. The synthesized summary message is folded in as
/// `AgentMessage::System` — a new, small, additive variant (`engine.rs`) —
/// since neither `User`/`Assistant`/`Tool` fits "a note the loop injected,
/// not something anyone actually said or called."
///
/// Repeatedly safe: if there's nothing left to fold (`messages.len() <= 2`
/// already, or an empty middle), returns `false` and leaves `messages`
/// untouched, so the loop never emits a spurious/empty compaction event —
/// same contract `policy.py::maybe_compact` documents.
pub fn maybe_compact(
    messages: &mut Vec<AgentMessage>,
    context_window: u64,
    threshold_ratio: f64,
) -> bool {
    let total: u64 = messages
        .iter()
        .map(|m| count_tokens(&message_text(m)))
        .sum();
    if (total as f64) < (context_window as f64) * threshold_ratio {
        return false;
    }
    if messages.len() <= 2 {
        // Nothing to fold — only the anchor (or nothing) plus the single
        // most recent turn already.
        return false;
    }

    let middle = &messages[1..messages.len() - 1];
    if middle.is_empty() {
        return false;
    }

    let folded_text = middle
        .iter()
        .map(message_text)
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" / ");
    let truncated: String = folded_text
        .chars()
        .take(FOLDED_SUMMARY_CHAR_LIMIT)
        .collect();
    let summary = AgentMessage::System {
        text: format!("[compacted {} earlier turn(s)]: {truncated}", middle.len()),
    };

    let anchor = messages[0].clone();
    let most_recent = messages[messages.len() - 1].clone();
    *messages = vec![anchor, summary, most_recent];
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_tokens_is_never_zero_for_nonempty_text() {
        assert_eq!(count_tokens(""), 0);
        assert_eq!(count_tokens("hi"), 1);
        assert_eq!(count_tokens(&"x".repeat(400)), 100);
    }

    /// T-090: each brain's window must match its own cached HuggingFace
    /// `config.json` (`text_config.max_position_embeddings`), not a guess
    /// or a figure copied from an external planning doc. Values here are
    /// transcribed directly from those two `config.json` files so a future
    /// edit to `context_window_for` can't silently drift from them again.
    #[test]
    fn context_window_for_matches_each_brains_config_json() {
        // LiquidAI/LFM2.5-VL-3B-MLX-4bit config.json: text_config.max_position_embeddings.
        assert_eq!(context_window_for("lfm2.5-vl-3b"), 128_000);
        // mlx-community/gemma-4-12B-it-4bit config.json: text_config.max_position_embeddings.
        assert_eq!(context_window_for("gemma-4-12b-unified"), 262_144);
    }

    #[test]
    fn an_unrecognized_brain_falls_back_to_the_default() {
        assert_eq!(
            context_window_for("some-future-brain"),
            DEFAULT_CONTEXT_WINDOW
        );
    }

    #[test]
    fn token_budget_is_unmetered_when_none() {
        let mut budget = TokenBudget::new(None);
        budget.add(1_000_000, 1_000_000);
        assert!(!budget.exceeded());
    }

    #[test]
    fn token_budget_trips_strictly_above_the_limit() {
        let mut budget = TokenBudget::new(Some(50));
        budget.add(20, 20);
        assert!(!budget.exceeded()); // exactly at 40, still under
        budget.add(0, 11);
        assert!(budget.exceeded()); // 51 > 50
    }

    fn big_text(n: usize) -> String {
        "x".repeat(n)
    }

    #[test]
    fn compaction_keeps_the_anchor_and_the_most_recent_turn() {
        // Mirrors `test_compaction.py::test_compaction_keeps_system_prompt_and_most_recent_turn`.
        let mut messages = vec![
            AgentMessage::System {
                text: "SYS".to_string(),
            },
            AgentMessage::User {
                text: big_text(200),
            },
            AgentMessage::Assistant {
                text: Some(big_text(200)),
                tool_calls: vec![],
            },
            AgentMessage::Tool {
                call_id: "c1".to_string(),
                result: ToolCallOutcome::Ok {
                    summary: big_text(200),
                },
            },
            AgentMessage::User {
                text: "MOST RECENT".to_string(),
            },
        ];
        let compacted = maybe_compact(&mut messages, 50, 0.5);
        assert!(compacted);
        assert!(matches!(&messages[0], AgentMessage::System { text } if text == "SYS"));
        assert!(matches!(&messages[2], AgentMessage::User { text } if text == "MOST RECENT"));
        assert!(messages.len() < 5);
    }

    #[test]
    fn compaction_preserves_the_original_goal_when_there_is_no_system_message() {
        // The shape `turn_loop.rs` actually starts every run with: no
        // `System` message, just the user's goal as `messages[0]`.
        let mut messages = vec![
            AgentMessage::User {
                text: "do the thing".to_string(),
            },
            AgentMessage::Assistant {
                text: Some(big_text(200)),
                tool_calls: vec![],
            },
            AgentMessage::Tool {
                call_id: "c1".to_string(),
                result: ToolCallOutcome::Ok {
                    summary: big_text(200),
                },
            },
            AgentMessage::User {
                text: "MOST RECENT".to_string(),
            },
        ];
        let compacted = maybe_compact(&mut messages, 50, 0.5);
        assert!(compacted);
        assert!(matches!(&messages[0], AgentMessage::User { text } if text == "do the thing"));
        assert!(matches!(&messages[2], AgentMessage::User { text } if text == "MOST RECENT"));
    }

    #[test]
    fn compaction_is_a_noop_when_well_under_the_window() {
        // Mirrors `test_compaction.py::test_compaction_is_a_noop_when_well_under_the_window`.
        let mut messages = vec![
            AgentMessage::System {
                text: "SYS".to_string(),
            },
            AgentMessage::User {
                text: "short".to_string(),
            },
        ];
        let before = messages.clone();
        let compacted = maybe_compact(&mut messages, 16_384, 0.8);
        assert!(!compacted);
        assert_eq!(messages, before);
    }

    #[test]
    fn compaction_is_a_noop_with_nothing_left_to_fold() {
        let mut messages = vec![
            AgentMessage::System {
                text: big_text(400),
            },
            AgentMessage::User {
                text: big_text(400),
            },
        ];
        let before = messages.clone();
        // Total is well over threshold, but only anchor + most-recent exist.
        let compacted = maybe_compact(&mut messages, 10, 0.1);
        assert!(!compacted);
        assert_eq!(messages, before);
    }
}
