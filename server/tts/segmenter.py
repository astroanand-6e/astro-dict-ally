"""The language-span segmenter — the load-bearing piece of T-085.

No open TTS engine does mid-utterance code-switching (`docs/TTS-HINGLISH.md`
§1: every engine, including Chatterbox, takes one `language_id` per call;
`resemble-ai/chatterbox` issue #346 is an open feature request for exactly
this). `ASTRO-VOICE-TRACKS.md`'s span-routing diagram makes the same call:
switching happens in *our* orchestration layer, not inside any engine. This
module is that layer's first stage: split reply text into maximal runs by
script/language, so each run can be routed to whichever engine actually
speaks that language.

Operates on WORDS, not raw characters, and reuses `char_script` from
`server/asr/script_normalizer.py` (same Devanagari/Gujarati/Latin Unicode
ranges already relied on for ASR-side script policy — one source of truth,
used in both directions of the pipeline). Word granularity matters:
`server/asr/script_normalizer.py`'s own benchmark case, `"Kम"` (a stray
Latin letter fused onto a Devanagari word by a transcription error), is a
single *word* whose script is mixed but whose language is not ambiguous
once you count characters — it's a Hindi word with a stray Latin letter,
not a one-letter English span. Per-character segmentation would hand that
lone "K" to an English engine, which is exactly the kind of speak-it-wrong
mistake this module exists to avoid. Ties (equal Indic/Latin character
counts within one word) resolve to the Indic script, mirroring
`_fix_mixed_word`'s own tie rule there.
"""

from __future__ import annotations

import re
import unicodedata
from dataclasses import dataclass

from server.asr.script_normalizer import char_script

# script bucket -> BCP-47-ish language code the router keys adapters on.
# "latn" is treated as English, per this task's scope: the segmenter's job is
# script-run detection, not language identification within a script (e.g.
# distinguishing French from English Latin text is out of scope here).
_LANGUAGE_FOR_SCRIPT = {"deva": "hi", "gujr": "gu", "latn": "en"}
_INDIC_SCRIPTS = ("deva", "gujr")

_TOKEN_RE = re.compile(r"\s+|\S+")


@dataclass
class LanguageSpan:
    text: str
    language: str  # "en" | "hi" | "gu" | "unknown"


def _word_language(word: str) -> str | None:
    """Dominant script of one whitespace-delimited word, by character count.
    None if the word has no script-bearing characters at all (pure digits,
    punctuation, emoji) — the caller decides how to attach those."""
    counts = {"deva": 0, "gujr": 0, "latn": 0}
    for ch in word:
        script = char_script(ch)
        if script in counts:
            counts[script] += 1
    if not any(counts.values()):
        return None
    # Tie-break toward Indic scripts, matching script_normalizer._fix_mixed_word's
    # n_indic >= n_latin rule: a mixed word is more often a code-switch error
    # fused onto an Indic base than the reverse in this product's data.
    for indic in _INDIC_SCRIPTS:
        if counts[indic] and counts[indic] >= counts["latn"] and counts[indic] >= counts.get(
            _other_indic(indic), 0
        ):
            return _LANGUAGE_FOR_SCRIPT[indic]
    return _LANGUAGE_FOR_SCRIPT["latn"]


def _other_indic(script: str) -> str:
    return "gujr" if script == "deva" else "deva"


def segment(text: str) -> list[LanguageSpan]:
    """Split `text` into maximal same-language runs of whole words.

    Whitespace joins the run it sits inside rather than starting a new one.
    A token with no script-bearing characters (digits, standalone
    punctuation) adopts its neighboring run's language, so it never forces a
    spurious split or an unroutable one-token span in the middle of a
    sentence; only text with *no* script content anywhere is reported as
    language "unknown".
    """
    if not text:
        return []

    runs: list[list] = []  # [language_or_None, text_so_far]
    for token in _TOKEN_RE.findall(text):
        is_whitespace = token.isspace()
        lang = None if is_whitespace else _word_language(token)

        if lang is None:
            if runs:
                runs[-1][1] += token
            else:
                runs.append([None, token])
            continue
        if runs and runs[-1][0] in (lang, None):
            runs[-1][0] = lang
            runs[-1][1] += token
        else:
            runs.append([lang, token])

    return [LanguageSpan(text=text, language=lang or "unknown") for lang, text in runs]


def normalize_for_log(text: str) -> str:
    """NFC-normalize for stable comparison in tests/logs — combining marks
    (Devanagari matras) can arrive pre- or post-composed depending on source."""
    return unicodedata.normalize("NFC", text)
