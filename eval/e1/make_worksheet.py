#!/usr/bin/env python3
"""Generate the E1 hand-transcription worksheet for the 27-clip disagreement set.

Regenerates `worksheet.md` (and the companion `hypotheses.md`) from files that
are already committed -- `eval/results/codeswitch_bench_5model.json` for the
shortlist and the model outputs, `eval/candidates.csv` for the WAV file names.
Nothing here runs a model, downloads anything, or writes a reference.

    python3 eval/e1/make_worksheet.py                 # blind worksheet (default)
    python3 eval/e1/make_worksheet.py --show-hypotheses

The shortlist is *derived*, not hard-coded, using the rule published in
`eval/results/codeswitch_bench.md` §3 and re-run over 5 models in
`codeswitch_bench_incumbent.md` §4:

    top 20 by mean_pairwise_divergence
  + every clip where any model produced no output
  + every GUJARATI-tagged clip

which reproduces the documented 27 (3 swaps against Creed's 4-model set:
IN U0455/U0554/U0761, OUT U0654/U0673/U0749). `--check` asserts exactly that.
"""

import argparse
import csv
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
EVAL = os.path.dirname(HERE)
REPO = os.path.dirname(EVAL)

BENCH_JSON = os.path.join(EVAL, "results", "codeswitch_bench_5model.json")
CANDIDATES = os.path.join(EVAL, "candidates.csv")
RECORDINGS = os.path.expanduser(
    "~/Library/Application Support/com.anand.astro/recordings"
)

# The 5-model set documented in codeswitch_bench_incumbent.md §4. Used only by
# --check; the generator itself derives the set from the JSON.
EXPECTED_27 = {
    "U0238", "U0239", "U0240", "U0241", "U0242", "U0258", "U0260", "U0261",
    "U0394", "U0443", "U0445", "U0450", "U0455", "U0554", "U0641", "U0642",
    "U0677", "U0680", "U0682", "U0690", "U0737", "U0745", "U0753", "U0761",
    "U0778", "U0799", "U0817",
}

MODEL_LABELS = {
    "gemma-e4b-4bit": "gemma-e4b-4bit (the shipping backend)",
    "qwen3-asr": "qwen3-asr-1.7b",
    "qwen3-asr-0.6b": "qwen3-asr-0.6b",
    "mlx-whisper": "whisper-large-v3-turbo",
    "parakeet": "parakeet-tdt-0.6b-v3",
}


def load_shortlist(bench_json=BENCH_JSON):
    """Return (ordered_clips, top20_ids, extra_ids) for the 27-clip set."""
    with open(bench_json, encoding="utf-8") as fh:
        bench = json.load(fh)
    rows = bench["disagreement"]
    by_div = sorted(
        rows, key=lambda r: (-r["mean_pairwise_divergence"], r["utt_id"])
    )
    top20 = by_div[:20]
    top20_ids = [r["utt_id"] for r in top20]
    extras = sorted(
        (
            r for r in rows
            if r["utt_id"] not in set(top20_ids)
            and (r["n_empty_outputs"] > 0 or "GUJARATI" in (r["tags"] or ""))
        ),
        key=lambda r: r["utt_id"],
    )
    # Recommended order: hardest first, then the clips divergence alone misses.
    return top20 + extras, top20_ids, [r["utt_id"] for r in extras]


def load_file_names(path=CANDIDATES):
    with open(path, encoding="utf-8", newline="") as fh:
        return {r["utt_id"]: r["file_name"] for r in csv.DictReader(fh)}


def _wav_path(file_name):
    return os.path.join(RECORDINGS, file_name) if file_name else ""


def cheatsheet():
    return """\
## Before you type a single line — the normalisation rules

These are `eval/NORMALISATION.md` D1-D11 compressed to one screen. They are the
rules that make pass 1 and pass 2 comparable. **Apply them as you type; do not
"clean up" afterwards.** Anything you decide ad hoc here, you will decide
differently in six weeks, and that difference will look like disagreement with
yourself when it is really just drift.

| rule | what you write |
|---|---|
| **D1 — script** | **Roman letters only.** No Devanagari, no Gujarati script. `मैं` → `main`, `કેમ છો` → `kem cho`. A Devanagari character in a reference is a hard error and `to_evalset.py` will refuse the file. |
| **D5 — numerals** | **Digits.** `three`, `teen`, `३` → `3`. Write the digit even where you said the word. Do *not* compose multi-word numbers: "twenty three" → `20 3`. Leave `do`, `char`, `chah`, `saath` alone — they are words here, not numbers. |
| **D6 — filled pauses** | **Write them verbatim, exactly as said:** `um`, `umm`, `uh`, `uhh`, `uhm`, `hmm`, `mm`, `er`, `ah`, `eh`. The scorer deletes them by default and *counts* them; it cannot count what you did not write. `haan` and `arre` are **not** fillers — write them as the words they are. |
| **D7 — false starts** | **Mark the abandoned fragment inline, verbatim:** `main kal <fs>ja</fs> main aaj ja raha hoon`. Keep the words you actually said inside the tags; do not tidy them away. |
| **D8 — English / tech** | **English spelling, never nativised.** `github`, `api`, `transcribe`, `Northeastern`. Acronyms closed and unpunctuated: `api`, not `A.P.I.` |
| **D9 — spelling variants** | Romanised Hindi has no standard spelling, so pick one and *keep picking it*. Canonical forms used by the scorer's fold table: `nahi`, `hai`, `kya`, `mein`. When in doubt, prefer the shortest common spelling and stay consistent across all 27 clips. |
| **D3 / D4 — case & punctuation** | Don't agonise. Case and punctuation are folded away for WER and reported separately. Type naturally; **never** let punctuation change the words. |
| **D10 — whitespace** | Single spaces, no leading/trailing space. |

**Transcribe what was said, not what was meant.** If you mumbled, write the
mumble. If you said the wrong word, write the wrong word. The whole point of a
human reference is that it records the audio, not your intent.

### The optional `TAGS:` line (D11)

`TAGS:` is one language tag per whitespace token of your reference, from
`{en, hi, gu, neutral}`, space-separated. `<fs>` markers do not count as
tokens. `neutral` is for digits, proper nouns, and genuinely shared words.

Tags are **data, never inference** — `score.py` refuses `--publish` on
heuristically-tagged runs. You can leave `TAGS:` blank on the first pass and
fill it later; `to_evalset.py` will emit the record without tags and tell you
which clips still need them. Per-language WER and switch-point accuracy are
unavailable until they are filled; overall WER/CER is not.
"""


def clip_section(row, idx, n_total, file_names, cum_s, total_s, show_hyp, models):
    utt = row["utt_id"]
    dur = row["duration_s"]
    fname = file_names.get(utt, "")
    wav = _wav_path(fname)
    done_pct = 100.0 * cum_s / total_s if total_s else 0.0
    out = []
    out.append(f"### {idx}/{n_total} — `{utt}`  ({dur:.1f} s)")
    out.append("")
    out.append(
        f"- corpus tags: `{row['tags'] or '-'}`  ·  "
        f"model disagreement: {row['mean_pairwise_divergence']:.3f}"
        + (f"  ·  **{row['n_empty_outputs']} model(s) produced no output**"
           if row["n_empty_outputs"] else "")
    )
    out.append(f"- audio: `{wav}`")
    out.append(f"- play: `afplay \"{wav}\"`")
    out.append(
        f"- progress after this clip: {cum_s:.1f} / {total_s:.1f} s "
        f"({done_pct:.0f} %), {n_total - idx} clips left"
    )
    out.append("")
    out.append("```")
    out.append(f"UTT: {utt}")
    out.append("REFERENCE: ")
    out.append("TAGS: ")
    out.append("```")
    out.append("")
    if show_hyp:
        out.append("<details><summary>machine hypotheses — "
                   "OPEN ONLY AFTER YOU HAVE WRITTEN THE REFERENCE ABOVE"
                   "</summary>")
        out.append("")
        out.append("> These are **model outputs, not suggestions and not answers.** "
                   "No reference exists for this clip; every line below may be "
                   "wrong in the same way.")
        out.append("")
        out.append("| model | hypothesis (NOT a reference) |")
        out.append("|---|---|")
        for m in models:
            h = (row["hypotheses"].get(m) or "").replace("|", "\\|").strip()
            out.append(f"| {MODEL_LABELS.get(m, m)} | {h or '_(no output)_'} |")
        out.append("")
        out.append("</details>")
    else:
        out.append(
            f"_Machine hypotheses for this clip are in `hypotheses.md` "
            f"([`{utt}`](hypotheses.md#{utt.lower()})). "
            f"**Do not open it until the line above is filled in.**_"
        )
    out.append("")
    return "\n".join(out)


def build_worksheet(clips, top20_ids, file_names, models, show_hyp):
    total_s = sum(c["duration_s"] for c in clips)
    n = len(clips)
    L = []
    L.append("# E1 — hand-transcription worksheet, 27-clip disagreement set")
    L.append("")
    L.append("**GENERATED FILE — but you are meant to edit it.** Regenerate the "
             "scaffolding with `python3 eval/e1/make_worksheet.py`; that "
             "overwrites this file, so copy it to `worksheet.pass1.md` before "
             "you start typing (see `README.md`).")
    L.append("")
    L.append(f"**{n} clips · {total_s:.1f} s of audio ({total_s/60:.1f} min) · "
             f"one sitting.** Typing time is the cost, not listening time; "
             f"budget roughly an hour.")
    L.append("")
    L.append("Set derived from `eval/results/codeswitch_bench_5model.json` by the "
             "rule in `codeswitch_bench.md` §3 / `codeswitch_bench_incumbent.md` "
             "§4: top 20 by model disagreement, plus every clip where a model "
             "produced nothing, plus every Gujarati-tagged clip. "
             "**Model disagreement is not WER** — it is a triage signal for where "
             "your hour buys the most information.")
    L.append("")
    L.append("Order is hardest-first: clips 1-20 are the divergence top-20, "
             "21-27 are the ones divergence alone would miss.")
    L.append("")
    L.append("---")
    L.append("")
    L.append(cheatsheet())
    L.append("")
    L.append("## How to use this file")
    L.append("")
    L.append("1. Play the clip: copy the `afplay` line into a terminal.")
    L.append("2. Type what you hear on the `REFERENCE:` line inside the fenced "
             "block, applying the rules above.")
    L.append("3. Optionally fill `TAGS:`. Leave it blank if you want to do a "
             "tagging pass later.")
    L.append("4. **Do not look at the machine hypotheses until your line is "
             "written.** They are there to explain a disagreement afterwards, "
             "not to help you hear.")
    L.append("5. When all 27 are filled: "
             "`python3 eval/e1/to_evalset.py --worksheet eval/e1/worksheet.pass1.md "
             "--out eval/e1/e1_pass1.jsonl`")
    L.append("")
    L.append("Only the fenced `UTT:` / `REFERENCE:` / `TAGS:` blocks are parsed. "
             "Everything else in this file is prose you can scribble on freely.")
    L.append("")
    L.append("---")
    L.append("")
    L.append("## Progress tally")
    L.append("")
    L.append("| # | utt_id | dur s | cumulative s | % of audio |")
    L.append("|---|---|---|---|---|")
    cum = 0.0
    for i, c in enumerate(clips, 1):
        cum += c["duration_s"]
        L.append(f"| {i} | `{c['utt_id']}` | {c['duration_s']:.1f} | "
                 f"{cum:.1f} | {100.0*cum/total_s:.0f} % |")
    L.append("")
    L.append("---")
    L.append("")
    L.append("## The clips")
    L.append("")
    cum = 0.0
    for i, c in enumerate(clips, 1):
        if i == 21:
            L.append("---")
            L.append("")
            L.append("### Clips 21-27 — low disagreement, still need a reference")
            L.append("")
            L.append("Most of these are clips where one model returned **nothing** "
                     "while the others agreed. Agreement between models that may "
                     "share an error is not evidence; only a human reference tells "
                     "real agreement from shared error. The rest are the remaining "
                     "Gujarati-tagged clips.")
            L.append("")
        cum += c["duration_s"]
        L.append(clip_section(c, i, len(clips), file_names, cum, total_s,
                              show_hyp, models))
    return "\n".join(L) + "\n"


def build_hypotheses(clips, file_names, models):
    L = []
    L.append("# E1 — machine hypotheses for the 27 clips")
    L.append("")
    L.append("**READ THIS AFTER YOU HAVE TRANSCRIBED, NOT BEFORE.**")
    L.append("")
    L.append("Every line in this file is a **model output**. None of them is a "
             "reference, none of them has been checked against the audio by "
             "anyone, and on these 27 clips in particular the models disagree "
             "with each other more than anywhere else in the corpus — that is "
             "*why* they were selected. Reading them before you transcribe "
             "anchors you toward whatever the models said and quietly turns the "
             "eval set into a measurement of the models' own agreement.")
    L.append("")
    L.append("They are kept because they are genuinely useful **afterwards**: "
             "when your reference disagrees with all five, that is worth a "
             "second listen, and when it disagrees with one, that is the "
             "finding.")
    L.append("")
    for c in clips:
        utt = c["utt_id"]
        L.append(f"## {utt}")
        L.append("")
        L.append(f"{c['duration_s']:.1f} s · tags `{c['tags'] or '-'}` · "
                 f"disagreement {c['mean_pairwise_divergence']:.3f}")
        L.append("")
        L.append("| model | hypothesis (NOT a reference) |")
        L.append("|---|---|")
        for m in models:
            h = (c["hypotheses"].get(m) or "").replace("|", "\\|").strip()
            L.append(f"| {MODEL_LABELS.get(m, m)} | {h or '_(no output)_'} |")
        L.append("")
    return "\n".join(L) + "\n"


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__,
                                formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--bench-json", default=BENCH_JSON)
    p.add_argument("--candidates", default=CANDIDATES)
    p.add_argument("--out-dir", default=HERE)
    p.add_argument("--show-hypotheses", action="store_true",
                   help="inline the model outputs in the worksheet behind a "
                        "<details> fold instead of the default separate file")
    p.add_argument("--check", action="store_true",
                   help="assert the derived set is the documented 27 and exit")
    args = p.parse_args(argv)

    clips, top20_ids, extras = load_shortlist(args.bench_json)
    derived = {c["utt_id"] for c in clips}
    if derived != EXPECTED_27:
        print(f"error: derived set != documented 27-clip set\n"
              f"  unexpected: {sorted(derived - EXPECTED_27)}\n"
              f"  missing:    {sorted(EXPECTED_27 - derived)}", file=sys.stderr)
        return 1
    if args.check:
        print(f"ok: 27 clips, {sum(c['duration_s'] for c in clips):.1f} s, "
              f"matches codeswitch_bench_incumbent.md §4")
        return 0

    file_names = load_file_names(args.candidates)
    missing = [c["utt_id"] for c in clips if c["utt_id"] not in file_names]
    if missing:
        print(f"error: no file_name in candidates.csv for {missing}", file=sys.stderr)
        return 1
    models = sorted(clips[0]["hypotheses"].keys())

    os.makedirs(args.out_dir, exist_ok=True)
    ws = os.path.join(args.out_dir, "worksheet.md")
    with open(ws, "w", encoding="utf-8") as fh:
        fh.write(build_worksheet(clips, top20_ids, file_names, models,
                                 args.show_hypotheses))
    print(f"wrote {ws}  ({len(clips)} clips, "
          f"{sum(c['duration_s'] for c in clips):.1f} s)")
    if not args.show_hypotheses:
        hp = os.path.join(args.out_dir, "hypotheses.md")
        with open(hp, "w", encoding="utf-8") as fh:
            fh.write(build_hypotheses(clips, file_names, models))
        print(f"wrote {hp}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
