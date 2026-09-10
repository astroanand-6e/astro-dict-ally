# The incumbent, added — 5-model code-switch comparison, Tier A

**This document EXTENDS `eval/results/codeswitch_bench.md` (Creed, T-021). It does
not replace it.** That report's 4-model table, its conclusions and its caveats
stand unchanged and unedited; every method, metric and definition used here is
his, imported not re-derived. Read it first.

**What was missing.** T-021 benchmarked 4 candidate models but not
`gemma-e4b-4bit` — the backend that actually serves Astro today and the model
that produced all 631 hypotheses in `history.db` (`docs/PROVENANCE.md`). Without
it the table could not answer the only question that decides anything: _can any
of these beat what I already have?_ This adds that row.

**n = 76 clips, 398.1 s (6.6 min), ONE speaker, ONE microphone, ONE room, 21 days.**
Every number below carries that n and that speaker. Nothing here generalises to
another voice, mic or room. **No WER or CER appears anywhere in this document or
in any file it produced. There are still zero reference transcripts for this
corpus** (`eval/corpus_triage.md` §1), and the prohibition is still enforced in
code (`eval/cs_worker.py` emits no wer/cer field).

Run: 2026-09-01, on-device, `HF_HUB_OFFLINE=1`, nothing downloaded.

```bash
# 1. the incumbent over the SAME 76 clips, via Creed's unmodified driver
python eval/cs_worker.py --adapter gemma-e4b-4bit --manifest <tier_a.jsonl> \
    --out eval/results/raw/gemma-e4b-4bit.jsonl
# 2. re-aggregate all five, written ALONGSIDE the 4-model report
python eval/codeswitch_bench.py --report-only \
    --models qwen3-asr,qwen3-asr-0.6b,parakeet,mlx-whisper,gemma-e4b-4bit \
    --report-json codeswitch_bench_5model.json
# 3. does a fresh run reproduce the stored corpus?
python eval/incumbent_repro.py
```

| output                                 | file                                        |
| -------------------------------------- | ------------------------------------------- |
| Creed's 4-model report (**untouched**) | `eval/results/codeswitch_bench.json`        |
| this 5-model report                    | `eval/results/codeswitch_bench_5model.json` |
| incumbent per-clip raw                 | `eval/results/raw/gemma-e4b-4bit.jsonl`     |
| reproducibility per-clip               | `eval/results/incumbent_repro.json`         |

### ⚠ The incumbent's number is not externally reproducible

`gemma-e4b-4bit` is **an unpublished local quantization**: a bf16
`gemma-4-e4b-it` with the decoder quantized to 4-bit, built on **2026-07-22** and
living only at `wispr-local/research/decoder-quant/models/e4b-dec4bit` (4.8 GB,
wispr-local commit `ed0d07d`). The adapter names a fallback HF repo
(`astroanand/astro-code-switch-0.5_7.9B`) but **the weights used here were the
local directory, not that repo, and the two have not been shown to be identical.**
No external reader can reproduce this row. The other four models are public
checkpoints from the HF cache and their rows are reproducible; this one is not.
Treat it as a measurement of _the user's own installed system_, which is exactly
what makes it worth having.

---

## 1. The 5-model ranking

Creed's sort order, unchanged: cross-script lexeme instability, then policy purity.

| #     | model                          | script_consist. | lexeme_stab. | cross-script unstable | policy purity | off-script | no output | load s  | p50 ms  | p95 ms   | rtfx     | peak RSS MB |
| ----- | ------------------------------ | --------------- | ------------ | --------------------- | ------------- | ---------- | --------- | ------- | ------- | -------- | -------- | ----------- |
| **1** | **qwen3-asr-1.7b** (8-bit)     | 1.000           | 0.913        | **4 / 150**           | 0.920         | 1.3 %      | 0 %       | 2.5     | 434     | 1220     | 9.2      | 3117        |
| 2     | qwen3-asr-0.6b (8-bit)         | 1.000           | 0.919        | 9 / 148               | 0.875         | 5.3 %      | 0 %       | 2.5     | **241** | 518      | 17.9     | 1652        |
| 3     | whisper-large-v3-turbo         | 1.000           | 0.893        | 12 / 140              | **0.529**     | **10.5 %** | 0 %       | **1.3** | 419     | **1805** | 8.9      | 1930        |
| 4     | **gemma-e4b-4bit** (incumbent) | 1.000           | 0.907        | 13 / 161              | **0.974**     | **0 %**    | **0 %**   | **4.7** | 333     | 751      | 12.2     | **6482**    |
| —     | parakeet-tdt-0.6b-v3           | 1.000\*         | 1.000\*      | 0 / 92\*              | 1.000\*       | 0 %        | **9.2 %** | 0.9     | **106** | **188**  | **38.3** | **1106**    |

\* Parakeet's perfect scores remain the artifact Creed documented (69/76 clips in
Latin, zero Devanagari, nothing at all on 7 clips). It is ranked out, not first.

**Raw rank: 4th of 5. That headline is misleading, and §2 explains why.** The
`13 / 161` is not 13 independent defects — it is **two utterances**. See below.

Reported per the brief, on Creed's metrics, for `gemma-e4b-4bit` (n=76):

- `script_consistency_rate` **1.000**, `n_mixed_script_words` **0**. The intra-word
  `Kम` defect does not occur, consistent with all four other models. Metric still
  saturated; it cannot rank anything on this corpus.
- `lexeme_stability_rate` **0.907** over 161 lexemes scored. **Per Creed's caveat
  this raw rate is not quotable**; only the cross-script subset is evidence.
  `n_same_script_unstable` is **2** (the lowest in the set — the folding-artifact
  bucket is nearly empty here).
- **cross-script unstable: 13 / 161 (8.1 %).** Whisper is 12/140 (8.6 %),
  qwen-1.7b 4/150 (2.7 %). By count gemma is last; by rate it is marginally ahead
  of Whisper. Both readings are within noise at n=76 and neither should be quoted
  as a win.
- `policy_purity` **0.974** — the **highest of any model that actually transcribes
  this speaker's Hindi** (parakeet's 1.000 is the artifact above). 74/76 utterances
  Roman, 2 Devanagari.
- `off_script_rate` **0.0 %** — tied best. It never left the corpus's language set:
  no Japanese, Russian, Chinese or Urdu, unlike Whisper (8/76) and qwen-0.6b (4/76).
- no-output rate **0.0 %**, `n_ok` **76/76**. Only parakeet failed to answer (7 clips).
- `load_s` **4.7** (slowest), `p50` **333 ms**, `p95` **751 ms**, `rtfx` **12.2**,
  `peak_rss_mb` **6482** (by far the largest — 2× qwen-1.7b, 6× parakeet).

**Latency vs the <400 ms dictation budget.** gemma's p50 of 333 ms **fits**, and
its p95 of 751 ms is the second-best tail in the set after parakeet — better than
qwen-1.7b (1220 ms) and less than half of Whisper's (1805 ms). Of the three models
that transcribe Hindi at all, the incumbent has the best tail latency. These are
file-in/text-out latencies on warmed models, not the end-to-end dictation path.

---

## 2. Gemma is a Roman-Hindi model, and its 13 flips are 2 clips

`gemma-e4b-4bit` wrote Roman Hindi on **74/76** clips and Devanagari on **2**:
`U0447` (rank 6) and `U0766` (rank 12). **All 13 of its cross-script-unstable
lexemes are Devanagari forms that appear only in those two utterances** —
verified exhaustively: `to`/`तो`, `ke`/`के`, `main`/`मैं`, `kar`/`कर`, `vo`/`वो`,
`ye`/`ये`, `tha`/`था`, `ne`/`ने`, `is`/`इस`, `aisa`/`ऐसा`, `raha`/`रहा`, `hu`/`हूं`,
`ek`/`एक`. They are the commonest function words in the set, so two Devanagari
utterances are enough to make thirteen of them "unstable" at once.

So the honest statement is: **gemma has the same orthographic-policy-flip defect
Whisper has, at an incidence of 2/76 (2.6 %) instead of Whisper's near-coin-flip
36/68 (purity 0.529).** The `13/161` count and the `0.974` purity are two views of
the same two clips; the count over-weights them because the flip landed on
high-frequency words. Creed's cross-script metric is doing what it was built to
do — it just is not per-clip normalised, and at n=76 that matters.

**This is the answer to "can I beat what I have".** Against the incumbent:

- **qwen3-asr-1.7b** is genuinely more orthographically stable (4 flips vs 13),
  but it commits to **Devanagari** and has no Roman-Hindi mode
  (`code-switch-research-plan.md:165,468`) — so adopting it is not an accuracy
  upgrade, it is a **change of output script**, and the user's installed system
  currently produces Roman. That is a product decision, not a benchmark result.
- **qwen3-asr-0.6b** is faster at p50 (241 vs 333 ms), 4× lighter on RAM
  (1652 vs 6482 MB), and has 9 flips vs 13 — but it off-scripts on 5.3 % of clips
  where gemma never does.
- **whisper-large-v3-turbo** is worse on every orthography metric and has the
  worst latency tail. Not a candidate.
- **parakeet** does not transcribe this speaker's Hindi at all.
- The incumbent's real cost is **memory** (6.5 GB peak, the largest by 2×) and
  **load time** (4.7 s). Its real strengths are **zero off-script output, zero
  no-output, a Roman-Hindi policy held 97.4 % of the time, and a p50 inside the
  dictation budget.**

**None of the above is an accuracy claim.** No reference transcript exists for any
of these 76 clips. A model can be perfectly self-consistent and consistently
wrong, and gemma's coherence result says nothing about whether it heard the words.

---

## 3. Does a fresh run reproduce the stored corpus? — **yes, 97.4 %**

This is the finding the brief asked for explicitly, and it is a _good_ result.

`gemma-e4b-4bit` produced the hypotheses stored in `history.db` for all 76 of
these clips, live, weeks ago. `eval/incumbent_repro.py` re-ran the same weights on
the same WAVs on the same machine and compared. `history.db` was opened
**read-only** (`mode=ro`); nothing under `com.anand.astro/` was written.

| level                                                                            | match rate | n       |
| -------------------------------------------------------------------------------- | ---------- | ------- |
| **byte-identical** (after strip)                                                 | **92.1 %** | 70 / 76 |
| **identical after normalisation** (`eval/score.py` D1/D2, Phyllis's, unmodified) | **97.4 %** | 74 / 76 |
| stored-vs-fresh token divergence = 0                                             | 97.4 %     | 74 / 76 |
| divergence ≥ 0.5                                                                 | **0 %**    | 0 / 76  |

mean divergence **0.002**, median **0.000**.

**All 6 byte-level mismatches, in full** (this is the entire set, not a sample):

| utt_id  | stored → fresh                    | post-norm               |
| ------- | --------------------------------- | ----------------------- |
| `U0791` | inserted `uh`                     | **match**               |
| `U0242` | inserted `Eh` (utterance-initial) | **match**               |
| `U0754` | inserted `uh`                     | **match**               |
| `U0655` | inserted `uh`                     | **match**               |
| `U0394` | `bolo` → `bolu`                   | **differs** (div 0.048) |
| `U0761` | inserted `ha`                     | **differs** (div 0.077) |

**4 of the 6 are pure filler insertions** (`uh`, `Eh`) that Phyllis's
normalisation drops by design, so they are not drift. **Only 2 clips differ
post-normalisation, and both by a single token** — one 1-vowel Hindi verb
inflection (`bolo`/`bolu`) and one filler (`ha`) that the variant map does not
cover. No clip diverged by more than 0.077.

**Conclusion, stated plainly: the stored corpus IS reproducible.** On this machine,
with these weights, `history.db`'s Tier A hypotheses regenerate at 97.4 % after
normalisation and 92.1 % byte-exact, with zero substantive rewrites. The residual
2.6 % is MLX/Metal sampling non-determinism at the single-token level, not corpus
rot. `history.db` is safe to treat as a fixed baseline for these 76 clips, with
the caveat that the _exact bytes_ will wobble on fillers and that this was tested
on one machine, one OS, one MLX version, n=76, one speaker. It was **not** tested
across machines or MLX versions, and the 4-bit weights are unpublished (see the
warning above), so "reproducible" here means _re-runnable by this user_, not
_independently verifiable_.

---

## 4. Does the recommended 27-clip transcription set move? — **it stays 27, with 3 swaps**

Creed's recommendation was **27 clips / 107.6 s**: the top 20 by mean pairwise
divergence, plus 7 that divergence alone would miss (every clip where a model
produced no output, plus the remaining Gujarati-tagged clips). Recomputed with 5
models and 10 model pairs instead of 4 and 6:

- **Set size: still exactly 27.** Membership is **24/27 stable (88.9 %)**.
- **In:** `U0455`, `U0554`, `U0761`. **Out:** `U0654`, `U0673`, `U0749`.
- Top-20 overlap **16/20**; added `U0554`, `U0761`, `U0240`, `U0455`, dropped
  `U0749`, `U0737`, `U0673`, `U0654`.
- **Kendall τ between the 4-model and 5-model clip rankings: 0.784** over all 76
  clips — the ordering is substantially the same signal.
- The 7 no-output clips are **unchanged** (all 7 are parakeet's; gemma produced
  output on every clip), as are the 7 Gujarati-tagged clips.

**So Creed's shortlist survives the addition of a 5th model.** Three of 27 clips
swap at the margin, which is what a 0.03 shift in mean divergence should do; the
transcription plan does not need rewriting, and a human working Creed's list is
not wasting effort. That stability is itself the useful result.

Corpus-wide divergence **falls** when the incumbent is added: mean 0.689 → **0.661**,
median 0.668 → **0.637**, and clips at ≥0.80 drop from **26 → 14**. That is not the
corpus getting easier — it is a fifth model that transcribes this speaker's Hindi
reducing the share of pairs that are simply failing. Consistent with the pair matrix:

| pair                             | mean divergence |
| -------------------------------- | --------------- |
| qwen3-asr-1.7b ↔ qwen3-asr-0.6b | **0.401**       |
| **gemma ↔ qwen3-asr-0.6b**      | **0.476**       |
| **gemma ↔ qwen3-asr-1.7b**      | 0.559           |
| whisper ↔ qwen3-asr-0.6b        | 0.604           |
| whisper ↔ qwen3-asr-1.7b        | 0.627           |
| **gemma ↔ whisper**             | 0.649           |
| **gemma ↔ parakeet**            | 0.792           |
| whisper ↔ parakeet              | 0.804           |
| parakeet ↔ qwen3-asr-0.6b       | 0.800           |
| parakeet ↔ qwen3-asr-1.7b       | 0.895           |

The incumbent's nearest neighbour is **qwen3-asr-0.6b (0.476)**, despite the two
disagreeing about script policy entirely (Roman vs Devanagari) — the normalisation
is folding that away, which is exactly its job. Parakeet is the outlier against
every model, again.

**`mean_pairwise_divergence` is still not WER and still has no reference on either
side.** It ranks clips for human attention. It does not rank models for accuracy.

---

## 5. What changed in the repo

Extension only; nothing of Creed's or Phyllis's was rewritten.

- `eval/codeswitch_bench.py` — **one new optional flag**, `--report-json`
  (default `codeswitch_bench.json`, i.e. every pre-existing invocation writes
  exactly where it always did). Added so the 5-model aggregate could be written
  _alongside_ the merged 4-model report instead of clobbering a file that
  `codeswitch_bench.md` cites by name. No metric, adapter or aggregation logic
  touched — re-running Creed's 4 models through the patched driver reproduces his
  published numbers to the digit.
- `eval/incumbent_repro.py` — **new**, the §3 reproducibility check.
- `eval/results/codeswitch_bench_5model.json`, `eval/results/incumbent_repro.json`,
  `eval/results/raw/gemma-e4b-4bit.{jsonl,summary.json}` — **new**.
- **Unmodified:** `eval/results/codeswitch_bench.md`, `eval/results/codeswitch_bench.json`,
  `eval/cs_worker.py`, `eval/score.py`, `eval/NORMALISATION.md`, everything under
  `wispr-local/` (read-only, imported in place), `src-tauri/`, `src/`, `server/`.
- **Live user data untouched:** WAVs copied out of
  `com.anand.astro/recordings/` into scratch; `history.db` opened `mode=ro`;
  `settings_store.json` never opened. No audio left the machine (HANDOFF §11).

## 6. What this still does not license

Everything in Creed's §4 applies unchanged. Additionally:

- **Nothing about accuracy for the incumbent either.** 97.4 % reproducibility means
  the model is _self-consistent across runs_, not that it heard correctly. The
  stored `history.db` text is the same model's own earlier output; treating it as a
  reference would manufacture exactly the fake WER this harness exists to prevent.
- **No external party can reproduce the gemma row** (unpublished 4-bit weights,
  local directory, wispr-local `ed0d07d`, 2026-07-22).
- **"Can qwen beat gemma" is still unanswerable.** qwen-1.7b is more
  orthographically stable; whether it is more _correct_ requires the references
  that do not exist. Creed's conclusion stands and is now better supported: the
  highest-value next action is not a sixth model, it is hand-transcribing the
  27-clip shortlist in §4 — which this run has just shown is the _right_ 27 clips.
