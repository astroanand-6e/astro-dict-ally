"""Token accounting — deliberately approximate, and documented as such.

None of the local adapters (`server/vlm/*_backend.py`) expose a cheap
standalone tokenizer call independent of a full `generate()` (and per T-071 /
the gemma backend drift note in this task's brief, even the real tokenizer
path is unreliable for the Gemma backend right now). Rather than depend on a
fragile per-backend tokenizer call, this module uses the standard
chars-per-token-~4 heuristic (`docs/CUA-BRAIN.md`'s own token estimate for the
Finder AX tree was arrived at the same way — grep the doc, it says
"tokens for the skill file" estimates, not an exact tokenizer count).

This is consistent within a single run (same estimator used for the budget
check and the compaction trigger), which is what the loop-engineering
essentials actually need: a monotonic proxy for "getting close to the
window", not a byte-exact count.
"""

from __future__ import annotations

CHARS_PER_TOKEN = 4

# Configured context windows, per backend. 16,384 is the same default
# `docs/CUA-BRAIN.md` §"real motivation" cites as the CUA brain's configured
# window (59,400 real tokens vs. a 16,384 budget) — reused here as the
# harness's default so a compaction test against the documented motivating
# number is meaningful. Per-backend overrides are guesses at the model's
# actual advertised window, not measured; the CLI's `--context-window` flag
# lets a caller override outright.
MODEL_CONTEXT_WINDOWS = {
    "lfm2.5-vl-3b": 32768,
    "gemma-4-12b-unified": 16384,
    "stub": 16384,
}

DEFAULT_CONTEXT_WINDOW = 16384


def context_window_for(model: str) -> int:
    return MODEL_CONTEXT_WINDOWS.get(model, DEFAULT_CONTEXT_WINDOW)


def count_tokens(text: str) -> int:
    """Approximate token count for `text`. Never zero for non-empty text, so
    an empty budget check never divides by/against zero."""
    if not text:
        return 0
    return max(1, len(text) // CHARS_PER_TOKEN)
