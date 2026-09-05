"""Text normalization for label matching.

Kept as a separate, tiny module because every tier above EXACT_RAW depends on
getting this right, and it's the part most likely to need per-locale tuning
later without touching the scoring algorithm.
"""

from __future__ import annotations

import re
import unicodedata

_ELLIPSIS_CHARS = "…"  # "…"
_MNEMONIC_MARKER_RE = re.compile(r"(?<![\w])[&_](?=[^\s&_])")
_TRAILING_PUNCT_RE = re.compile(r"[\s:.…]+$")
_WHITESPACE_RE = re.compile(r"\s+")


def normalize(text: str) -> str:
    """Case/whitespace/mnemonic-insensitive normalization.

    - NFKC-normalizes unicode (so visually-identical codepoints compare equal).
    - Strips a single leading '&' or '_' mnemonic accelerator marker
      (menu-style "&Submit" / "_Submit" -> "submit"). Deliberately narrow: it
      only strips a marker immediately before a letter, so it does not mangle
      labels that legitimately contain underscores or ampersands elsewhere
      ("Save & Close" keeps its "&").
    - Collapses internal whitespace, strips leading/trailing whitespace and
      trailing punctuation (colons, periods, ellipsis), lowercases.
    """
    text = unicodedata.normalize("NFKC", text)
    text = _MNEMONIC_MARKER_RE.sub("", text, count=1)
    text = _WHITESPACE_RE.sub(" ", text).strip()
    text = _TRAILING_PUNCT_RE.sub("", text)
    return text.casefold()


def strip_ellipsis(text: str) -> str:
    """Strip a trailing ellipsis (unicode "…" or ASCII "...") so a truncated
    label ("Save Doc…") can be compared as a prefix.
    """
    text = text.rstrip()
    if text.endswith(_ELLIPSIS_CHARS):
        return text[: -len(_ELLIPSIS_CHARS)].rstrip()
    if text.endswith("..."):
        return text[:-3].rstrip()
    return text
