#!/usr/bin/env python3
"""Turn `manifest.jsonl` (built by `record.py`) into the eval-set JSONL that
`eval/score.py` eats — same output shape as `eval/e1/to_evalset.py`:
`{"utt_id": ..., "reference": ..., "tags": [...]}`.

    python3 eval/readaloud/to_evalset.py --out eval/readaloud/readaloud.jsonl

Unlike the E1 converter, this does not read hand-filled `TAGS:` lines — see
`tags.py` for why the read-aloud set's tags can be derived from the
already-authored `native` column instead of typed by hand. It still refuses
rather than guesses wherever that derivation can't be trusted:

  * `native`/`reference` word-count mismatch (tags.py returns None)  -> refuse
  * reference contains Indic script (D1)                             -> refuse
  * duplicate id, or an id missing `reference`                       -> refuse
  * no rows recorded yet                                             -> refuse

This script never fixes, completes, or guesses a reference or a tag; a row it
can't validate is reported (id + reason) and left out, exactly like
`eval/e1/to_evalset.py --allow-partial` leaves out an unfilled block.

T-037 two-speaker split: a "core" utterance is recorded once per speaker
(same prompt `id`, different `speaker`), so `id` alone is no longer unique
in the manifest. A row's `utt_id` is `f"{id}::{speaker}"` whenever the row
carries a `speaker` field, and plain `id` when it doesn't (older
single-speaker manifests, and every existing test fixture here, have no
`speaker` field — this keeps them scoring exactly as before). Duplicate
detection follows the same rule: two rows collide only if both `id` AND
`speaker` match.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from tags import derive_tags  # noqa: E402

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from score import has_indic  # noqa: E402

HERE = Path(__file__).resolve().parent
DEFAULT_MANIFEST = HERE / "manifest.jsonl"


def _load_manifest(path: Path) -> list[dict]:
    if not path.exists():
        sys.exit(f"no manifest at {path} — run record.py first")
    return [json.loads(l) for l in path.read_text().splitlines() if l.strip()]


def build(rows: list[dict]) -> tuple[list[dict], list[str]]:
    out: list[dict] = []
    problems: list[str] = []
    seen: set[str] = set()

    for r in rows:
        uid = r.get("id")
        if not uid:
            problems.append("row with no id")
            continue
        speaker = r.get("speaker")
        utt_id = f"{uid}::{speaker}" if speaker else uid
        dedup_key = (uid, speaker)
        if dedup_key in seen:
            problems.append(f"{utt_id}: duplicate id")
            continue
        seen.add(dedup_key)

        reference = r.get("reference")
        if not reference:
            problems.append(f"{uid}: empty/missing reference")
            continue
        if has_indic(reference):
            problems.append(f"{uid}: reference contains Indic script (D1) — {reference!r}")
            continue

        tags = derive_tags(r.get("native"), reference)
        if tags is None:
            problems.append(
                f"{uid}: native/reference word-count mismatch — "
                f"native={r.get('native')!r} reference={reference!r}"
            )
            continue

        out.append({"utt_id": utt_id, "reference": reference, "tags": tags})

    return out, problems


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--manifest", default=str(DEFAULT_MANIFEST))
    ap.add_argument("--out", required=True)
    args = ap.parse_args()

    rows = _load_manifest(Path(args.manifest))
    if not rows:
        sys.exit("manifest is empty — nothing recorded yet")

    out, problems = build(rows)

    for p in problems:
        print(f"[skip] {p}", file=sys.stderr)

    if not out:
        sys.exit("every row failed validation — see [skip] lines above; nothing written")

    Path(args.out).write_text(
        "\n".join(json.dumps(r, ensure_ascii=False) for r in out) + "\n"
    )
    print(f"wrote {len(out)}/{len(rows)} utterances -> {args.out}")
    if problems:
        print(f"{len(problems)} row(s) skipped — fix and re-run (see stderr above).")


if __name__ == "__main__":
    main()
