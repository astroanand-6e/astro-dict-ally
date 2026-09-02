"""Derive D11 language tags for the read-aloud set — from the manifest, never
guessed.

NORMALISATION.md D11 is explicit: tags are *data*, and `score.py --guess-tags`
exists for smoke tests only, refused by `--publish`. For the dictation set
(`eval/e1/`), "data" means a human typed a `TAGS:` line by hand, because the
words spoken were not known ahead of time.

The read-aloud set is different in exactly the way that makes automation
honest here: the human *author* of `elicitation-script.md` already recorded,
per word, which language it is — by choosing to write it in Devanagari,
Gujarati, or Latin script in the `native` column. `कल` is Hindi because the
author wrote Devanagari, not because a heuristic decided so; `delivery` is
English because the author wrote Latin inside a Devanagari sentence. That is
the same kind of ground truth a `TAGS:` line is, just already encoded in a
script choice instead of a second column. This module extracts it — it does
not infer anything a statistical tagger like `score.py:guess_tags` would have
to guess (that one only sees the ambiguous Roman side, where `to` is both an
English word and a Hindi particle; D11's whole complaint).

The one thing this module refuses to paper over: `native` and `roman` must
tokenize to the same word count so each Roman word can be matched to the
native-script word it transliterates. Every hi-en/gu-en/hi-gu-en/hi/gu row in
the current script satisfies this by construction (roman is a 1:1
transliteration). Where it doesn't, `derive_tags` returns None rather than
guessing, and the caller (`to_evalset.py`) refuses that row loudly instead of
publishing a silently-misaligned tag.
"""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from score import _INDIC_RANGES  # noqa: E402  (see assertion below)

# score.py's _INDIC_RANGES is (Devanagari, Gujarati), in that order, and is
# used there only to decide "is this Indic at all". We need the finer split
# (which Indic script) to tell hi from gu, so the ranges are re-declared here
# — but pinned to score.py's values by assertion, so a change there cannot
# silently desync the hi/gu split here from what score.py treats as Indic.
_DEVANAGARI = (0x0900, 0x097F)
_GUJARATI = (0x0A80, 0x0AFF)
assert _INDIC_RANGES == (_DEVANAGARI, _GUJARATI), (
    "score.py's _INDIC_RANGES changed shape; update the hi/gu split in "
    "eval/readaloud/tags.py to match"
)


def _script_tag(word: str) -> str:
    for ch in word:
        lo, hi = _DEVANAGARI
        if lo <= ord(ch) <= hi:
            return "hi"
        lo, hi = _GUJARATI
        if lo <= ord(ch) <= hi:
            return "gu"
    return "en"


def derive_tags(native: str | None, reference: str) -> list[str] | None:
    """One tag per whitespace token of `reference` (matches score.py's own
    tokenisation — see score.py:_split_fs). Returns None if native/reference
    don't align 1:1, so the caller can refuse rather than guess."""
    ref_tokens = reference.split()
    if native is None:
        return ["en"] * len(ref_tokens)  # the `en` lang_set: no native column

    native_tokens = native.split()
    if len(native_tokens) != len(ref_tokens):
        return None

    return [_script_tag(tok) for tok in native_tokens]
