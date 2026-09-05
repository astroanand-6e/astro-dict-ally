#!/usr/bin/env python3
"""Generate the static results site for the reference-free code-switch benchmark.

Stdlib only. No network, no npm, no CDN, no fonts. Reads the *published* JSON in
`eval/results/` and `eval/candidates.csv` and re-derives nothing: every metric
shown on the site is copied out of a file another agent already published, and
every published number is treated as read-only.

The one derived quantity is the per-hypothesis *script* badge (Latin / Devanagari /
Gujarati / Han / Kana / Cyrillic / Arabic / Thai), computed here from Unicode
ranges. It is a description of the bytes a model emitted, not a judgement of
whether the model was right.

    python3 eval/site/build.py          # writes index.html + data.js
    python3 eval/site/build.py --check  # verify the 27-clip set matches E1

Emphatically NOT computed anywhere in this file: WER, CER, or any accuracy score.
This corpus has zero reference transcripts. See eval/results/codeswitch_bench.md §0.
"""

import argparse
import csv
import datetime
import json
import os
import statistics
import sys
import unicodedata

HERE = os.path.dirname(os.path.abspath(__file__))
EVAL = os.path.dirname(HERE)
RESULTS = os.path.join(EVAL, "results")
BENCH_5 = os.path.join(RESULTS, "codeswitch_bench_5model.json")
BENCH_4 = os.path.join(RESULTS, "codeswitch_bench.json")
REPRO = os.path.join(RESULTS, "incumbent_repro.json")
CANDIDATES = os.path.join(EVAL, "candidates.csv")
RECORDINGS = os.path.expanduser(
    "~/Library/Application Support/com.anand.astro/recordings"
)

# Imported, not re-derived: E1's own shortlist logic decides the 27 clips.
sys.path.insert(0, os.path.join(EVAL, "e1"))
import make_worksheet  # noqa: E402

MODEL_LABELS = make_worksheet.MODEL_LABELS
MODEL_SHORT = {
    "gemma-e4b-4bit": "gemma-e4b-4bit",
    "qwen3-asr": "qwen3-asr-1.7b",
    "qwen3-asr-0.6b": "qwen3-asr-0.6b",
    "mlx-whisper": "whisper-lg-v3-turbo",
    "parakeet": "parakeet-tdt-0.6b-v3",
}
MODEL_NOTE = {
    "gemma-e4b-4bit": "The incumbent — the backend Astro ships today, and the "
                      "model that wrote every hypothesis in history.db. "
                      "Unpublished local 4-bit quantization; this row is not "
                      "externally reproducible.",
    "qwen3-asr": "Public checkpoint, 8-bit. Commits to Devanagari; has no "
                 "Roman-Hindi mode.",
    "qwen3-asr-0.6b": "Public checkpoint, 8-bit. Fastest of the models that "
                      "transcribe this speaker's Hindi.",
    "mlx-whisper": "Public checkpoint. Near coin-flip between Devanagari and "
                   "Roman for the same speaker in the same session.",
    "parakeet": "Public checkpoint. Its perfect orthography scores are an "
                "artifact: it emitted zero Devanagari and nothing at all on "
                "7 clips. Ranked out, not first.",
}

# ---------------------------------------------------------------------------
# script detection — descriptive only


SCRIPT_RANGES = [
    ("Devanagari", 0x0900, 0x097F),
    ("Gujarati", 0x0A80, 0x0AFF),
    ("Bengali", 0x0980, 0x09FF),
    ("Gurmukhi", 0x0A00, 0x0A7F),
    ("Tamil", 0x0B80, 0x0BFF),
    ("Telugu", 0x0C00, 0x0C7F),
    ("Arabic", 0x0600, 0x06FF),
    ("Arabic", 0x0750, 0x077F),
    ("Cyrillic", 0x0400, 0x04FF),
    ("Thai", 0x0E00, 0x0E7F),
    ("Hangul", 0xAC00, 0xD7AF),
    ("Kana", 0x3040, 0x30FF),
    ("Han", 0x4E00, 0x9FFF),
    ("Han", 0x3400, 0x4DBF),
]

# Scripts the corpus is actually spoken in. Anything else is off-script, which
# codeswitch_bench.md §1 calls "an unambiguous error identifiable without any
# reference" — the one error class visible with no ground truth.
IN_CORPUS_SCRIPTS = {"Latin", "Devanagari", "Gujarati"}


def scripts_of(text):
    """Return the ordered set of scripts present in `text`."""
    found = []
    for ch in text or "":
        if not ch.strip() or unicodedata.category(ch)[0] in "PNZ":
            continue
        cp = ord(ch)
        name = None
        if ("a" <= ch.lower() <= "z") or (0x00C0 <= cp <= 0x024F):
            name = "Latin"
        else:
            for label, lo, hi in SCRIPT_RANGES:
                if lo <= cp <= hi:
                    name = label
                    break
        if name and name not in found:
            found.append(name)
    return found


# ---------------------------------------------------------------------------
# other tracks — VLM grounding, TTS, memory budget, lily, CUA-brain selection.
#
# These are not JSON-published like the ASR track: they live as prose in
# docs/*.md. The headline figures below are transcribed verbatim from those
# docs (never recomputed, never re-measured) with an explicit citation, the
# same convention MODEL_NOTE above already uses for hand-authored summaries.
# If a number here and the raw file it cites ever disagree, the doc wins and
# the raw file is linked so a reader can check for themselves.

TRACKS = [
    {
        "id": "vlm-lfm",
        "track": "VLM grounding",
        "title": "LFM2.5-VL-3B on real macOS screenshots",
        "status": "warn",
        "verdict": "32% in-box overall; 0/14 (0%) on small targets (menu-bar/"
                   "toolbar/window-control scale). Not click-worthy as a "
                   "general-purpose clicker.",
        "source_doc": "docs/LFM-GROUNDING-REAL.md",
        "source_raw": None,
        "metrics": [
            {"label": "single_target in-box", "value": "11/34 (32%)"},
            {"label": "element_list in-box", "value": "10/34 (29%)"},
            {"label": "small targets (≤24px)", "value": "0/14 (0%)"},
            {"label": "large targets", "value": "21/54 (39%)"},
            {"label": "Retina scale check", "value": "ratio 1.999 mean, "
             "n=68 — coordinate chain clean, no scale bug"},
        ],
    },
    {
        "id": "vlm-gemma",
        "track": "VLM grounding",
        "title": "Gemma 4 12B (unified) on the same corpus",
        "status": "no-go",
        "verdict": "NO-GO. Worse than LFM on every cut except a tied 0% on "
                   "small targets. T-071 ruled out an axis-swap confound as "
                   "the explanation — the NO-GO stands.",
        "source_doc": "docs/GEMMA-VLM-EVAL.md",
        "source_raw": "eval/results/raw/gemma-4-12b-grounding.jsonl",
        "metrics": [
            {"label": "single_target in-box", "value": "2/34 (6%) vs LFM 32%"},
            {"label": "element_list in-box", "value": "4/34 (12%) vs LFM 29%"},
            {"label": "small targets (≤24px)", "value": "0/14 (0%) — "
             "identical to LFM"},
            {"label": "large targets", "value": "6/54 (11%) vs LFM 39%"},
            {"label": "axis-swap confound (T-071)", "value": "ruled out — "
             "NO-GO stands"},
        ],
    },
    {
        "id": "tts",
        "track": "TTS",
        "title": "TTS bake-off + Hinglish code-switch pass",
        "status": "research",
        "verdict": "Research only — no model downloaded, no audio "
                   "synthesized, no benchmark run. Current pick: Chatterbox "
                   "Multilingual + community Indic LoRA + segment-and-"
                   "concatenate, gated on a still-unrun spike.",
        "source_doc": "docs/TTS-BAKEOFF.md, docs/TTS-HINGLISH.md",
        "source_raw": None,
        "metrics": [
            {"label": "engines compared", "value": "6 (Chatterbox, "
             "Kokoro-82M, Supertonic 3, Chatterbox+LoRA, XTTS-v2, IndicF5)"},
            {"label": "native mid-utterance code-switch", "value":
             "0 of 6 engines — none supported, segment-and-concatenate "
             "required regardless of pick"},
            {"label": "status", "value": "conditional pick, gated on unrun "
             "spike"},
        ],
    },
    {
        "id": "memory-budget",
        "track": "Memory / budget",
        "title": "Tier A (M5 Pro 48GB) vs Tier B (M4 16GB)",
        "status": "warn",
        "verdict": "Architecture card, not a benchmark — nothing measured "
                   "here. Tier B (16GB): brain + ASR + KV cache alone is "
                   "~13.5–15.5GB, before macOS's own floor or TTS. "
                   "“Tight — no margin. Not recommended.”",
        "source_doc": "docs/MEMORY-BUDGET.md",
        "source_raw": None,
        "metrics": [
            {"label": "Gemma 4 12B, 4-bit, resident", "value":
             "6.3 GB (measured)"},
            {"label": "LFM2.5-VL-3B, 4-bit, resident", "value":
             "2.2 GB (measured)"},
            {"label": "Astro ASR, resident", "value": "5.18 GB"},
            {"label": "Tier B (16GB) headroom", "value":
             "tight — not recommended"},
        ],
    },
    {
        "id": "lily",
        "track": "Other",
        "title": "lily inference server (Qwen3.6-35B-A3B)",
        "status": "blocked",
        "verdict": "Blocked, full stop. Requires Apple GPU family 10+ "
                   "(M5 and newer); the target M4 MacBook is family 9. Will "
                   "not run on our target hardware.",
        "source_doc": "docs/LILY-EVAL.md",
        "source_raw": None,
        "metrics": [
            {"label": "hardware gate", "value":
             "Apple GPU family 10+ required; M4 = family 9"},
        ],
    },
    {
        "id": "cua-brain",
        "track": "Other",
        "title": "CUA-brain model selection",
        "status": "info",
        "verdict": "Gemma 4 12B (unified) picked as the CUA-driver brain — "
                   "the largest Gemma-4 tier already resident locally at "
                   "zero extra download, with a native 256K context that "
                   "clears the ~59K-token worst-case turn.",
        "source_doc": "docs/CUA-BRAIN.md",
        "source_raw": None,
        "metrics": [
            {"label": "pick", "value": "Gemma 4 12B unified, MLX 4-bit"},
            {"label": "resident", "value": "6.3 GB (measured)"},
            {"label": "max context", "value": "256K (262,144) native"},
        ],
    },
]

STATUS_LABEL = {
    "no-go": "NO-GO", "blocked": "BLOCKED", "warn": "CAUTION",
    "research": "RESEARCH ONLY", "info": "INFO", "go": "GO",
}


def load_json(path):
    with open(path, encoding="utf-8") as fh:
        return json.load(fh)


def load_candidates():
    with open(CANDIDATES, encoding="utf-8", newline="") as fh:
        return {r["utt_id"]: r for r in csv.DictReader(fh)}


def build_data():
    bench5 = load_json(BENCH_5)
    bench4 = load_json(BENCH_4)
    repro = load_json(REPRO)
    cands = load_candidates()

    clips27, top20_ids, extra_ids = make_worksheet.load_shortlist(BENCH_5)
    set27 = {c["utt_id"] for c in clips27}
    top20 = set(top20_ids)

    # per-clip latency, straight out of the published raw jsonl
    latency = {}
    for adapter in MODEL_SHORT:
        p = os.path.join(RESULTS, "raw", adapter + ".jsonl")
        if not os.path.exists(p):
            continue
        with open(p, encoding="utf-8") as fh:
            for line in fh:
                line = line.strip()
                if not line:
                    continue
                r = json.loads(line)
                latency.setdefault(r["utt_id"], {})[adapter] = (
                    round(r["latency_ms"]) if r.get("latency_ms") else None
                )

    models = []
    for m in bench5["models"]:
        a = m["adapter"]
        css = m["corpus_script_split"]
        models.append({
            "adapter": a,
            "short": MODEL_SHORT.get(a, a),
            "label": MODEL_LABELS.get(a, a),
            "note": MODEL_NOTE.get(a, ""),
            "provider": m["provider"],
            "n": m["n"], "n_ok": m["n_ok"], "n_empty": m["n_empty"],
            "load_s": m["load_s"],
            "peak_rss_mb": m["peak_rss_mb"],
            "p50": m["latency_p50_ms"], "p95": m["latency_p95_ms"],
            "rtfx": m["rtfx_median"],
            "script_consistency_rate": m["script_consistency_rate"],
            "n_mixed_script_words": m["n_mixed_script_words"],
            "lexeme_stability_rate": m["lexeme_stability_rate"],
            "n_lexemes_scored": m["n_lexemes_scored"],
            "n_cross_script_unstable": m["n_cross_script_unstable"],
            "n_same_script_unstable": m["n_same_script_unstable"],
            "cross_script_lexemes": m["unstable_breakdown"]["cross_script"],
            "same_script_lexemes": m["unstable_breakdown"]["same_script"],
            "policy_purity": css["policy_purity"],
            "off_script_rate": css["off_script_rate"],
            "no_output_rate": css["no_output_rate"],
            "native_policy_utts": css["native_policy_utts"],
            "roman_policy_utts": css["roman_policy_utts"],
            "is_incumbent": a == "gemma-e4b-4bit",
            "artifact": a == "parakeet",
        })

    file_names = make_worksheet.load_file_names(CANDIDATES)
    clips = []
    for r in bench5["disagreement"]:
        uid = r["utt_id"]
        row = cands.get(uid, {})
        fname = file_names.get(uid, "")
        hyps = []
        for a in ("gemma-e4b-4bit", "qwen3-asr", "qwen3-asr-0.6b",
                  "mlx-whisper", "parakeet"):
            text = r["hypotheses"].get(a, "")
            scr = scripts_of(text)
            hyps.append({
                "adapter": a,
                "short": MODEL_SHORT[a],
                "text": text,
                "scripts": scr,
                "off_script": bool(scr) and not set(scr) & IN_CORPUS_SCRIPTS,
                "empty": not (text or "").strip(),
                "latency_ms": latency.get(uid, {}).get(a),
            })
        clips.append({
            "utt_id": uid,
            "rank": r["rank"],
            "duration_s": r["duration_s"],
            "tags": [t for t in (r["tags"] or "").split("|") if t],
            "mean_div": r["mean_pairwise_divergence"],
            "max_div": r["max_pairwise_divergence"],
            "n_empty": r["n_empty_outputs"],
            "n_scripts": len({s for h in hyps for s in h["scripts"]}),
            "n_off_script": sum(1 for h in hyps if h["off_script"]),
            "hyps": hyps,
            "wav": os.path.join(RECORDINGS, fname) if fname else "",
            "wav_name": fname,
            "day": row.get("day", ""),
            "why": row.get("why", ""),
            "in_e1": uid in set27,
            "e1_group": ("top20" if uid in top20
                         else ("extra" if uid in set27 else "")),
        })
    clips.sort(key=lambda c: (-c["mean_div"], c["utt_id"]))

    div5 = [c["mean_div"] for c in clips]
    div4 = [r["mean_pairwise_divergence"] for r in bench4["disagreement"]]

    tracks = []
    for t in TRACKS:
        t = dict(t)
        t["status_label"] = STATUS_LABEL.get(t["status"], t["status"].upper())
        tracks.append(t)

    return {
        "generated": datetime.date.today().isoformat(),
        "meta": {
            "n_clips": bench5["n_clips"],
            "total_audio_s": bench5["total_audio_s"],
            "tier": bench5["tier"],
            "n_models": len(models),
            "recordings_dir": RECORDINGS,
        },
        "models": models,
        "clips": clips,
        "tracks": tracks,
        "divergence": {
            "mean_5": round(sum(div5) / len(div5), 3),
            "median_5": round(statistics.median(div5), 3),
            "n_ge_080_5": sum(1 for x in div5 if x >= 0.80),
            "n_ge_080_4": sum(1 for x in div4 if x >= 0.80),
            "n_at_100_5": sum(1 for x in div5 if x >= 1.0),
            "histogram": _hist(div5),
        },
        "e1": {
            "ids": [c["utt_id"] for c in clips27],
            "top20": top20_ids,
            "extras": extra_ids,
            "n": len(clips27),
            "total_s": round(sum(c["duration_s"] for c in clips27), 1),
        },
        "repro": {
            "raw_match_rate": repro["raw_match_rate"],
            "norm_match_rate": repro["norm_match_rate"],
            "n_raw_match": repro["n_raw_match"],
            "n_norm_match": repro["n_norm_match"],
            "n_clips": repro["n_clips"],
            "divergence_mean": repro["divergence_mean"],
            "n_divergence_ge_0_5": repro["n_divergence_ge_0_5"],
        },
    }


def _hist(values, bins=10):
    out = [0] * bins
    for v in values:
        i = min(bins - 1, int(v * bins))
        out[i] += 1
    return out


# ---------------------------------------------------------------------------

HTML = """<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="referrer" content="no-referrer">
<title>Code-switch benchmark &mdash; 5 models, 76 clips, no ground truth</title>
<link rel="stylesheet" href="app.css">
</head>
<body>
<a class="skip" href="#main">Skip to content</a>

<header class="top">
  <div class="wrap">
    <p class="eyebrow">Astro &middot; reference-free ASR evaluation &middot; Tier A</p>
    <h1>Five models heard the same 76&nbsp;clips.<br>Nobody knows what was said.</h1>
    <p class="lede">
      This corpus has <strong>zero human reference transcripts</strong>. Every number on
      this page measures whether a model is <em>consistent</em> &mdash; with itself, or with
      the other four. None of them measures whether a model was <em>right</em>.
    </p>
    <div class="nogt" role="note">
      <div class="nogt-mark" aria-hidden="true">WER</div>
      <div>
        <p><strong>There is no accuracy ranking on this site, and there cannot be one yet.</strong></p>
        <p>Word error rate needs a reference transcript to subtract the hypothesis from.
        None exists for any of these 76&nbsp;clips. A model can be perfectly self-consistent
        and consistently wrong. If you catch this page implying one model is
        &ldquo;more accurate&rdquo;, that is a bug &mdash; report it.</p>
        <p class="nogt-fix">The fix is 27&nbsp;clips and about an hour of your time &rarr;
        <a href="#" data-goto="e1">the E1 worksheet</a>.</p>
      </div>
    </div>
    <ul class="facts">
      <li><b>__N_CLIPS__</b><span>clips</span></li>
      <li><b>__AUDIO_MIN__</b><span>minutes of audio</span></li>
      <li><b>__N_MODELS__</b><span>models</span></li>
      <li><b>1</b><span>speaker, mic, room</span></li>
      <li><b>0</b><span>reference transcripts</span></li>
    </ul>
  </div>
</header>

<nav class="tabs" aria-label="Views">
  <div class="wrap">
    <button data-tab="models" class="on">ASR model comparison</button>
    <button data-tab="disagree">Disagreement explorer</button>
    <button data-tab="tracks">All tracks</button>
    <button data-tab="harness">Live harness runs</button>
    <button data-tab="e1">The 27-clip set</button>
    <button data-tab="method">What this is</button>
  </div>
</nav>

<main id="main" class="wrap">
  <section id="tab-models" class="tab on"></section>
  <section id="tab-disagree" class="tab"></section>
  <section id="tab-tracks" class="tab"></section>
  <section id="tab-harness" class="tab"></section>
  <section id="tab-e1" class="tab"></section>
  <section id="tab-method" class="tab"></section>
</main>

<footer class="wrap foot">
  <p>Generated <b>__GENERATED__</b> by <code>eval/site/build.py</code> from
     <code>eval/results/codeswitch_bench_5model.json</code>,
     <code>codeswitch_bench.json</code>, <code>incumbent_repro.json</code>,
     <code>eval/candidates.csv</code> and the doc set under <code>docs/</code>.
     Numbers are copied, never recomputed.</p>
  <p>Offline by construction: no network requests, no CDN, no web fonts, no
     analytics, no telemetry, when opened as a plain file. Served via
     <code>serve.py</code>, the page additionally polls its own loopback
     origin for live updates — still nothing leaves this machine. Audio is
     streamed from <code>__RECORDINGS__</code> and is never copied into this
     repo.</p>
</footer>

<script src="data.js"></script>
<script src="app.js"></script>
</body>
</html>
"""


def render_html(data):
    return (HTML
            .replace("__N_CLIPS__", str(data["meta"]["n_clips"]))
            .replace("__AUDIO_MIN__", "%.1f" % (data["meta"]["total_audio_s"] / 60))
            .replace("__N_MODELS__", str(data["meta"]["n_models"]))
            .replace("__GENERATED__", data["generated"])
            .replace("__RECORDINGS__", data["meta"]["recordings_dir"]))


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--check", action="store_true",
                    help="verify the derived 27-clip set matches E1's and exit")
    args = ap.parse_args()

    data = build_data()

    if args.check:
        derived = set(data["e1"]["ids"])
        if derived != make_worksheet.EXPECTED_27:
            print("error: derived E1 set != documented 27-clip set\n"
                  "  unexpected: %s\n  missing:    %s"
                  % (sorted(derived - make_worksheet.EXPECTED_27),
                     sorted(make_worksheet.EXPECTED_27 - derived)),
                  file=sys.stderr)
            return 1
        missing = [c["utt_id"] for c in data["clips"]
                   if c["in_e1"] and not os.path.exists(c["wav"])]
        print("ok: %d clips, %d models, E1 set matches (%d clips, %.1f s)"
              % (len(data["clips"]), len(data["models"]),
                 data["e1"]["n"], data["e1"]["total_s"]))
        print("ok: %d/%d E1 WAVs present on this machine"
              % (data["e1"]["n"] - len(missing), data["e1"]["n"]))
        if missing:
            print("     missing: %s" % ", ".join(missing))
        return 0

    with open(os.path.join(HERE, "data.js"), "w", encoding="utf-8") as fh:
        fh.write("// GENERATED by eval/site/build.py - do not hand-edit.\n")
        fh.write("window.DATA = ")
        json.dump(data, fh, ensure_ascii=False, indent=1)
        fh.write(";\n")
    with open(os.path.join(HERE, "index.html"), "w", encoding="utf-8") as fh:
        fh.write(render_html(data))

    n_wav = sum(1 for c in data["clips"] if c["wav"] and os.path.exists(c["wav"]))
    print("wrote eval/site/data.js  (%d clips, %d models)"
          % (len(data["clips"]), len(data["models"])))
    print("wrote eval/site/index.html")
    print("%d/%d WAVs resolvable at %s"
          % (n_wav, len(data["clips"]), data["meta"]["recordings_dir"]))
    print("\nview it:  python3 eval/site/serve.py")
    return 0


if __name__ == "__main__":
    sys.exit(main())
