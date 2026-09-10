"""Run an ASR backend over an eval set and emit the hypothesis JSONL.

The missing link between `eval/fleurs_evalset.py` (which builds
{utt_id, reference, tags} + wavs) and `eval/score.py` (which wants
{utt_id, hypothesis} and computes real WER).

Deliberately dumb: it loads one adapter, walks the manifest in order, and
writes one line per clip. No scoring happens here — scoring is score.py's job
and it stays the single implementation of WER.

Usage:
    python eval/transcribe_evalset.py \
        --evalset eval/data/fleurs_hi_in_test/evalset.jsonl \
        --backend astro \
        --out eval/data/fleurs_hi_in_test/hyp_astro.jsonl

    python eval/score.py \
        --eval-set eval/data/fleurs_hi_in_test/evalset.jsonl \
        --hyp eval/data/fleurs_hi_in_test/hyp_astro.jsonl \
        --model-id astro
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    p.add_argument("--evalset", required=True, help="JSONL with utt_id + audio")
    p.add_argument("--backend", required=True,
                   help="registry name, e.g. astro / gemma-e4b-4bit / mlx-whisper")
    p.add_argument("--out", required=True, help="hypothesis JSONL to write")
    p.add_argument("--limit", type=int, default=0, help="0 = all")
    args = p.parse_args(argv)

    sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    from server.asr.registry import make_adapter

    root = os.path.dirname(os.path.abspath(args.evalset))
    rows = []
    with open(args.evalset) as fh:
        for line in fh:
            line = line.strip()
            if line:
                rows.append(json.loads(line))
    if args.limit:
        rows = rows[:args.limit]

    print(f"loading backend {args.backend!r} ...", flush=True)
    t0 = time.time()
    adapter = make_adapter(args.backend)
    if hasattr(adapter, "load"):
        adapter.load()
    print(f"loaded in {time.time() - t0:.1f}s; {len(rows)} clips", flush=True)

    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    n_ok = n_empty = 0
    with open(args.out, "w") as out:
        for i, row in enumerate(rows, 1):
            wav = row.get("audio")
            wav = wav if os.path.isabs(wav) else os.path.join(root, wav)

            try:
                res = adapter.transcribe(wav)
                # ASRAdapter contract (server/asr/base.py): TranscriptionResult
                # with .transcript. Tolerate str/dict in case a backend differs.
                if hasattr(res, "transcript"):
                    hyp = res.transcript if res.success else ""
                    if not res.success:
                        print(f"  [{i}/{len(rows)}] {row['utt_id']}: "
                              f"adapter error {res.error}", flush=True)
                elif isinstance(res, dict):
                    hyp = res.get("transcript") or res.get("text", "")
                else:
                    hyp = res
                hyp = (hyp or "").strip()
            except Exception as exc:  # a crash on one clip must not lose the run
                print(f"  [{i}/{len(rows)}] {row['utt_id']}: ERROR {exc}", flush=True)
                hyp = ""

            if hyp:
                n_ok += 1
            else:
                n_empty += 1

            out.write(json.dumps(
                {"utt_id": row["utt_id"], "hypothesis": hyp}, ensure_ascii=False
            ) + "\n")
            out.flush()

            if i % 10 == 0 or i == len(rows):
                print(f"  [{i}/{len(rows)}] ok={n_ok} empty={n_empty}", flush=True)

    print(f"wrote {args.out}  (ok={n_ok}, empty={n_empty})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
