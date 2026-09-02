#!/usr/bin/env python3
"""Code-switch-aware WER/CER scorer for the Hinglish dictation eval set.

Every number this project publishes comes out of here, under the policy fixed
in NORMALISATION.md. Read that file first — the decisions it records are what
make a WER number comparable, and they are implemented (not merely described)
below. `NORMALISATION_POLICY_VERSION` is hashed into every result file, so a
number produced under a different policy cannot be quietly compared with one
produced under this one.

Why not just call jiwer: the interesting question here is not "what is the
WER", it is "does it break *at the switch*, or generally?" — and answering that
needs the alignment, per-token language tags, and the switch-point rule
together. jiwer would give us one third of that and a dependency. The
Levenshtein below is ~40 lines and the harness stays stdlib-only, which matters
because a stranger reproducing a published number should need nothing but
python3.

Deliberately offline: this scores transcripts. It never loads a model.

Usage:
    python3 eval/score.py --eval-set SET.jsonl --hyp HYP.jsonl \\
        --model-id qwen3-asr-1.7b-base --results results/
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import sys
import unicodedata
from dataclasses import dataclass, field
from datetime import datetime, timezone

# Bumping this invalidates every previously published number, which is the
# point: it is folded into the eval-set content hash, so old and new results
# land in different directories and cannot be averaged together by accident.
NORMALISATION_POLICY_VERSION = "1"

LANGUAGE_TAGS = ("en", "hi", "gu", "neutral")

# --- D6. Filled pauses -------------------------------------------------------
# `haan` and `arre` are deliberately absent: each is a hesitation in some
# utterances and a real word ("yes", "hey") in others, and no text-only rule
# separates them. Over-counting a few hesitations as words beats silently
# deleting a real answer.
FILLERS = frozenset(
    {"um", "umm", "ummm", "uh", "uhh", "uhm", "hmm", "hmmm", "mm", "mmm",
     "er", "err", "ah", "ahh", "eh"}
)

# --- D9. Spelling variants ---------------------------------------------------
# Romanised Hindi has no standard orthography. Which member of each class is
# canonical is a coin flip; that the classes exist is not. Growing this table
# changes published numbers — hence the policy version above.
VARIANTS = {
    "nahin": "nahi", "nahim": "nahi", "nhi": "nahi",
    "he": "hai", "hei": "hai", "hay": "hai",
    "hein": "hain", "hai n": "hain",
    "me": "mein", "mai": "mein", "mein": "mein", "men": "mein",
    "kyaa": "kya", "kia": "kya",
    "kaisaa": "kaisa", "kesa": "kaisa",
    "aaj": "aaj", "aj": "aaj",
    "abhi": "abhi", "abi": "abhi",
    "dhang": "dhang", "dung": "dhang", "dhung": "dhang",
    "karo": "karo", "kro": "karo",
    "raha": "raha", "rha": "raha",
    "hoon": "hun", "hu": "hun", "hoo": "hun", "hun": "hun",
    "acha": "accha", "achha": "accha", "achcha": "accha",
    "thik": "theek", "theek": "theek", "thik hai": "theek",
    "bhut": "bahut", "bohot": "bahut", "bahot": "bahut",
}

# --- D5. Numerals ------------------------------------------------------------
# Folded to digits, not to words: a bilingual speaker's "3" is faithfully
# written `teen` OR `three`, and scoring against either penalises a correct
# recognition for picking the other language. Multi-word numbers are NOT
# composed (`twenty three` -> `20 3`); fixed rather than clever.
#
# Romanised numerals that are homographs of common non-numeral words are
# DELIBERATELY ABSENT -- `do` (give), `char`, `chah` (want), `saath` (with).
# Same call as `haan` in FILLERS: mis-folding a real word is worse than
# under-folding a numeral.
NUMBER_WORDS = {
    "zero": "0", "shunya": "0", "one": "1", "ek": "1", "two": "2",
    "three": "3", "teen": "3", "four": "4", "chaar": "4",
    "five": "5", "paanch": "5", "panch": "5", "six": "6", "chhah": "6",
    "seven": "7", "saat": "7", "eight": "8", "aath": "8", "nine": "9", "nau": "9",
    "ten": "10", "das": "10", "dus": "10", "eleven": "11", "gyarah": "11",
    "twelve": "12", "barah": "12", "thirteen": "13", "terah": "13",
    "fourteen": "14", "chaudah": "14", "fifteen": "15", "pandrah": "15",
    "sixteen": "16", "solah": "16", "seventeen": "17", "satrah": "17",
    "eighteen": "18", "atharah": "18", "nineteen": "19", "unnis": "19",
    "twenty": "20", "bees": "20", "bis": "20", "thirty": "30", "tees": "30",
    "forty": "40", "chalis": "40", "fifty": "50", "pachas": "50",
    "sixty": "60", "seventy": "70", "sattar": "70",
    "eighty": "80", "assi": "80", "ninety": "90", "nabbe": "90",
    "hundred": "100", "sau": "100", "thousand": "1000", "hazaar": "1000",
    "hajar": "1000", "lakh": "100000", "crore": "10000000",
}

# Devanagari digits ०-९ and Gujarati digits ૦-૯ fold to ASCII along with the
# words. `str.isdigit()` is true for both, but they are not `==` to "3".
_INDIC_DIGITS = {
    **{chr(0x0966 + i): str(i) for i in range(10)},
    **{chr(0x0AE6 + i): str(i) for i in range(10)},
}

# D4. Danda maps to '.' before punctuation stripping, matching `_PUNCT_MAP` in
# server/asr/script_normalizer.py.
_DANDA = {"।": ".", "॥": ".", "|": "."}

_ZERO_WIDTH = {"​", "‌", "‍", "﻿"}

# D1/D2. Indic script ranges — same definition the shipped normaliser uses.
_INDIC_RANGES = ((0x0900, 0x097F), (0x0A80, 0x0AFF))

_FS_OPEN, _FS_CLOSE = "<fs>", "</fs>"


def has_indic(text: str) -> bool:
    return any(lo <= ord(c) <= hi for c in text for lo, hi in _INDIC_RANGES)


# ---------------------------------------------------------------------------
# D2. Indic -> Roman folding, via the SHIPPED normaliser.
#
# Imported lazily and optionally so the harness core stays stdlib-only. If a
# hypothesis actually contains Indic text and the module is unavailable we
# raise: scoring unfolded Devanagari against a Roman reference reports ~100%
# WER, which looks like a model failure rather than a missing dependency.
# ---------------------------------------------------------------------------

_NORMALISER = None
_NORMALISER_ERROR: str | None = None


def _romanise(text: str) -> str:
    global _NORMALISER, _NORMALISER_ERROR
    if _NORMALISER is None and _NORMALISER_ERROR is None:
        repo_root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
        if repo_root not in sys.path:
            sys.path.insert(0, repo_root)
        try:
            from server.asr.script_normalizer import ScriptNormalizer

            _NORMALISER = ScriptNormalizer(mode="roman")
        except Exception as exc:  # ImportError, or a missing transitive dep
            _NORMALISER_ERROR = str(exc)
    if _NORMALISER is None:
        raise RuntimeError(
            "hypothesis contains Indic script and must be folded to Roman "
            "(NORMALISATION.md D1/D2), but server.asr.script_normalizer is "
            f"unavailable: {_NORMALISER_ERROR}. "
            "Install it with: pip install -r eval/requirements.txt"
        )
    return _NORMALISER.normalize(text, mode="roman").text


# ---------------------------------------------------------------------------
# Normalisation
# ---------------------------------------------------------------------------


@dataclass
class Token:
    """One scoring token, plus the signal D3/D4 fold away.

    `text` is what WER compares. `cased` and `punct` retain the case and
    punctuation that `text` discarded, so `case_error_rate` and
    `punct_error_rate` can be reported instead of lost.
    """

    text: str
    cased: str
    punct: str
    tag: str = "neutral"
    was_indic: bool = False
    is_filler: bool = False
    is_false_start: bool = False


@dataclass
class NormResult:
    tokens: list[Token] = field(default_factory=list)
    # Tokens before filler/false-start removal — needed to tell "the model
    # deleted the filler" from "the model never heard it" (D6).
    all_tokens: list[Token] = field(default_factory=list)
    indic_source_tokens: int = 0
    raw_token_count: int = 0


def _split_fs(text: str) -> list[tuple[str, bool]]:
    """Split on whitespace, carrying the `<fs>…</fs>` false-start flag (D7)."""
    out: list[tuple[str, bool]] = []
    inside = False
    for raw in text.split():
        chunk = raw
        opened = False
        while _FS_OPEN in chunk:
            chunk = chunk.replace(_FS_OPEN, "", 1)
            opened = True
        closes = chunk.count(_FS_CLOSE)
        chunk = chunk.replace(_FS_CLOSE, "")
        flagged = inside or opened
        if opened:
            inside = True
        if closes:
            inside = False
        if chunk:
            out.append((chunk, flagged))
    return out


def _strip_punct(token: str) -> tuple[str, str]:
    """Return (core, punctuation-removed). Word-internal apostrophes survive
    (D4): `don't` is one word, so it stays one token."""
    core_chars: list[str] = []
    punct_chars: list[str] = []
    for i, ch in enumerate(token):
        if ch == "'" and 0 < i < len(token) - 1:
            core_chars.append(ch)
            continue
        if unicodedata.category(ch)[0] in "PS":
            punct_chars.append(ch)
        else:
            core_chars.append(ch)
    return "".join(core_chars), "".join(punct_chars)


def normalise(
    text: str,
    tags: list[str] | None = None,
    *,
    keep_fillers: bool = False,
    drop_false_starts: bool = False,
    is_reference: bool = False,
) -> NormResult:
    """Apply the NORMALISATION.md policy, carrying per-token language tags.

    Tags are supplied per *whitespace token of the raw text* (with `<fs>`
    markers removed); a raw token that expands into several scoring tokens —
    hyphen splitting, D4 — propagates its tag to each. Tags are data, never
    inferred (D11).
    """
    text = unicodedata.normalize("NFC", text)
    text = "".join(c for c in text if c not in _ZERO_WIDTH)

    if is_reference and has_indic(text):
        raise ValueError(
            "reference contains Indic script; references are romanised "
            f"(NORMALISATION.md D1): {text!r}"
        )

    raw_tokens = _split_fs(text)
    if tags is not None and len(tags) != len(raw_tokens):
        raise ValueError(
            f"tag count {len(tags)} != token count {len(raw_tokens)} for {text!r}"
        )

    res = NormResult(raw_token_count=len(raw_tokens))

    for idx, (raw, is_fs) in enumerate(raw_tokens):
        tag = tags[idx] if tags is not None else "neutral"
        if tag not in LANGUAGE_TAGS:
            raise ValueError(f"unknown language tag {tag!r}; expected {LANGUAGE_TAGS}")

        was_indic = has_indic(raw)
        if was_indic:
            res.indic_source_tokens += 1
            raw = _romanise(raw)

        for src, dst in _DANDA.items():
            raw = raw.replace(src, dst)
        # D4: hyphens split. Never merges two words the speaker said apart.
        for piece in raw.replace("-", " ").replace("–", " ").split():
            cased, punct = _strip_punct(piece)
            if not cased:
                continue
            core = cased.lower()
            core = "".join(_INDIC_DIGITS.get(c, c) for c in core)
            core = VARIANTS.get(core, core)
            core = NUMBER_WORDS.get(core, core)
            if not core:
                continue
            tok = Token(
                text=core,
                cased=cased,
                punct=punct,
                tag=tag,
                was_indic=was_indic,
                is_filler=core in FILLERS,
                is_false_start=is_fs,
            )
            res.all_tokens.append(tok)
            if tok.is_filler and not keep_fillers:
                continue
            if tok.is_false_start and drop_false_starts:
                continue
            res.tokens.append(tok)

    return res


# ---------------------------------------------------------------------------
# Alignment
# ---------------------------------------------------------------------------

Op = tuple[str, int | None, int | None]  # (equal|sub|del|ins, ref_i, hyp_j)


def align(ref: list[str], hyp: list[str]) -> list[Op]:
    """Levenshtein alignment with backtrace.

    Tie-break order in the backtrace is fixed (substitution/equal, then
    deletion, then insertion) so that the op sequence — and therefore every
    per-language and switch-point number derived from it — is deterministic.
    Two harnesses that disagree on tie-breaks disagree on published numbers.
    """
    n, m = len(ref), len(hyp)
    d = [[0] * (m + 1) for _ in range(n + 1)]
    for i in range(1, n + 1):
        d[i][0] = i
    for j in range(1, m + 1):
        d[0][j] = j
    for i in range(1, n + 1):
        for j in range(1, m + 1):
            cost = 0 if ref[i - 1] == hyp[j - 1] else 1
            d[i][j] = min(d[i - 1][j - 1] + cost, d[i - 1][j] + 1, d[i][j - 1] + 1)

    ops: list[Op] = []
    i, j = n, m
    while i > 0 or j > 0:
        if i > 0 and j > 0:
            cost = 0 if ref[i - 1] == hyp[j - 1] else 1
            if d[i][j] == d[i - 1][j - 1] + cost:
                ops.append(("equal" if cost == 0 else "sub", i - 1, j - 1))
                i, j = i - 1, j - 1
                continue
        if i > 0 and d[i][j] == d[i - 1][j] + 1:
            ops.append(("del", i - 1, None))
            i -= 1
            continue
        ops.append(("ins", None, j - 1))
        j -= 1
    ops.reverse()
    return ops


def edit_distance(a: str, b: str) -> int:
    prev = list(range(len(b) + 1))
    for i, ca in enumerate(a, 1):
        cur = [i]
        for j, cb in enumerate(b, 1):
            cur.append(min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (ca != cb)))
        prev = cur
    return prev[-1]


# ---------------------------------------------------------------------------
# Metrics
# ---------------------------------------------------------------------------


def _rate(errors: int, total: int) -> float | None:
    return None if total == 0 else round(errors / total, 6)


def _switch_points(tokens: list[Token]) -> list[int]:
    """Boundaries between two adjacent non-`neutral` reference tokens with
    different language tags. `neutral` (digits, proper nouns) is skipped so a
    name between two Hindi words is not counted as two switches."""
    idx = [i for i, t in enumerate(tokens) if t.tag != "neutral"]
    return [
        idx[k]
        for k in range(len(idx) - 1)
        if tokens[idx[k]].tag != tokens[idx[k + 1]].tag
    ]


def score_utterance(
    ref: NormResult, hyp: NormResult
) -> dict:
    r = [t.text for t in ref.tokens]
    h = [t.text for t in hyp.tokens]
    ops = align(r, h)

    subs = sum(1 for o in ops if o[0] == "sub")
    dels = sum(1 for o in ops if o[0] == "del")
    ins = sum(1 for o in ops if o[0] == "ins")

    # Per-language attribution. Insertions go to the nearest preceding
    # non-neutral reference token (utterance-initial ones to the first);
    # arbitrary, fixed, and stated in NORMALISATION.md because the rates are
    # otherwise not reconstructable.
    per_lang: dict[str, dict[str, int]] = {}

    def bump(tag: str, key: str) -> None:
        per_lang.setdefault(tag, {"n": 0, "sub": 0, "del": 0, "ins": 0})[key] += 1

    for t in ref.tokens:
        bump(t.tag, "n")
    last_tag = ref.tokens[0].tag if ref.tokens else "neutral"
    for kind, i, _j in ops:
        if i is not None:
            last_tag = ref.tokens[i].tag
            if kind in ("sub", "del"):
                bump(last_tag, kind)
        else:
            bump(last_tag, "ins")

    # ref index -> alignment outcome, and the hyp index it landed on
    outcome: dict[int, tuple[str, int | None]] = {}
    ins_after: dict[int, int] = {}
    cursor = -1
    for kind, i, j in ops:
        if kind in ("equal", "sub"):
            outcome[i] = (kind, j)
            cursor = i
        elif kind == "del":
            outcome[i] = ("del", None)
            cursor = i
        else:
            ins_after[cursor] = ins_after.get(cursor, 0) + 1

    points = _switch_points(ref.tokens)
    correct_points = 0
    for i in points:
        left, right = outcome.get(i), outcome.get(i + 1)
        ok = (
            left is not None
            and right is not None
            and left[0] == "equal"
            and right[0] == "equal"
            # Nothing hallucinated at the seam: the two hyp tokens are adjacent.
            and left[1] is not None
            and right[1] is not None
            and right[1] == left[1] + 1
        )
        correct_points += int(ok)

    adjacent = {i for i in points} | {i + 1 for i in points}
    adj_err = sum(
        1 for i in adjacent if outcome.get(i, ("del", None))[0] in ("sub", "del")
    )
    adj_err += sum(ins_after.get(i, 0) for i in points)
    non_adj = [i for i in range(len(ref.tokens)) if i not in adjacent]
    non_err = sum(
        1 for i in non_adj if outcome.get(i, ("del", None))[0] in ("sub", "del")
    )
    non_err += sum(c for i, c in ins_after.items() if i not in points)

    # D3/D4: the signal case- and punctuation-folding discarded, recovered.
    case_pairs = case_err = punct_pairs = punct_err = 0
    for kind, i, j in ops:
        if kind != "equal":
            continue
        case_pairs += 1
        case_err += int(ref.tokens[i].cased != hyp.tokens[j].cased)
        punct_pairs += 1
        punct_err += int(ref.tokens[i].punct != hyp.tokens[j].punct)

    # D6: is the model deleting fillers, or inserting them? Answered by a
    # second alignment over the filler-retaining token streams.
    fops = align([t.text for t in ref.all_tokens], [t.text for t in hyp.all_tokens])
    filler_del = sum(
        1 for k, i, _ in fops if k == "del" and ref.all_tokens[i].is_filler
    )
    filler_ins = sum(
        1 for k, _, j in fops if k == "ins" and hyp.all_tokens[j].is_filler
    )

    ref_chars, hyp_chars = " ".join(r), " ".join(h)

    return {
        "ref_tokens": len(r),
        "hyp_tokens": len(h),
        "sub": subs,
        "del": dels,
        "ins": ins,
        "wer": _rate(subs + dels + ins, len(r)),
        "ref_chars": len(ref_chars),
        "char_errors": edit_distance(ref_chars, hyp_chars),
        "cer": _rate(edit_distance(ref_chars, hyp_chars), len(ref_chars)),
        "per_language": per_lang,
        "switch_points": len(points),
        "switch_points_correct": correct_points,
        "switch_adjacent_tokens": len(adjacent),
        "switch_adjacent_errors": adj_err,
        "non_switch_tokens": len(non_adj),
        "non_switch_errors": non_err,
        "case_pairs": case_pairs,
        "case_errors": case_err,
        "punct_pairs": punct_pairs,
        "punct_errors": punct_err,
        "indic_hyp_tokens": hyp.indic_source_tokens,
        "hyp_raw_tokens": hyp.raw_token_count,
        "fillers_ref": sum(1 for t in ref.all_tokens if t.is_filler),
        "fillers_hyp": sum(1 for t in hyp.all_tokens if t.is_filler),
        "fillers_deleted_by_model": filler_del,
        "fillers_inserted_by_model": filler_ins,
    }


_SUMMABLE = (
    "ref_tokens", "hyp_tokens", "sub", "del", "ins", "ref_chars", "char_errors",
    "switch_points", "switch_points_correct", "switch_adjacent_tokens",
    "switch_adjacent_errors", "non_switch_tokens", "non_switch_errors",
    "case_pairs", "case_errors", "punct_pairs", "punct_errors",
    "indic_hyp_tokens", "hyp_raw_tokens", "fillers_ref", "fillers_hyp",
    "fillers_deleted_by_model", "fillers_inserted_by_model",
)


def aggregate(per_utt: dict[str, dict]) -> dict:
    """Corpus totals. Pooled — errors and tokens summed across utterances, then
    divided — never the mean of per-utterance rates, which weights a 3-word
    utterance the same as a 30-word one."""
    tot = {k: 0 for k in _SUMMABLE}
    langs: dict[str, dict[str, int]] = {}
    for s in per_utt.values():
        for k in _SUMMABLE:
            tot[k] += s[k]
        for tag, counts in s["per_language"].items():
            acc = langs.setdefault(tag, {"n": 0, "sub": 0, "del": 0, "ins": 0})
            for k, v in counts.items():
                acc[k] += v

    per_language = {
        tag: {
            **c,
            "error_rate": _rate(c["sub"] + c["del"] + c["ins"], c["n"]),
        }
        for tag, c in sorted(langs.items())
    }

    return {
        "utterances": len(per_utt),
        "wer": _rate(tot["sub"] + tot["del"] + tot["ins"], tot["ref_tokens"]),
        "cer": _rate(tot["char_errors"], tot["ref_chars"]),
        "counts": tot,
        "per_language": per_language,
        "switch_point_accuracy": _rate(
            tot["switch_points_correct"], tot["switch_points"]
        ),
        "switch_adjacent_wer": _rate(
            tot["switch_adjacent_errors"], tot["switch_adjacent_tokens"]
        ),
        "non_switch_wer": _rate(tot["non_switch_errors"], tot["non_switch_tokens"]),
        "case_error_rate": _rate(tot["case_errors"], tot["case_pairs"]),
        "punct_error_rate": _rate(tot["punct_errors"], tot["punct_pairs"]),
        "script_fold_rate": _rate(tot["indic_hyp_tokens"], tot["hyp_raw_tokens"]),
        "fillers": {
            "reference": tot["fillers_ref"],
            "hypothesis": tot["fillers_hyp"],
            "deleted_by_model": tot["fillers_deleted_by_model"],
            "inserted_by_model": tot["fillers_inserted_by_model"],
        },
    }


# ---------------------------------------------------------------------------
# D11. Heuristic tagger — SMOKE TESTS ONLY.
# ---------------------------------------------------------------------------

_HINDI_HINT = frozenset(
    {"hai", "hain", "mein", "kya", "kaisa", "nahi", "aaj", "abhi", "kar", "karo",
     "raha", "rahi", "hun", "ka", "ki", "ke", "se", "ko", "aur", "bhi", "kam",
     "dhang", "tha", "thi", "accha", "theek", "bahut", "kal", "main", "yeh",
     "woh", "ja", "jao", "de", "do", "le", "lo", "baje", "wala", "hoga"}
)


def guess_tags(reference: str) -> list[str]:
    """Best-effort tags for smoke-testing. Never for a published number — see
    NORMALISATION.md D11. `to` is an English word and a Hindi particle, spelled
    identically; no text-only rule fixes that."""
    tags = []
    for raw, _fs in _split_fs(unicodedata.normalize("NFC", reference)):
        core = _strip_punct(raw)[0].lower()
        if not core or core.isdigit() or core in NUMBER_WORDS:
            tags.append("neutral")
        elif VARIANTS.get(core, core) in _HINDI_HINT:
            tags.append("hi")
        else:
            tags.append("en")
    return tags


# ---------------------------------------------------------------------------
# §2 results discipline: keyed by (eval-set content hash, model id), never
# overwritten.
# ---------------------------------------------------------------------------


def _sha(obj) -> str:
    blob = json.dumps(obj, sort_keys=True, ensure_ascii=False, separators=(",", ":"))
    return hashlib.sha256(blob.encode("utf-8")).hexdigest()


def evalset_hash(records: list[dict]) -> str:
    """Content hash of the frozen eval set.

    Includes the policy version and the tables that define it: change how a
    reference is normalised and you have changed the eval set, so results land
    in a different directory instead of being compared across a silent policy
    shift.
    """
    return _sha(
        {
            "policy": NORMALISATION_POLICY_VERSION,
            "variants": VARIANTS,
            "fillers": sorted(FILLERS),
            "numbers": NUMBER_WORDS,
            "records": sorted(
                (
                    {
                        "utt_id": r["utt_id"],
                        "reference": r["reference"],
                        "tags": r.get("tags"),
                    }
                    for r in records
                ),
                key=lambda r: r["utt_id"],
            ),
        }
    )


def _slug(text: str) -> str:
    s = re.sub(r"[^A-Za-z0-9._-]+", "-", text).strip("-")
    if not s:
        raise ValueError("model id must contain at least one alphanumeric character")
    return s


def write_result(results_dir: str, report: dict) -> str:
    """`results/<evalset-hash>/<model-id>/<hyp-hash>.json`, never overwritten.

    Never-overwrite is mechanical, not aspirational: the filename contains the
    hypothesis hash, so a re-run with the same hypotheses rewrites byte-identical
    content and a re-run with different ones lands somewhere else. If the bytes
    differ anyway (a code change, a table edit that escaped the hash) we refuse
    rather than clobber a number someone may already have quoted.
    """
    eh = report["eval_set"]["content_hash"][:16]
    hh = report["hypotheses"]["content_hash"][:16]
    base = os.path.join(results_dir, eh)
    os.makedirs(os.path.join(base, _slug(report["model_id"])), exist_ok=True)

    manifest_path = os.path.join(base, "EVALSET.json")
    manifest = {
        "content_hash": report["eval_set"]["content_hash"],
        "normalisation_policy_version": NORMALISATION_POLICY_VERSION,
        "utterances": report["eval_set"]["utterances"],
        "utt_ids": report["eval_set"]["utt_ids"],
    }
    if os.path.exists(manifest_path):
        with open(manifest_path, encoding="utf-8") as fh:
            if json.load(fh) != manifest:
                raise RuntimeError(
                    f"{manifest_path} disagrees with this eval set despite an "
                    "identical content hash — refusing to overwrite"
                )
    else:
        with open(manifest_path, "w", encoding="utf-8") as fh:
            json.dump(manifest, fh, indent=2, ensure_ascii=False, sort_keys=True)
            fh.write("\n")

    path = os.path.join(base, _slug(report["model_id"]), f"{hh}.json")
    blob = json.dumps(report, indent=2, ensure_ascii=False, sort_keys=True) + "\n"
    if os.path.exists(path):
        with open(path, encoding="utf-8") as fh:
            if fh.read() != blob:
                raise RuntimeError(
                    f"{path} exists with different content — results are never "
                    "overwritten (Hinglish Dictation MVP.md §2). Delete it "
                    "deliberately if you really mean to."
                )
    else:
        with open(path, "w", encoding="utf-8") as fh:
            fh.write(blob)

    # Append-only run log. The result file carries no timestamp so that an
    # identical re-run is byte-identical; provenance lives here instead.
    with open(os.path.join(base, "runs.jsonl"), "a", encoding="utf-8") as fh:
        fh.write(
            json.dumps(
                {
                    "at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
                    "model_id": report["model_id"],
                    "hypotheses_hash": report["hypotheses"]["content_hash"],
                    "wer": report["summary"]["wer"],
                },
                ensure_ascii=False,
            )
            + "\n"
        )
    return path


# ---------------------------------------------------------------------------
# Driver
# ---------------------------------------------------------------------------


def load_jsonl(path: str) -> list[dict]:
    out = []
    with open(path, encoding="utf-8") as fh:
        for lineno, line in enumerate(fh, 1):
            line = line.strip()
            if not line or line.startswith("//"):
                continue
            try:
                out.append(json.loads(line))
            except json.JSONDecodeError as exc:
                raise ValueError(f"{path}:{lineno}: {exc}") from exc
    return out


def score_dataset(
    eval_records: list[dict],
    hypotheses: dict[str, str],
    *,
    model_id: str,
    keep_fillers: bool = False,
    drop_false_starts: bool = False,
    tags_source: str = "manifest",
) -> dict:
    per_utt: dict[str, dict] = {}
    missing: list[str] = []
    for rec in eval_records:
        utt = rec["utt_id"]
        if utt not in hypotheses:
            missing.append(utt)
            continue
        ref = normalise(
            rec["reference"],
            rec.get("tags"),
            keep_fillers=keep_fillers,
            drop_false_starts=drop_false_starts,
            is_reference=True,
        )
        hyp = normalise(
            hypotheses[utt],
            None,
            keep_fillers=keep_fillers,
            drop_false_starts=drop_false_starts,
        )
        per_utt[utt] = score_utterance(ref, hyp)

    if missing:
        # A partial run is a different measurement, not a smaller one. Silently
        # skipping utterances is the classic way to publish a flattering number.
        raise ValueError(
            f"{len(missing)} eval utterance(s) have no hypothesis: "
            f"{', '.join(missing[:5])}{' …' if len(missing) > 5 else ''}"
        )

    extra = sorted(set(hypotheses) - {r["utt_id"] for r in eval_records})
    return {
        "model_id": model_id,
        "normalisation_policy_version": NORMALISATION_POLICY_VERSION,
        "options": {
            "keep_fillers": keep_fillers,
            "drop_false_starts": drop_false_starts,
            "tags_source": tags_source,
        },
        "eval_set": {
            "content_hash": evalset_hash(eval_records),
            "utterances": len(eval_records),
            "utt_ids": sorted(r["utt_id"] for r in eval_records),
        },
        "hypotheses": {
            "content_hash": _sha(
                {
                    "model_id": model_id,
                    "eval_set": evalset_hash(eval_records),
                    "options": [keep_fillers, drop_false_starts, tags_source],
                    "hyp": dict(sorted(hypotheses.items())),
                }
            ),
            "ignored_extra_ids": extra,
        },
        "summary": aggregate(per_utt),
        "per_utterance": per_utt,
    }


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(
        description="Code-switch-aware WER/CER scorer. Offline; scores "
        "transcripts, never runs a model. See eval/NORMALISATION.md."
    )
    p.add_argument("--eval-set", required=True,
                   help="JSONL: {utt_id, reference, tags:[...]}")
    p.add_argument("--hyp", required=True, help="JSONL: {utt_id, hypothesis}")
    p.add_argument("--model-id", required=True,
                   help="stable id of the system under test, e.g. srota-0.6b")
    p.add_argument("--results", default=None,
                   help="results/ root; omit to print without writing")
    p.add_argument("--keep-fillers", action="store_true", help="D6: score umm/uh")
    p.add_argument("--drop-false-starts", action="store_true",
                   help="D7: score the clean-intent transcript")
    p.add_argument("--guess-tags", action="store_true",
                   help="D11: heuristic language tags. Smoke tests only.")
    p.add_argument("--publish", action="store_true",
                   help="assert this run is quotable (refuses guessed tags)")
    args = p.parse_args(argv)

    records = load_jsonl(args.eval_set)
    tags_source = "manifest"
    for rec in records:
        if rec.get("tags"):
            continue
        if not args.guess_tags:
            raise SystemExit(
                f"utterance {rec['utt_id']!r} has no language tags. Add them to "
                "the eval set (NORMALISATION.md D11), or pass --guess-tags for a "
                "smoke test."
            )
        rec["tags"] = guess_tags(rec["reference"])
        tags_source = "heuristic"

    if args.publish and tags_source != "manifest":
        raise SystemExit(
            "--publish refused: this run used heuristic language tags, and a "
            "guessed tag in a published code-switching number is the same class "
            "of error as an inconsistent reference (NORMALISATION.md D11)."
        )

    hyp_records = load_jsonl(args.hyp)
    hypotheses = {r["utt_id"]: r.get("hypothesis", "") for r in hyp_records}
    if len(hypotheses) != len(hyp_records):
        raise SystemExit("duplicate utt_id in hypothesis file")

    try:
        report = score_dataset(
            records,
            hypotheses,
            model_id=args.model_id,
            keep_fillers=args.keep_fillers,
            drop_false_starts=args.drop_false_starts,
            tags_source=tags_source,
        )
    except (ValueError, RuntimeError) as exc:
        # A policy violation is a fixable input problem, not a crash. Print the
        # reason, not a traceback -- the point of failing loudly is that the
        # message tells you what to do.
        raise SystemExit(f"error: {exc}") from None

    s = report["summary"]
    print(json.dumps(s, indent=2, ensure_ascii=False))
    if tags_source == "heuristic":
        print("\n[warning] heuristic language tags — not a publishable number.",
              file=sys.stderr)
    if args.results:
        print(f"\nwrote {write_result(args.results, report)}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
