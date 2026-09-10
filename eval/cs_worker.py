"""Run ONE ASR adapter over a Tier-A manifest in its own process.

Why this exists instead of `benchmark/bench/worker.py` from wispr-local: that
worker is *reference-coupled*. Every row it writes calls `metrics.wer(...)` on
`item["reference_text"]`, and this corpus has no reference transcripts at all
(`eval/corpus_triage.md` §1). Feeding it the shipping ASR's own hypothesis as a
"reference" would manufacture a WER number that measures nothing. So the loop is
re-implemented — but the *adapters* are wispr-local's, untouched and imported in
place, and so is every metric (`bench.script_metrics`, `bench.metrics.percentile`).

Deliberately emits NO wer/cer field. There is nothing to compute it against.

Usage (from the astro repo root):
    python eval/cs_worker.py --adapter qwen3-asr --manifest <jsonl> --out <jsonl>
"""

from __future__ import annotations

import argparse
import json
import os
import resource
import sys
import time
from pathlib import Path

DEFAULT_WISPR_ROOT = os.path.expanduser("~/Github_project_portfolio/wispr-local")


def _bootstrap(wispr_root: str) -> None:
    """Put wispr-local on sys.path. READ-ONLY: we import, never write there."""
    root = os.path.abspath(os.path.expanduser(wispr_root))
    if not os.path.isdir(os.path.join(root, "wispr", "asr")):
        raise SystemExit(f"wispr-local not found at {root!r} (need wispr/asr/)")
    if root not in sys.path:
        sys.path.insert(0, root)


def peak_rss_mb() -> float:
    # macOS reports ru_maxrss in bytes (Linux: kB). Same convention as
    # benchmark/bench/worker.py, kept identical so the numbers are comparable.
    return resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1e6


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--adapter", required=True)
    ap.add_argument("--manifest", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--wispr-root", default=DEFAULT_WISPR_ROOT)
    ap.add_argument("--limit", type=int, default=0)
    args = ap.parse_args()

    try:
        from server.asr.registry import make_adapter
        adapter = make_adapter(args.adapter)
    except Exception:
        _bootstrap(args.wispr_root)
        from wispr.cli import make_adapter  # noqa: E402
        adapter = make_adapter(args.adapter)
    t0 = time.monotonic()
    adapter.load()
    load_s = time.monotonic() - t0

    manifest_path = Path(args.manifest)
    items = [json.loads(l) for l in manifest_path.read_text().splitlines() if l.strip()]
    if args.limit:
        items = items[: args.limit]

    out_path = Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    n_ok = 0
    with out_path.open("w") as out:
        for item in items:
            r = adapter.transcribe(item["wav_path"])
            n_ok += bool(r.success)
            out.write(
                json.dumps(
                    {
                        "utt_id": item["utt_id"],
                        "rank": item["rank"],
                        "adapter": args.adapter,
                        "provider": adapter.name,
                        "success": r.success,
                        # The hypothesis. NOT scored against anything — there is
                        # no reference. It exists for the reference-free metrics
                        # and for the human who will hand-transcribe later.
                        "transcript": r.transcript,
                        "latency_ms": r.latency_ms,
                        "audio_duration_ms": r.audio_duration_ms,
                        "rtfx": r.rtfx,
                        "extra": r.extra,
                        "error": r.error,
                    },
                    ensure_ascii=False,
                )
                + "\n"
            )
            print(
                f"[{args.adapter}] {item['utt_id']} ok={r.success} {r.latency_ms:.0f}ms",
                file=sys.stderr,
            )

    print(
        json.dumps(
            {
                "adapter": args.adapter,
                "provider": adapter.name,
                "load_s": load_s,
                "peak_rss_mb": peak_rss_mb(),
                "n": len(items),
                "n_ok": n_ok,
            }
        )
    )


if __name__ == "__main__":
    main()
