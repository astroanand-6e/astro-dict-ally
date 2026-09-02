#!/usr/bin/env python3
"""Turn a FILLED E1 worksheet into the eval-set JSONL that `eval/score.py` eats.

    python3 eval/e1/to_evalset.py \\
        --worksheet eval/e1/worksheet.pass1.md \\
        --out eval/e1/e1_pass1.jsonl

Output is one `{"utt_id": ..., "reference": ..., "tags": [...]}` per line,
exactly the shape `eval/score.py --eval-set` expects (`eval/fixtures/README.md`).
`tags` is omitted when the worksheet's `TAGS:` line is blank; `score.py` then
requires `--guess-tags` and refuses `--publish`, which is the intended
behaviour (NORMALISATION.md D11 — tags are data, never inference).

This script NEVER writes, fixes, completes or guesses a reference. It only
parses, validates and refuses. Validation is deliberately loud:

  * Devanagari / Gujarati / any Indic character in a reference  -> refuse (D1)
  * missing or empty REFERENCE line                             -> refuse
  * utt_id not in the known set                                 -> refuse
  * duplicate utt_id                                            -> refuse
  * TAGS length != reference token count, or an unknown tag     -> refuse (D11)
  * unbalanced <fs> markers                                     -> refuse (D7)

A partially filled worksheet is a legitimate mid-session state, so
`--allow-partial` downgrades "empty reference" to a skip-with-warning. Every
other check stays fatal.
"""

import argparse
import json
import os
import re
import sys
import unicodedata

HERE = os.path.dirname(os.path.abspath(__file__))

VALID_TAGS = {"en", "hi", "gu", "neutral"}

# Same ranges score.py treats as Indic (Devanagari, Gujarati, Bengali, Tamil,
# Telugu, Kannada, Malayalam, Gurmukhi, Oriya) plus the Devanagari extended and
# Vedic blocks.
_INDIC = re.compile(
    r"[ऀ-ॿঀ-৿਀-੿઀-૿଀-୿"
    r"஀-௿ఀ-౿ಀ-೿ഀ-ൿ"
    r"꣠-ꣿ᳐-᳿]"
)
_FS = re.compile(r"</?fs>")


class WorksheetError(Exception):
    pass


def parse_worksheet(text):
    """Yield (line_no, utt_id, reference, tags_raw) for each UTT block.

    Only fenced blocks containing a `UTT:` line are read; all surrounding prose
    is ignored, so the human can annotate the worksheet freely.
    """
    blocks = []
    cur = None
    for i, line in enumerate(text.splitlines(), 1):
        s = line.strip()
        if s.startswith("```"):
            if cur is not None:
                blocks.append(cur)
                cur = None
            else:
                cur = {"start": i + 1, "utt": None, "ref": None, "tags": None}
            continue
        if cur is None:
            continue
        for key, field in (("UTT:", "utt"), ("REFERENCE:", "ref"), ("TAGS:", "tags")):
            if s.upper().startswith(key):
                val = line.split(":", 1)[1].strip()
                if cur[field] is not None:
                    raise WorksheetError(
                        f"line {i}: duplicate {key} inside one block")
                cur[field] = val
                break
    if cur is not None:
        raise WorksheetError("unterminated ``` block at end of worksheet")
    return [b for b in blocks if b["utt"]]


def tokens_of(reference):
    """Whitespace tokens with <fs> markers removed (NORMALISATION.md D11)."""
    return _FS.sub(" ", reference).split()


def validate_block(b, known_ids, seen, allow_partial):
    utt = b["utt"]
    where = f"{utt} (worksheet line ~{b['start']})"
    if known_ids is not None and utt not in known_ids:
        raise WorksheetError(
            f"{where}: unknown utt_id. It is not in the E1 shortlist. "
            f"Do not add clips by hand -- change the shortlist and re-run "
            f"make_worksheet.py.")
    if utt in seen:
        raise WorksheetError(f"{where}: duplicate utt_id (first seen at line "
                             f"~{seen[utt]})")
    seen[utt] = b["start"]

    ref = b["ref"]
    if ref is None:
        raise WorksheetError(f"{where}: block has no REFERENCE: line")
    ref = unicodedata.normalize("NFC", ref).strip()
    if not ref:
        if allow_partial:
            return None
        raise WorksheetError(
            f"{where}: REFERENCE is empty. Transcribe it, or re-run with "
            f"--allow-partial to emit only the clips you have done.")

    m = _INDIC.search(ref)
    if m:
        raise WorksheetError(
            f"{where}: reference contains Indic script {m.group(0)!r} at "
            f"position {m.start()}. References are romanised Latin "
            f"(NORMALISATION.md D1); Indic in a reference is an error, not "
            f"something the scorer folds.")

    if ref.count("<fs>") != ref.count("</fs>"):
        raise WorksheetError(
            f"{where}: unbalanced <fs> markers ({ref.count('<fs>')} open, "
            f"{ref.count('</fs>')} close) -- NORMALISATION.md D7.")

    rec = {"utt_id": utt, "reference": " ".join(ref.split())}

    raw_tags = (b["tags"] or "").strip()
    if raw_tags:
        tags = raw_tags.replace(",", " ").split()
        bad = sorted({t for t in tags if t not in VALID_TAGS})
        if bad:
            raise WorksheetError(
                f"{where}: unknown language tag(s) {bad}; allowed are "
                f"{sorted(VALID_TAGS)} (NORMALISATION.md D11).")
        ntok = len(tokens_of(rec["reference"]))
        if len(tags) != ntok:
            raise WorksheetError(
                f"{where}: {len(tags)} tags for {ntok} reference tokens. One "
                f"tag per whitespace token, <fs> markers excluded "
                f"(NORMALISATION.md D11).")
        rec["tags"] = tags
    return rec


def convert(text, known_ids=None, allow_partial=False):
    blocks = parse_worksheet(text)
    if not blocks:
        raise WorksheetError("no `UTT:` blocks found -- is this an E1 worksheet?")
    seen, out, skipped = {}, [], []
    for b in blocks:
        rec = validate_block(b, known_ids, seen, allow_partial)
        if rec is None:
            skipped.append(b["utt"])
        else:
            out.append(rec)
    return out, skipped


def default_known_ids():
    from make_worksheet import EXPECTED_27  # noqa: E402
    return set(EXPECTED_27)


def main(argv=None):
    p = argparse.ArgumentParser(
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--worksheet", required=True, help="the FILLED worksheet .md")
    p.add_argument("--out", required=True, help="eval-set JSONL to write")
    p.add_argument("--known-ids", default=None,
                   help="file of allowed utt_ids, one per line "
                        "(default: the committed E1 27-clip shortlist)")
    p.add_argument("--allow-partial", action="store_true",
                   help="emit only the filled clips instead of refusing")
    p.add_argument("--require-tags", action="store_true",
                   help="refuse records with no TAGS: line (needed for a "
                        "score.py --publish run)")
    args = p.parse_args(argv)

    sys.path.insert(0, HERE)
    if args.known_ids:
        with open(args.known_ids, encoding="utf-8") as fh:
            known = {l.strip() for l in fh if l.strip() and not l.startswith("#")}
    else:
        known = default_known_ids()

    with open(args.worksheet, encoding="utf-8") as fh:
        text = fh.read()
    try:
        records, skipped = convert(text, known, args.allow_partial)
    except WorksheetError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1

    untagged = [r["utt_id"] for r in records if not r.get("tags")]
    if args.require_tags and untagged:
        print(f"error: --require-tags: {len(untagged)} record(s) have no TAGS: "
              f"line -- {untagged}", file=sys.stderr)
        return 1

    missing = sorted(known - {r["utt_id"] for r in records} - set(skipped))
    with open(args.out, "w", encoding="utf-8") as fh:
        for r in records:
            fh.write(json.dumps(r, ensure_ascii=False) + "\n")

    print(f"wrote {args.out}: {len(records)} reference(s)")
    if skipped:
        print(f"[partial] {len(skipped)} clip(s) still blank: {skipped}")
    if missing:
        print(f"[warning] {len(missing)} shortlist clip(s) absent from the "
              f"worksheet entirely: {missing}")
    if untagged:
        print(f"[warning] {len(untagged)} record(s) have no language tags. "
              f"score.py will need --guess-tags and will refuse --publish "
              f"(NORMALISATION.md D11): {untagged}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
