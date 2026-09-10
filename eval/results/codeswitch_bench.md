# Reference-free code-switching comparison — 4 local ASR models, Tier A

> **See also (T-023, added later, does not change anything below):**
> `eval/results/codeswitch_bench_incumbent.md` adds a 5th model —
> `gemma-e4b-4bit`, the backend actually shipping in Astro — over these same 76
> clips, and reports whether a fresh run reproduces the stored `history.db`
> hypotheses. **No conclusion, number or caveat in this document was edited.**

**n = 76 clips, 398.1 s (6.6 min) of audio, ONE speaker, ONE microphone, ONE room.**
Every number below is that n and that speaker. Nothing here generalises to another
voice, another mic, or another acoustic environment, and no number here is an
accuracy figure.

Run: 2026-09-01, on-device, all weights from `~/.cache/huggingface/hub` (nothing
downloaded). Reproduce with:

```bash
python eval/codeswitch_bench.py --python /path/to/env/with/mlx
```

Raw per-clip output: `eval/results/raw/{adapter}.jsonl`. Full machine-readable
report incl. every hypothesis: `eval/results/codeswitch_bench.json`.

---

## 0. What this is, and the one thing it is not

**There are no reference transcripts for this corpus** (`eval/corpus_triage.md` §1:
631 clips, 0 references — the E1 hand-transcription gate is still the user's own
outstanding job). So:

> **No WER or CER appears anywhere in this document, in `eval/codeswitch_bench.py`,
> or in the raw JSONL. There is nothing to compute it against.** Scoring the
> shipping ASR's own hypothesis as if it were a reference would produce a number
> that measures nothing and reads like accuracy. That is the failure mode this
> whole harness is built to avoid.

What _is_ measurable without ground truth is whether a model is **internally
coherent about orthography**, how **fast** it is, how much **memory** it costs,
and how far the models are from **each other**. Those are the four things below.

Metrics `script_consistency_rate` and `lexeme_stability` are wispr-local's
`benchmark/bench/script_metrics.py`, imported and run unmodified. Cross-model
comparison folds Devanagari to Roman with Phyllis's shipped `eval/score.py`
(`normalise`/`align`, NORMALISATION.md D1/D2) so orthography is not miscounted as
disagreement. `corpus_script_split`, `off_script_rate` and
`pairwise_token_divergence` are derived here and are labelled as such.

---

## 1. The ranking

Sorted by cross-script lexeme instability, then policy purity — the two numbers
that actually discriminate on this corpus.

| #     | model                      | script_consist. | lexeme_stab. | cross-script unstable | policy purity | off-script | no output | load s  | p50 ms  | p95 ms   | rtfx     | peak RSS MB |
| ----- | -------------------------- | --------------- | ------------ | --------------------- | ------------- | ---------- | --------- | ------- | ------- | -------- | -------- | ----------- |
| **1** | **qwen3-asr-1.7b** (8-bit) | 1.000           | 0.913        | **4 / 150**           | **0.920**     | 1.3 %      | 0 %       | 2.5     | 434     | 1220     | 9.2      | 3117        |
| 2     | qwen3-asr-0.6b (8-bit)     | 1.000           | 0.919        | 9 / 148               | 0.875         | 5.3 %      | 0 %       | 2.5     | **241** | **518**  | 17.9     | 1652        |
| 3     | whisper-large-v3-turbo     | 1.000           | 0.893        | 12 / 140              | **0.529**     | **10.5 %** | 0 %       | 1.3     | 419     | **1805** | 8.9      | 1930        |
| —     | parakeet-tdt-0.6b-v3       | 1.000\*         | 1.000\*      | 0 / 92\*              | 1.000\*       | 0 %        | **9.2 %** | **0.9** | **106** | **188**  | **38.3** | **1106**    |

\* **Parakeet's perfect orthography scores are an artifact and must not be quoted
as a win.** parakeet-tdt-0.6b-v3 emitted Latin script on 69/76 clips and Devanagari
on **zero**. It cannot be script-inconsistent because it has no Indic script to be
inconsistent _with_; it Anglicises Hindi/Gujarati speech into English-looking
strings (`Kem chho chho` → `Kim Choson`; `Hai kaka shukro cho kem cho majama` →
`Haikaga sugaros or chems or majama`) and returned **nothing at all** on 7 clips.
It is ranked out, not first. This is exactly the case a reference-free metric can
be gamed by, so it is flagged rather than hidden.

**Most script-consistent model on real code-switched audio: qwen3-asr-1.7b.** It is
the only model that picked one orthographic policy (Devanagari, 69/75 utterances)
and largely held it, and it has 3× fewer cross-script lexeme flips than Whisper.

Latency note against the <400 ms dictation budget: on a p50 basis only parakeet
(106 ms) and qwen-0.6b (241 ms) fit. qwen-1.7b at p50 434 ms / p95 1220 ms does
**not**, and Whisper's p95 of 1805 ms is the worst tail in the set. These are
batch-file latencies on 16 kHz WAVs, not the end-to-end dictation path.

### Definitions

- **script_consistency_rate** (wispr `script_metrics`) — fraction of utterances
  using ≤1 Indic script with no single word mixing Latin and Indic (the `Kम`
  defect). **It is 1.000 for all four models and 0 mixed-script words were found
  in 304 hypotheses.** That is a real negative result: the intra-word defect from
  the research plan does not occur anywhere in this corpus, so this metric is
  saturated and cannot rank these models. Reporting it as a four-way tie is the
  honest outcome, not a bug.
- **lexeme_stability_rate** (wispr `script_metrics`) — fraction of lexemes rendered
  exactly one way across all 76 clips. Lexemes are identified by folding each
  surface form through `eval/score.py`, restricted to lexemes seen ≥2 times.
- **cross-script unstable** — the subset of unstable lexemes whose surface forms
  differ _in script_ (`to`/`तो`, `file`/`फाइल`). This is the `ढंग`/`dhang` defect
  verbatim and is the only part of `lexeme_stability` that is safe to read as
  evidence. The remainder are same-script pairs (`कम`/`काम`, `बट`/`बात`) which are
  often two genuinely different words collapsed by the variant folding, not a
  rendering flip — they need human adjudication and are listed separately in the
  JSON under `unstable_breakdown.same_script`.
- **policy purity** (derived) — share of the majority orthographic policy (native
  vs Roman) across the set. `script_consistency_rate` is per-utterance and is blind
  to a model that is perfect inside each utterance while flipping between them;
  this is the 08:41/08:42 defect measured at corpus scale.
- **off-script rate** (derived) — utterances emitted in a script that is neither
  Latin nor Devanagari/Gujarati. The corpus is Hindi/Gujarati/English only, so
  Thai, Chinese, Japanese or Cyrillic output is an unambiguous error identifiable
  without any reference.
- **rtfx** — audio duration / wall latency, median.

---

## 2. The finding the ranking table understates

Whisper-large-v3-turbo's **policy purity of 0.529** means it is, on this corpus,
**almost exactly a coin flip** between writing Hindi in Devanagari (36 utterances)
and writing it in Roman (32 utterances) — the same speaker, the same session, no
setting changed between them. That is the defect in `script_metrics.py`'s docstring,
reproduced on real audio for the first time. Whisper additionally hallucinated into
a foreign script on **8/76 clips** (Japanese `それではまた`, Russian
`И так, что не укрепление…`, Urdu `تو میری باتیں تو سمجھ سکتا ہے`).

qwen3-asr-0.6b produced Devanagari+Latin mixed output on **36/72** utterances — the
highest intra-utterance mixing in the set. Per the metric that is _legitimate_
code-switching, not a violation, and it is reported here descriptively, not as a
defect.

**Neither Qwen model ever romanised Hindi as a policy** (6/75 and 9/72 Roman
utterances, mostly clips that were genuinely all-English). This corroborates
`code-switch-research-plan.md:165,468` — Qwen3-ASR does not have a Roman-Hindi
mode to select. It was run here with no `language` forcing and no system prompt.

---

## 3. Disagreement shortlist — transcribe these first

`mean_pairwise_divergence` is the mean token edit rate across all 6 model pairs
after D1/D2 normalisation, in [0,1]. **Neither side of any pair is a reference.
This is not WER and cannot be quoted as accuracy for any model.** It is a
triage signal only: where four independently-trained models converge, the audio is
probably easy and a human transcript buys little; where they diverge, one hour of
human transcription buys the most information.

Corpus-wide: mean 0.689, median 0.668, quartiles 0.580 / 0.668 / 0.833.
**26/76 clips are ≥0.80** — on a third of the code-switch tier the four models
essentially do not agree on what was said. Divergence is strongly length-dependent:
mean 0.807 on clips <3 s (n=22) vs 0.617 on clips ≥6 s (n=24).

Top 20 by divergence (full 76-row list in the JSON):

| #   | utt_id  | tier rank | dur s | divergence | empty outs | tags     | shipping-ASR hypothesis (NOT a reference)               |
| --- | ------- | --------- | ----- | ---------- | ---------- | -------- | ------------------------------------------------------- | ------------------------------------------------------- | ------------------------------------------------------- | ---------------- | ------------------------------------------------------- |
| 1   | `U0260` | 72        | 1.7   | 1.000      | 0          | SHORT    | SWITCH                                                  | Jai samnarayan                                          |
| 2   | `U0677` | 75        | 1.8   | 1.000      | 0          | SHORT    | SWITCH                                                  | matra jo tak bhi                                        |
| 3   | `U0680` | 52        | 4.4   | 0.967      | 0          | SWITCH   | iska trending good screen hai isko english ka           |
| 4   | `U0258` | 38        | 2.4   | 0.958      | 0          | SWITCH   | Tu meri baatein toh samajh sakta hai                    |
| 5   | `U0682` | 53        | 2.3   | 0.954      | 0          | SWITCH   | Status dikhunga na rahega toh saath mein                |
| 6   | `U0239` | 9         | 1.2   | 0.944      | 0          | ARTIFACT | GUJARATI                                                | SHORT                                                   | SWITCH                                                  | Kem chho chho    |
| 7   | `U0241` | 70        | 1.6   | 0.944      | 0          | SHORT    | SWITCH                                                  | So jai maa                                              |
| 8   | `U0642` | 29        | 3.4   | 0.938      | 0          | GUJARATI | SWITCH                                                  | Hai kaka shukro cho kem cho majama                      |
| 9   | `U0753` | 76        | 1.9   | 0.933      | 0          | SHORT    | SWITCH                                                  | MLXVLM se chal raha hai                                 |
| 10  | `U0261` | 28        | 3.8   | 0.907      | 0          | GUJARATI | SWITCH                                                  | Saaru kevay aanu paratha jammano ajhe                   |
| 11  | `U0394` | 39        | 9.4   | 0.872      | 0          | SWITCH   | bol kuch kya bolo kuch bhi bolta ja acha tune woh daala |
| 12  | `U0749` | 67        | 2.1   | 0.867      | 0          | SWITCH   | ki main upload kaise karu                               |
| 13  | `U0445` | 5         | 13.3  | 0.856      | 0          | LONG     | NUMBER                                                  | SWITCH                                                  | TECH                                                    | TECH_IN_HI_FRAME | to uske jagah pe aisa custom design karwa sakte hai mod |
| 14  | `U0737` | 56        | 2.9   | 0.854      | 1          | SWITCH   | Toh kya abhi proper upstream mein hai kya?              |
| 15  | `U0673` | 33        | 9.8   | 0.849      | 0          | ARTIFACT | SWITCH                                                  | So abhi tak mere ko summarize karke kya kya push kiya l |
| 16  | `U0690` | 21        | 3.8   | 0.843      | 0          | SWITCH   | TECH                                                    | TECH_IN_HI_FRAME                                        | Maine public bana di repository ko hugging face pe.     |
| 17  | `U0242` | 10        | 4.5   | 0.833      | 0          | GUJARATI | PROPNOUN                                                | SWITCH                                                  | bhai tane Gujarati samaj pada ja to Gujarati mein respo |
| 18  | `U0238` | 31        | 1.9   | 0.833      | 0          | GUJARATI | SHORT                                                   | SWITCH                                                  | Hello, kem cho?                                         |
| 19  | `U0654` | 47        | 2.5   | 0.833      | 0          | SWITCH   | aur woh bahut achcha kaam kar raha hai                  |
| 20  | `U0450` | 66        | 2.4   | 0.833      | 0          | SWITCH   | main janta hoonge matlab                                |

The shortlist is dominated by two clip types, both of which the ranking table
cannot see:

1. **Short Gujarati/Hindi greetings and proper nouns** (`Kem chho chho`,
   `Jai samnarayan`, `So jai maa`, `Hello, kem cho?`). On these, models do not
   disagree about _words_ — they disagree about _which language they heard_, and
   fall out of the corpus entirely. On U0677 (1.8 s) the four outputs were
   Japanese, English, Chinese and Chinese. On U0239 (`Kem chho chho`): `Game
chosen` / `Kim Choson` / `game chơi xong.` / `game结束。`
2. **Genuine Hinglish clauses where one model transcribes and the others
   substitute plausible English** (U0680, U0682). These are the clips where a
   human transcript changes a conclusion.

Recommended human transcription order: **the top 20 above (77.1 s of audio),
then these 7 clips that the divergence ranking alone would miss (30.5 s)** —
`U0240`, `U0443`, `U0641`, `U0745`, `U0778`, `U0799`, `U0817`. Six of them are
clips where parakeet returned nothing while the other three models agreed, so
divergence is low but a reference is still needed to tell real agreement from
shared error; `U0240` and `U0443` are the 2 remaining Gujarati-tagged Tier A
clips. **27 clips, 107.6 s total** — covering all 7 Gujarati-tagged Tier A clips
and every clip where any model produced no output at all.

---

## 4. What these numbers do and do NOT license

**They license you to say:**

- On 76 clips / 398 s from one speaker, the intra-word Latin+Indic mixing defect
  (`Kम`) did not occur once, in any of the four models.
- Whisper-large-v3-turbo flips orthographic policy between utterances at close to
  chance on this speaker's code-switched audio (purity 0.529, n=68 policy-bearing
  utterances) and drops out of the corpus's language set on 8/76 clips.
- qwen3-asr-1.7b is the most orthographically self-consistent of the four here
  (4 cross-script-unstable lexemes of 150; purity 0.920, n=75), and it does so by
  committing to Devanagari — it never offers Roman Hindi.
- parakeet-tdt-0.6b-v3 does not transcribe this speaker's Hindi/Gujarati at all;
  it returns Anglicised strings or nothing.
- Load time, latency p50/p95, rtfx and peak RSS as measured, for 16 kHz WAV files
  on this machine, in this environment, at this batch size.
- The 26 clips at divergence ≥0.80 are where a human transcript is worth the most.

**They do NOT license you to say:**

- **Anything about accuracy, WER, CER, or "which model is best/most correct".**
  No reference transcript exists for a single one of these 76 clips. A model can
  be perfectly self-consistent and consistently wrong; qwen-1.7b's rank-1 finish
  is a coherence result, not a correctness one.
- That a low-divergence clip was transcribed _correctly_. Four models can agree
  and all be wrong — and on the English-only clips (where they agree most) they
  are agreeing on the easy case.
- That divergence is a per-model error rate. It is symmetric and has no reference;
  it says nothing about which member of a diverging pair is closer to the truth.
- Anything about **another speaker, accent, microphone, or room.** One voice, one
  mic, one room, 21 days. This is an n=1 speaker study.
- Anything about Gujarati coverage in general. 7 Gujarati-tagged clips is not a
  sample; also note qwen3-asr's `support_languages` has Hindi but **no Gujarati**
  (`wispr/asr/qwen_backend.py`), so its Gujarati output is out-of-distribution by
  construction.
- That these latencies are the product's dictation latency. They are file-in /
  text-out on pre-recorded WAVs with a warmed model, excluding capture, VAD,
  resampling and paste.
- That prompting or `language=` forcing would not change the picture. Both Qwen
  levers were left at default; `benchmark/bench/qwen_prompt_sweep.py` exists to
  test that and was not run here.

**The single highest-value next action is not another model run.** It is
hand-transcribing the top-20 shortlist in §3. Until references exist, every
comparison of these models on accuracy is unfalsifiable.

---

## 5. Method / provenance

- **Audio**: Tier A = ranks 1–76 of `eval/candidates.csv` (74 `probable_code_switched`
  - 2 `devanagari`), the corpus's entire code-switch yield per `eval/corpus_triage.md` §5.
    All 16 kHz mono 16-bit. WAVs are **copied** from
    `~/Library/Application Support/com.anand.astro/recordings/` into a scratch dir;
    nothing under `com.anand.astro/` is opened for writing. No audio left the machine.
- **Models**: loaded via `wispr.cli.make_adapter` from the read-only wispr-local
  repo, weights from local HF cache with `HF_HUB_OFFLINE=1`. All four loaded; none
  were skipped. The five `.gguf` files under `com.anand.astro/models/` are 0 bytes
  and were ignored.
- **Isolation**: one subprocess per model (`eval/cs_worker.py`), so `peak_rss_mb`
  is that model's alone. Each adapter warms up on 1 s of silence before the timed
  run, so `load_s` and the first latency are not conflated.
- **Reuse**: `script_metrics.py` and `metrics.percentile` are imported from
  wispr-local unmodified. `benchmark/bench/worker.py` is the one piece **not**
  reused: it calls `metrics.wer(item["reference_text"], …)` on every row, and that
  field cannot exist here — see the header of `eval/cs_worker.py`.
  `eval/score.py` and `eval/NORMALISATION.md` were used as shipped and not modified.
