"""Reference-free code-switching comparison of the local ASR models.

WHY THERE IS NO WER IN THIS FILE
--------------------------------
The 631-clip corpus has zero reference transcripts (`eval/corpus_triage.md` §1).
Any WER printed here would be measuring the shipping ASR against itself. So this
harness reports only metrics that need no ground truth:

  script_consistency_rate  (wispr-local `bench/script_metrics.py`)  - does an
      utterance obey a single Indic-script policy, and does any single word mix
      Latin with an Indic script (the `Kम` defect)?
  lexeme_stability         (same module) - is one lexeme rendered one way every
      time it appears across the whole set (the `ढंग`/`dhang` defect)?
  corpus_script_split      (derived here) - across the set, what fraction of
      utterances did the model render Devanagari vs Roman? A model that flips
      between them two minutes apart is failing at code-switching even though
      every single utterance is internally consistent.
  load_s / latency p50,p95 / rtfx / peak RSS - honestly comparable without any
      reference, and they are what a <400 ms dictation budget is spent on.
  pairwise_token_divergence (derived here) - how far apart two models' outputs
      are AFTER Phyllis's normalisation (`eval/score.py`, NORMALISATION.md D1/D2)
      folds Devanagari to Roman, so orthography is not counted as disagreement.
      NEITHER SIDE IS A REFERENCE. This is not WER and must never be quoted as
      accuracy; it only ranks which clips are worth a human's transcription time.

REUSE
-----
Adapters and metrics come from `wispr-local` (a different, READ-ONLY repo) by
import, in place. Nothing there is copied or modified. `bench/worker.py` is the
one piece NOT reused: it computes WER off `item["reference_text"]` on every row,
which is exactly the thing that cannot exist here — see `eval/cs_worker.py`.

Normalisation for the cross-model comparison is Phyllis's shipped `eval/score.py`
(`normalise`, `align`), unmodified.

Usage (from the astro repo root):
    python eval/codeswitch_bench.py --models qwen3-asr,qwen3-asr-0.6b,parakeet,mlx-whisper
    python eval/codeswitch_bench.py --report-only     # re-aggregate existing JSONL

    # T-023: incumbent added as a 5th contender, written alongside (not over)
    # the merged 4-model report.
    python eval/codeswitch_bench.py --report-only \
        --models qwen3-asr,qwen3-asr-0.6b,parakeet,mlx-whisper,gemma-e4b-4bit \
        --report-json codeswitch_bench_5model.json
"""

from __future__ import annotations

import argparse
import csv
import json
import os
import shutil
import subprocess
import sys
from collections import Counter, defaultdict
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
RESULTS = REPO / "eval" / "results"
RAW = RESULTS / "raw"
DEFAULT_WISPR_ROOT = os.path.expanduser("~/Github_project_portfolio/wispr-local")
RECORDINGS = Path(
    os.path.expanduser("~/Library/Application Support/com.anand.astro/recordings")
)

sys.path.insert(0, str(REPO))
from eval.score import align, normalise  # noqa: E402


def _wispr(wispr_root: str):
    root = os.path.abspath(os.path.expanduser(wispr_root))
    if root not in sys.path:
        sys.path.insert(0, root)
    from benchmark.bench import metrics, script_metrics  # noqa: E402

    return script_metrics, metrics


# ---------------------------------------------------------------------------
# Tier A manifest
# ---------------------------------------------------------------------------


def build_manifest(work_dir: Path, max_rank: int = 76) -> Path:
    """Tier A = ranks 1-76 of `eval/candidates.csv` — the corpus's entire
    code-switch yield (`eval/corpus_triage.md` §5).

    The recordings directory is LIVE USER DATA. Every WAV is *copied* out to a
    scratch dir; nothing under `com.anand.astro/` is opened for writing.
    """
    rows = [r for r in csv.DictReader((REPO / "eval" / "candidates.csv").open())]
    tier = sorted(
        (r for r in rows if r["rank"] and int(r["rank"]) <= max_rank),
        key=lambda r: int(r["rank"]),
    )
    audio_dir = work_dir / "audio"
    audio_dir.mkdir(parents=True, exist_ok=True)
    manifest = work_dir / "tier_a.jsonl"
    with manifest.open("w") as f:
        for r in tier:
            src = RECORDINGS / r["file_name"]
            dst = audio_dir / r["file_name"]
            if not dst.exists():
                shutil.copy2(src, dst)  # read source, write only to scratch
            f.write(
                json.dumps(
                    {
                        "utt_id": r["utt_id"],
                        "rank": int(r["rank"]),
                        "wav_path": str(dst),
                        "duration_s": float(r["duration_s"]),
                        "class": r["class"],
                        "tags": r["tags"],
                    }
                )
                + "\n"
            )
    return manifest


# ---------------------------------------------------------------------------
# Run
# ---------------------------------------------------------------------------


def run_model(model: str, manifest: Path, python: str, wispr_root: str) -> dict:
    out = RAW / f"{model}.jsonl"
    cmd = [
        python,
        str(REPO / "eval" / "cs_worker.py"),
        "--adapter", model,
        "--manifest", str(manifest),
        "--out", str(out),
        "--wispr-root", wispr_root,
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True, cwd=str(REPO))
    if proc.returncode != 0:
        # Boundary (d): a model that will not load from cache is SKIPPED and the
        # reason reported. We never pull weights.
        tail = proc.stderr.strip().splitlines()[-6:]
        print(f"[{model}] SKIPPED — worker exited {proc.returncode}", file=sys.stderr)
        return {"adapter": model, "skipped": True, "reason": "\n".join(tail)}
    summary = json.loads(proc.stdout.strip().splitlines()[-1])
    summary["raw_path"] = str(out.relative_to(REPO))  # repo-relative: portable
    (RAW / f"{model}.summary.json").write_text(json.dumps(summary, indent=2))
    return summary


# ---------------------------------------------------------------------------
# Reference-free aggregation
# ---------------------------------------------------------------------------


def _canonical(word: str) -> str:
    """Phyllis's normalisation (D1/D2 + variant folding) reduced to one key.

    `ढंग` and `dhang` both land on `dhang`, so they are recognised as ONE lexeme
    rendered two ways — which is precisely what `lexeme_stability` wants to see.
    """
    try:
        toks = normalise(word).tokens
    except Exception:
        return ""
    return " ".join(t.text for t in toks)


def build_lexeme_map(hyps: list[str], min_count: int = 2) -> dict[str, str]:
    """Surface form -> canonical lexeme id, built from the model's OWN output.

    Restricted to lexemes seen >= `min_count` times: a lexeme that appears once
    is trivially "stable" and would only inflate the rate.
    """
    sm, _ = _SM
    counts: Counter[str] = Counter()
    surface_to_lex: dict[str, str] = {}
    for h in hyps:
        for w in h.split():
            key = sm._norm(w)
            if not key:
                continue
            lex = _canonical(key)
            if not lex or " " in lex:  # multi-token expansions are not lexemes
                continue
            surface_to_lex[key] = lex
            counts[lex] += 1
    return {k: v for k, v in surface_to_lex.items() if counts[v] >= min_count}


def corpus_script_split(hyps: list[str]) -> dict:
    """The 08:41/08:42 defect, at corpus scale, plus off-script hallucination.

    `script_consistency_rate` is per-utterance and cannot see a model that is
    perfectly consistent *within* each utterance while flipping policy *between*
    them. This does: it counts how many utterances came out in an Indic script
    vs pure Latin. `policy_purity` is the share of the majority choice — 1.0
    means the model picked one policy and held it for all 76 clips.

    `other_script` is separate and is never a policy choice: the corpus is
    Hindi/Gujarati/English only (`eval/corpus_triage.md` §2), so a hypothesis in
    Thai, Chinese, Japanese or Cyrillic is an unambiguous error that needs no
    reference transcript to identify. It is excluded from the purity denominator
    so a model cannot look "pure" by hallucinating its way out of the corpus.
    """
    sm, _ = _SM
    buckets: Counter[str] = Counter()
    for h in hyps:
        if not h.strip():
            buckets["no_output"] += 1
            continue
        scripts = sm.scripts_in(h)
        indic = scripts & {"deva", "gujr"}
        if not scripts:
            buckets["other_script"] += 1
        elif indic and "latn" in scripts:
            buckets["mixed_deva_latn"] += 1
        elif indic:
            buckets["indic_only"] += 1
        else:
            buckets["latin_only"] += 1
    n_total = sum(buckets.values())
    # Roman vs native is the policy axis; a Roman-script utterance with English
    # words in it is still "Roman policy".
    native = buckets["indic_only"] + buckets["mixed_deva_latn"]
    roman = buckets["latin_only"]
    scored = native + roman
    purity = (max(native, roman) / scored) if scored else 0.0
    return {
        "counts": dict(buckets),
        "n_policy_scored": scored,
        "native_policy_utts": native,
        "roman_policy_utts": roman,
        "policy_purity": purity,
        "off_script_rate": (buckets["other_script"] / n_total) if n_total else 0.0,
        "no_output_rate": (buckets["no_output"] / n_total) if n_total else 0.0,
    }


def split_unstable(unstable: dict[str, list[str]]) -> dict:
    """Not every "unstable" lexeme is a model defect.

    `_canonical` folds Devanagari to Roman AND applies score.py's spelling-variant
    map, so it can collapse two genuinely different words (`कम` kam / `काम` kaam)
    onto one key. Those are folding artifacts, not rendering inconsistency.
    A lexeme whose surface forms differ *in script* cannot be that artifact — it
    is the `ढंग`/`dhang` defect verbatim. So report the two separately and only
    treat the cross-script count as evidence.
    """
    sm, _ = _SM
    cross, same = {}, {}
    for lex, forms in unstable.items():
        seen = {frozenset(sm.scripts_in(f)) for f in forms}
        (cross if len(seen) > 1 else same)[lex] = forms
    return {"cross_script": cross, "same_script": same}


def summarise_model(rows: list[dict], summary: dict) -> dict:
    sm, mt = _SM
    ok = [r for r in rows if r["success"]]
    hyps = [r["transcript"] for r in ok]
    utt_hyps = [(r["utt_id"], r["transcript"], None) for r in ok]

    lex_map = build_lexeme_map(hyps)
    s = sm.summarize(utt_hyps, lex_map)

    lat = [r["latency_ms"] for r in ok]
    rtfx = [r["rtfx"] for r in ok if r["rtfx"]]
    langs = Counter(
        (r.get("extra") or {}).get("detected_language")
        for r in ok
        if (r.get("extra") or {}).get("detected_language")
    )
    return {
        "adapter": summary["adapter"],
        "provider": summary.get("provider", summary["adapter"]),
        "n": len(rows),
        "n_ok": len(ok),
        "n_empty": sum(1 for h in hyps if not h.strip()),
        "load_s": round(summary["load_s"], 1),
        "peak_rss_mb": round(summary["peak_rss_mb"]),
        "latency_p50_ms": round(mt.percentile(lat, 0.5)),
        "latency_p95_ms": round(mt.percentile(lat, 0.95)),
        "rtfx_median": round(mt.percentile(rtfx, 0.5), 1),
        "script_consistency_rate": s["script_consistency_rate"],
        "n_mixed_script_words": s["n_mixed_script_words"],
        "offending_words": s["offending_words"][:40],
        "lexeme_stability_rate": s.get("lexeme_stability_rate"),
        "n_lexemes_scored": len(lex_map and set(lex_map.values())),
        "unstable_lexemes": (_u := s.get("unstable_lexemes", {})),
        "unstable_breakdown": (_ub := split_unstable(_u)),
        "n_cross_script_unstable": len(_ub["cross_script"]),
        "n_same_script_unstable": len(_ub["same_script"]),
        "corpus_script_split": (_css := corpus_script_split(hyps)),
        "off_script_rate": round(_css["off_script_rate"], 3),
        "detected_languages": dict(langs),
    }


# ---------------------------------------------------------------------------
# Cross-model divergence (NOT WER — no reference exists on either side)
# ---------------------------------------------------------------------------


def _tokens(text: str) -> list[str]:
    try:
        return [t.text for t in normalise(text).tokens]
    except Exception:
        return text.lower().split()


def divergence(a: str, b: str) -> float:
    """Symmetric token divergence in [0,1] after D1/D2 normalisation.

    Edit ops / max(len_a, len_b) so neither side is privileged as a reference.
    """
    ta, tb = _tokens(a), _tokens(b)
    if not ta and not tb:
        return 0.0
    ops = align(ta, tb)
    errs = sum(1 for op, _, _ in ops if op != "equal")
    return min(1.0, errs / max(len(ta), len(tb), 1))


def disagreement_table(by_model: dict[str, dict[str, dict]], meta: dict) -> list[dict]:
    models = sorted(by_model)
    out = []
    for utt_id, m in meta.items():
        texts = {}
        for mdl in models:
            row = by_model[mdl].get(utt_id)
            if row and row["success"]:
                texts[mdl] = row["transcript"]
        pairs = []
        names = sorted(texts)
        for i in range(len(names)):
            for j in range(i + 1, len(names)):
                pairs.append((names[i], names[j], divergence(texts[names[i]], texts[names[j]])))
        if not pairs:
            continue
        mean_d = sum(p[2] for p in pairs) / len(pairs)
        out.append(
            {
                "utt_id": utt_id,
                "rank": m["rank"],
                "duration_s": m["duration_s"],
                "tags": m["tags"],
                "n_models": len(texts),
                "mean_pairwise_divergence": round(mean_d, 3),
                "max_pairwise_divergence": round(max(p[2] for p in pairs), 3),
                "n_empty_outputs": sum(1 for t in texts.values() if not t.strip()),
                "hypotheses": texts,
            }
        )
    out.sort(key=lambda r: (-r["mean_pairwise_divergence"], r["rank"]))
    return out


# ---------------------------------------------------------------------------


_SM = None


def main() -> int:
    global _SM
    ap = argparse.ArgumentParser()
    ap.add_argument(
        "--models", default="qwen3-asr,qwen3-asr-0.6b,parakeet,mlx-whisper"
    )
    ap.add_argument("--wispr-root", default=DEFAULT_WISPR_ROOT)
    ap.add_argument("--python", default=sys.executable)
    ap.add_argument("--work-dir", default=os.environ.get("TMPDIR", "/tmp") + "/cs_bench")
    ap.add_argument("--report-only", action="store_true")
    ap.add_argument("--max-rank", type=int, default=76)
    # T-023: the 5-model run must not clobber the merged 4-model result, which is
    # cited by name in eval/results/codeswitch_bench.md. Default is unchanged, so
    # every existing invocation writes exactly where it always did.
    ap.add_argument("--report-json", default="codeswitch_bench.json")
    args = ap.parse_args()

    _SM = _wispr(args.wispr_root)
    RAW.mkdir(parents=True, exist_ok=True)
    work_dir = Path(args.work_dir)
    models = [m.strip() for m in args.models.split(",") if m.strip()]

    manifest = build_manifest(work_dir, args.max_rank)
    meta = {}
    for line in manifest.read_text().splitlines():
        d = json.loads(line)
        meta[d["utt_id"]] = d

    summaries = {}
    for m in models:
        sp = RAW / f"{m}.summary.json"
        if args.report_only:
            if sp.exists():
                summaries[m] = json.loads(sp.read_text())
            else:
                print(f"[{m}] no prior run, skipping", file=sys.stderr)
            continue
        s = run_model(m, manifest, args.python, args.wispr_root)
        if not s.get("skipped"):
            summaries[m] = s
        else:
            (RAW / f"{m}.skipped.json").write_text(json.dumps(s, indent=2))

    by_model = {}
    rows_by_model = {}
    for m, s in summaries.items():
        rows = [json.loads(l) for l in (REPO / s["raw_path"]).read_text().splitlines() if l.strip()]
        rows_by_model[m] = rows
        by_model[m] = {r["utt_id"]: r for r in rows}

    report = {
        "n_clips": len(meta),
        "total_audio_s": round(sum(v["duration_s"] for v in meta.values()), 1),
        "tier": f"A (ranks 1-{args.max_rank} of eval/candidates.csv)",
        "models": [summarise_model(rows_by_model[m], summaries[m]) for m in sorted(summaries)],
        "skipped": [
            json.loads(p.read_text()) for p in sorted(RAW.glob("*.skipped.json"))
        ],
        "disagreement": disagreement_table(by_model, meta),
    }
    (RESULTS / args.report_json).write_text(
        json.dumps(report, ensure_ascii=False, indent=2)
    )
    print(json.dumps({m["adapter"]: {
        "script_consistency_rate": m["script_consistency_rate"],
        "lexeme_stability_rate": m["lexeme_stability_rate"],
        "policy_purity": m["corpus_script_split"]["policy_purity"],
        "off_script": m["off_script_rate"],
        "cross_script_unstable": m["n_cross_script_unstable"],
        "p50": m["latency_p50_ms"], "rtfx": m["rtfx_median"],
    } for m in report["models"]}, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
