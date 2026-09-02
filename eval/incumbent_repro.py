"""Is the 631-clip corpus reproducible? — T-023 step 4.

`gemma-e4b-4bit` (wispr-local `GemmaE4B4bitAdapter`) is the backend that PRODUCED
every hypothesis stored in Astro's `history.db`, including all 76 Tier A clips
(`docs/PROVENANCE.md`). So for these clips the model's output already exists on
disk, recorded live months ago. Re-running the same weights on the same WAVs on
the same machine should therefore return the same text.

This asks whether it does. A mismatch is not a model-quality finding — it is a
REPRODUCIBILITY finding: it would mean the stored corpus cannot be regenerated,
which matters for anyone treating `history.db` hypotheses as a fixed baseline.

Comparison is done at three levels:
  raw          — byte-identical stored vs fresh transcript (after strip)
  normalised   — identical AFTER Phyllis's `eval/score.py` normalise() (D1/D2:
                 Devanagari folded to Roman, variants folded). This is the number
                 to quote: it does not count orthography as drift.
  divergence   — token edit rate stored-vs-fresh in [0,1], same symmetric measure
                 `codeswitch_bench.py` uses across models. NEITHER SIDE IS A
                 REFERENCE and this is NOT WER: the stored text is the same
                 model's own earlier output, not ground truth.

history.db is LIVE USER DATA and is opened read-only (`mode=ro`).

Usage (from the astro repo root):
    python eval/incumbent_repro.py
"""

from __future__ import annotations

import argparse
import csv
import json
import os
import sqlite3
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(REPO))
from eval.codeswitch_bench import RAW, RESULTS, divergence, _tokens  # noqa: E402

DB = Path(
    os.path.expanduser("~/Library/Application Support/com.anand.astro/history.db")
)


def stored_hypotheses(max_rank: int = 76) -> dict[str, dict]:
    """utt_id -> {file_name, stored}. READ-ONLY connection to live user data."""
    rows = [
        r
        for r in csv.DictReader((REPO / "eval" / "candidates.csv").open())
        if r["rank"] and int(r["rank"]) <= max_rank
    ]
    con = sqlite3.connect(f"file:{DB}?mode=ro", uri=True)
    out = {}
    for r in rows:
        hit = con.execute(
            "SELECT transcription_text FROM transcription_history WHERE file_name=?",
            (r["file_name"],),
        ).fetchall()
        out[r["utt_id"]] = {
            "file_name": r["file_name"],
            "rank": int(r["rank"]),
            "tags": r["tags"],
            "n_history_rows": len(hit),
            "stored": hit[0][0] if len(hit) == 1 else None,
        }
    con.close()
    return out


def _norm_key(text: str) -> str:
    return " ".join(_tokens(text or ""))


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--adapter", default="gemma-e4b-4bit")
    ap.add_argument("--max-rank", type=int, default=76)
    ap.add_argument("--out", default="incumbent_repro.json")
    args = ap.parse_args()

    stored = stored_hypotheses(args.max_rank)
    fresh_rows = [
        json.loads(line)
        for line in (RAW / f"{args.adapter}.jsonl").read_text().splitlines()
        if line.strip()
    ]
    fresh = {r["utt_id"]: r for r in fresh_rows}

    per_clip = []
    for utt_id, s in sorted(stored.items(), key=lambda kv: kv[1]["rank"]):
        f = fresh.get(utt_id)
        if s["stored"] is None or f is None or not f["success"]:
            per_clip.append(
                {
                    "utt_id": utt_id,
                    "rank": s["rank"],
                    "comparable": False,
                    "reason": "no unique history row"
                    if s["stored"] is None
                    else "no successful fresh run",
                }
            )
            continue
        a, b = s["stored"].strip(), (f["transcript"] or "").strip()
        per_clip.append(
            {
                "utt_id": utt_id,
                "rank": s["rank"],
                "tags": s["tags"],
                "comparable": True,
                "raw_match": a == b,
                "norm_match": _norm_key(a) == _norm_key(b),
                "divergence": round(divergence(a, b), 3),
                "stored": a,
                "fresh": b,
            }
        )

    comp = [c for c in per_clip if c["comparable"]]
    n = len(comp)
    divs = sorted(c["divergence"] for c in comp)
    report = {
        "adapter": args.adapter,
        "n_clips": len(per_clip),
        "n_comparable": n,
        "raw_match_rate": round(sum(c["raw_match"] for c in comp) / n, 3) if n else None,
        "norm_match_rate": round(sum(c["norm_match"] for c in comp) / n, 3) if n else None,
        "n_raw_match": sum(c["raw_match"] for c in comp),
        "n_norm_match": sum(c["norm_match"] for c in comp),
        "divergence_mean": round(sum(divs) / n, 3) if n else None,
        "divergence_median": divs[n // 2] if n else None,
        "n_divergence_zero": sum(1 for d in divs if d == 0.0),
        "n_divergence_ge_0_5": sum(1 for d in divs if d >= 0.5),
        "per_clip": per_clip,
        "caveat": (
            "n=%d clips, ONE speaker, ONE mic, ONE room. The stored text is the "
            "same model's own earlier output, NOT a reference transcript. No WER "
            "is computed or computable here." % n
        ),
    }
    (RESULTS / args.out).write_text(json.dumps(report, ensure_ascii=False, indent=2))
    print(json.dumps({k: v for k, v in report.items() if k != "per_clip"}, indent=2, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
