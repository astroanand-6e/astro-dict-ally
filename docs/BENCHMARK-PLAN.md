# Benchmark plan — what to measure Astro against, and what "near the frontier" can honestly mean

**Written 2026-09-05, T-083.** Research only — no code touched, no benchmark run, no dataset
downloaded. Answers the question "which benchmarks should we try, to get somewhere near the
frontier labs?" honestly, including the answer the human may not want: mostly none of the famous
ones, directly, and here is why plus what to do instead.

Evidence convention, carried from `ASTRO-MARKET-AND-MOAT.md`: **[hard]** = primary source (paper,
official leaderboard, dataset card) with URL/arXiv id and a date; **[soft]** = inference, estimate,
or a number sourced from a secondary aggregator site whose methodology I could not verify;
**unverified** = could not confirm at all, stated as a gap rather than a guess.

A blunt caveat before the tables: several of the numbers below come from SEO-style leaderboard
aggregators (llm-stats.com, benchlm.ai, codesota.com, pricepertoken.com, leaderboard.steel.dev,
datalearner.com) rather than the benchmark's own repo or paper. Some of their reported "current
SOTA" model names (e.g. "Claude Fable 5," "Claude Mythos 5," "GLM-5," "Step-3.5-Flash," "Muse
Glimmer-30B") could not be cross-checked against a primary source in this pass. They are recorded
below **as [soft]**, with the caveat spelled out, because benchmark numbers move weekly and a
plausible-sounding but unverified figure is exactly the failure mode this document's evidence
discipline is designed to catch. Where I found a primary source (arXiv paper, official GitHub repo,
Hugging Face leaderboard, dataset card), it is marked [hard].

---

## 1. Agent / computer-use benchmarks

### 1.1 Applicability filter, stated up front

Astro's hands design (`ASTRO-HARNESS-PLAN.md` §5, `PERCEPTION-DESIGN.md`) is: **macOS**, **AX-tree
first, set-of-mark labels, never raw coordinates**, a validator that rejects any action outside the
candidate set, on-device 4-bit models on Apple Silicon (M5 Pro 48GB / M4 16GB). Every benchmark
below is scored against that shape, not against "is it a famous agent benchmark."

| benchmark                          | what it measures                                                                                                    | current SOTA (who, when)                                                                                                                                                                                                                                                                                                                                                                                                     | on-device/offline?                                                                                                                                                                                                                   | applicable to Astro?                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **OSWorld / OSWorld-Verified**     | 369 real desktop tasks (Ubuntu/Windows primarily), full OS environment, multi-app workflows                         | Reported ~85.0 by a Claude-family model per an Aug 2026 aggregator snapshot [soft, unverified against Anthropic or the official `xlang-ai/OSWorld` leaderboard]; Agent S2 + Claude 3.5/3.7 Sonnet is a documented architecture beating "Claude Computer Use" by 58.1%/29.6% at 15/50 steps [hard, arXiv:2504.00906]                                                                                                          | No — cloud VLM + full Linux/Windows VM sandbox                                                                                                                                                                                       | **Aspirational only.** Wrong OS family (Ubuntu/Windows, not macOS), wrong grounding assumption (pixel/coordinate agents, not AX-tree-first), and every top entry is a frontier cloud model. Do not target; cite only to calibrate how far a 12B on-device model is from this class.                                                                                                                                                                                                        |
| **WebArena / VisualWebArena**      | Browser task success on 5 self-hosted sandboxed sites (shopping, forums, GitLab, maps, CMS)                         | Reported range 71.6%–95.6% across different aggregator trackers in 2026, with explicit disagreement between sources and no single authoritative number found [soft — the spread itself is evidence these secondary trackers are not reconciled with the official `web-arena-x/webarena` leaderboard]; original GPT-4 baseline 14.41% vs human 78.24% [hard, WebArena paper]                                                  | Partially — the sandboxed sites can run locally, but every reported agent is a cloud LLM                                                                                                                                             | **Aspirational, low priority.** Astro is not a browser agent; a Chrome extension read-aloud track exists (`ASTRO-VOICE-TRACKS.md` Track E) but that is TTS/AX, not WebArena-style transactional browsing. Ignore for now.                                                                                                                                                                                                                                                                  |
| **Mind2Web / Online-Mind2Web**     | Real-world web task success on live sites (300 tasks / 136 sites for Online-Mind2Web)                               | Open-source SOTA: Avenir-Web + Gemini 3 Pro, 53.7% [soft, secondary source, could not verify against the benchmark's own repo]; commercial: Yutori Navigator 64.7%, OpenAI Operator 58.3%, Gemini 2.5 Computer Use 57.3% [soft, same caveat]                                                                                                                                                                                 | No — needs live internet + cloud-scale VLM                                                                                                                                                                                           | **Ignore.** Web-only, cloud-only field; no macOS-native or on-device angle.                                                                                                                                                                                                                                                                                                                                                                                                                |
| **ScreenSpot-v2 / ScreenSpot-Pro** | Pure GUI grounding: given an instruction + screenshot, click the right element (professional high-res apps for Pro) | ScreenSpot-Pro: Claude Opus 4.8 leads 25 models at 0.879 [soft, llm-stats.com, unverified against original benchmark authors]; open-weight leader Muse Glimmer-30B at 0.754 [soft, same caveat]. Original UGround-V1-7B result 18.9→31.1 is the one entry with a primary-adjacent source (X post from a benchmark maintainer) [soft — social post, not a paper/leaderboard commit]                                           | **Yes — this is the one directly relevant family.** ScreenSpot-style single-shot bbox grounding is exactly what `server/vlm/grounding_bench.py` already implements, and it is a static image + text task, no live environment needed | **DIRECTLY APPLICABLE, and we already have measured negative results here.** `LFM-GROUNDING-REAL.md`: LFM2.5-VL-3B 32%/29% in-box (single-target/element-list prompts), 0/14 on small (≤24px) targets. `GEMMA-VLM-EVAL.md` + T-071: Gemma 4 12B unified is _worse_ (6%/12%, 0/14 on small, axis-swap confound ruled out). Neither on-device 3–12B model clears "click-worthy." This IS our benchmark family — see §3.                                                                      |
| **AndroidWorld**                   | 116 tasks, 20 real Android apps, agentic mobile control                                                             | Baseline 30.6%; "best agents" cited above 90% by one aggregator, but a harder 2025/2026 successor (MobileWorld) tops out at 51.7% even for the best framework [soft, secondary sources]; a domain expert note found in search explicitly warns "scores swing heavily on the grounding harness... a full 116-task emulator run is expensive enough that reproductions are scarce" [soft but methodologically credible caveat] | Needs an Android emulator + typically a cloud VLM                                                                                                                                                                                    | **Wrong platform, ignore.** Astro is macOS. Cite only as evidence that mobile-GUI grounding is exactly as unsolved as our own screenshot grounding, which corroborates our own negative result rather than contradicting it.                                                                                                                                                                                                                                                               |
| **GAIA**                           | General-assistant reasoning: web browsing, tool use, multi-modality, 450 questions across 3 difficulty levels       | Wide spread depending on scaffold: base-model numbers as low as 33–52% [soft, secondary trackers, mutually inconsistent], vs. scaffolded agents (HAL Generalist + Claude Opus 4, 64.8%) [soft] up to a claimed 91.36% for "Lemon Agent" [soft, single secondary source, could not verify]                                                                                                                                    | No — explicitly requires internet tool use and typically a frontier model                                                                                                                                                            | **Ignore.** Not screen-control, not on-device, not our product surface (Astro is dictation + local screen control, not an open-web research assistant).                                                                                                                                                                                                                                                                                                                                    |
| **tau-bench / tau2-bench**         | Multi-turn tool-calling agent vs. a simulated user, under a policy manual (retail/airline/telecom domains)          | tau-bench: "Step-3.5-Flash" 88.2%; tau2-bench: "GLM-5" 89.7% [both soft, single secondary aggregator, model names unverifiable against the official `sierra-research/tau2-bench` leaderboard in this pass]                                                                                                                                                                                                                   | Runs against simulated environments locally, but every leading agent is a cloud LLM                                                                                                                                                  | **Aspirational, and a reasoning proxy at best.** Relevant _conceptually_ — Astro's future "hands" loop is a bounded tool-call loop with a policy table (`HARNESS-PLAN.md` §5.4) — but tau-bench measures customer-service dialogue policy adherence, not screen grounding. Worth reading Sierra's own design lessons (already captured in `ASTRO-VOICE-TRACKS.md` §3.2: instruction-tolerance buckets, turn-count as a free confusion detector) rather than trying to post a number on it. |
| **SWE-bench Verified**             | Fix real GitHub issues in real repos, patch applies + tests pass                                                    | Claude Opus 5 96%, Claude Mythos 5 95.5%, Claude Fable 5 95% per a Sept 2026 secondary tracker [soft, plausible given Anthropic's public model cadence but unverified against the official `princeton-nlp/SWE-bench` leaderboard in this pass]; benchmark widely reported as near-saturated for frontier models                                                                                                              | No — needs a cloud-scale coding model and full repo context                                                                                                                                                                          | **Not applicable to Astro's product surface at all.** Astro is not a coding agent. Only relevant if the human is separately evaluating Claude Code itself, which this task is not about. Ignore.                                                                                                                                                                                                                                                                                           |

### 1.2 The honest summary of §1

Out of eight agent/computer-use families surveyed, exactly **one** — ScreenSpot-style single-shot
GUI grounding — is directly runnable on Astro's own architecture with no adaptation, and we have
already run it twice (LFM2.5-VL-3B, Gemma 4 12B unified) with two negative results. Everything else
(OSWorld, WebArena, Mind2Web, AndroidWorld, GAIA, tau-bench, SWE-bench) either targets the wrong OS,
requires a live browser/emulator/cloud tool loop, or is scored almost exclusively by frontier cloud
models — publishing a number there would not be a credible claim, it would be a category error. This
matches `PROJECT-SUMMARY.md` §4's own finding #11: "no model evaluated has any mid-utterance
code-switching evidence" and #6: LFM2.5-VL-3B's only real published UI-grounding numbers
(ScreenSpot-v2 78.7/81.2/82.2) come from _its own vendor_, not an independent eval — which is exactly
why our own `grounding_bench.py` run mattered: it is the first independently-measured number against
real macOS screenshots, and it came back much lower than the vendor's ScreenSpot-v2 claim.

---

## 2. Voice / ASR benchmarks

### 2.1 What we can honestly claim, restated from the source docs (do not re-derive)

`ASTRO-MARKET-AND-MOAT.md` §6 (Indic DiarBench, Sarvam + AI4Bharat, Interspeech 2026, arXiv 2607.23808,
CC BY 4.0) [hard]:

| system            | DER  | cpWER | WDER |
| ----------------- | ---- | ----- | ---- |
| Sarvam            | 16.0 | 38.8  | 33.1 |
| AWS Transcribe    | 23.5 | 43.7  | 34.3 |
| ElevenLabs Scribe | 35.0 | 58.3  | 40.7 |
| Azure             | 34.8 | 60.8  | 39.5 |
| Deepgram Nova-3   | 32.0 | 63.2  | 39.3 |
| AssemblyAI        | 40.5 | 88.6  | 43.7 |
| GPT-4o            | 36.2 | 83.1  | 40.4 |
| Gemini 3 Pro      | 74.0 | 58.9  | 33.0 |

108 hours, 1,164 samples, 22 languages, Hindi 10.7h (16.6% overlap), Gujarati 11.1h (7.6% overlap),
average overlap 12.8%. **The crucial caveat, carried forward verbatim: these are diarization +
conversational-multi-speaker numbers. Astro is single-speaker batch ASR with no diarizer.** DER and
cpWER are **not ours to claim.** The honest number is **ASR-only WER on single-speaker segments**,
computed from DiarBench's per-segment boundaries, reported _separately_ from any DER/cpWER table —
never blended, per the source doc's explicit rule. And: **1,164 clips come from 590 recordings, one
recording contributes 21 clips** — group by `recording_id` before averaging, or a handful of
recordings dominate the mean.

### 2.2 Other public ASR/voice benchmarks, applicability-scored

| benchmark                                                                                                                     | what it measures                                                                                              | current numbers                                                                                                                                                                                                                                                                      | applicable to Astro?                                                                                                                                                                                                                                                                                                               |
| ----------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Indic DiarBench**                                                                                                           | conversational multi-speaker Hindi/Gujarati+20 more, overlapped speech, near/far-field/in-the-wild            | Sarvam DER 16.0/cpWER 38.8 table above [hard, restated from moat doc, do not re-derive]                                                                                                                                                                                              | **Directly usable, ASR-only slice.** CC BY 4.0 — training-eligible too, subject to HARD CONSTRAINT: never a diarizer claim without a diarizer. Segment boundaries let us compute single-speaker WER without touching multi-speaker scoring at all.                                                                                 |
| **FLEURS** (Google, 102 languages incl. Hindi/Gujarati)                                                                       | multilingual ASR WER, read-speech, parallel across languages                                                  | "Microsoft's first proprietary STT model claims 3.8% average WER on FLEURS across 25 languages" [soft, secondary source, could not verify against the official FLEURS/Open ASR Leaderboard page]; per-language Hindi/Gujarati FLEURS numbers not found in this pass — **unverified** | **Applicable as a monolingual-read-speech reference point, not a differentiator.** FLEURS is read speech, single language per utterance — it cannot measure code-switching at all, which is our actual product axis. Useful only as a floor/sanity check ("are we competitive on plain Hindi read speech"), never as the headline. |
| **Common Voice** (Mozilla)                                                                                                    | crowd-sourced multilingual read speech, incl. Hindi/Gujarati                                                  | Not benchmarked in this pass — **unverified** current WER leaders                                                                                                                                                                                                                    | Same limitation as FLEURS: monolingual by construction, no code-switch signal. Low priority.                                                                                                                                                                                                                                       |
| **IndicSUPERB** (AAAI 2023)                                                                                                   | speech-processing suite across Indian languages incl. Hindi/Gujarati, ASR is one of several tasks             | "IndicSuperb shows WER of 8.27% for Hindi" reported in one secondary summary [soft, could not verify which model/checkpoint this number belongs to]                                                                                                                                  | Same limitation — monolingual-per-utterance benchmark, useful as a floor check, not a differentiator.                                                                                                                                                                                                                              |
| **Svarah**                                                                                                                    | English ASR evaluated on Indian-accented speakers (117 speakers, 65 locations, 9.6h) [hard, arXiv:2305.15760] | Whisper and other SOTA models show accuracy drops vs. native-English benchmarks [hard, per the paper's own framing]                                                                                                                                                                  | **Not our axis at all — this is accented monolingual English, not code-switching.** Relevant only as prior art on "Indian speech breaks Western-trained ASR," which supports the market thesis but is not a benchmark to enter.                                                                                                    |
| **LAHAJA**                                                                                                                    | multi-accent Hindi ASR robustness benchmark [hard, arXiv:2408.11440]                                          | Not scored in this pass                                                                                                                                                                                                                                                              | Same category as Svarah — accent robustness, not code-switching. Low priority; could be a secondary robustness axis someday, not now.                                                                                                                                                                                              |
| **Voice of India**                                                                                                            | large-scale real-world Indian-language speech recognition benchmark [hard, arXiv:2604.19151, dated 2026]      | Not scored in this pass — too new to have a stable leaderboard                                                                                                                                                                                                                       | **Watch, do not commit to yet.** Worth a follow-up pass once it stabilizes; unclear if it has a code-switch slice.                                                                                                                                                                                                                 |
| **Code-switch-specific sets** (Shunya Labs' open Whisper-medium Hinglish model, AI4Bharat Kathbath/Shrutilipi, ARTPARK Vaani) | Hinglish/code-mixed ASR specifically                                                                          | Referenced in `ASTRO-MARKET-AND-MOAT.md` §4 as Shunya's training data, no independent WER number surfaced there or here                                                                                                                                                              | **Watch as a comparison target**, not a benchmark to enter yet — no publicly reproducible eval harness found for these beyond the model release itself.                                                                                                                                                                            |

### 2.3 Our own measured baseline (restate, do not re-derive)

`ASTRO-HARNESS-PLAN.md` §1 [hard, in-repo, measured]: Gemma E4B ASR, 4-bit decoder quantization,
**3.76% WER, 386ms p50, 14.8x RTFx** — but per `eval/README.md` and `eval/NORMALISATION.md`, **this
number has no recorded provenance as a "published" figure under the fixed normalisation policy** in
this pass; treat it as the harness's own internal measured baseline, not yet a `--publish`-gated
result. Target for a future baseline sweep, per `PROJECT-SUMMARY.md` Todo T-019: "beat Srota's
15.85%" — Srota's number and identity not independently re-verified in this pass, carried as an
existing internal target.

---

## 3. The reality check

**A 3–12B 4-bit on-device model will not beat frontier cloud models on general agent benchmarks.**
Every table in §1 makes this concrete, not rhetorical: our own two measured grounding runs
(LFM2.5-VL-3B 32%, Gemma 4 12B 6-12%) sit far below even the _open-weight_ leader on ScreenSpot-Pro
(0.754), let alone the frontier cloud leader (0.879). Pretending otherwise wastes the human's time,
and the human's own source docs already say this explicitly (`GEMMA-VLM-EVAL.md`: "No-go, as
measured... it is worse on every cut").

### 3.1 Where "near the frontier" is actually achievable

Not on raw agent capability. On the axes where the constraint set itself (on-device, private,
Hinglish-native, macOS-accessibility-first) changes what "winning" means:

1. **On-device / latency / privacy-constrained ASR.** Nobody serious is running cloud-scale ASR at
   386ms p50 on a laptop with zero network calls. This is a category, not a leaderboard rank — "best
   in class among fully-local, code-switch-capable ASR on Apple Silicon" is a claim with almost no
   competitors, per `ASTRO-MARKET-AND-MOAT.md` §4's own competitive sweep (Wispr is cloud, Sarvam Edge
   is OEM-only, Shunya has no Mac app).
2. **Hinglish/Gujlish code-switching specifically.** Every general ASR/agent benchmark surveyed above
   (FLEURS, Common Voice, IndicSUPERB, Svarah, WebArena, GAIA, tau-bench, SWE-bench) scores
   monolingual-per-utterance or English-only tasks. **None of them can even measure our actual
   differentiator.** Indic DiarBench is the one dataset in this survey built by people who bothered to
   annotate code-mixed spans natively (`देवनागरी(english)` gloss pairs) — which is why the moat doc calls
   it "the highest-value thing in this document."
3. **macOS accessibility-driven control**, not because we will win a coordinate-grounding contest
   against Claude/Gemini, but because AX-tree-first + set-of-mark + a validator that rejects
   out-of-candidate-set actions is a _different bet than grounding accuracy_: it does not need the VLM
   to be a great pixel-locator (§1's negative results notwithstanding) because for AX-visible native
   apps, the click target comes from the accessibility tree, not from VLM bbox math at all. The VLM's
   job in that design is choosing _which label_, a much easier and already-partially-solved problem
   (Gemma 4 12B's tool-call output in `GEMMA-VLM-EVAL.md` §3 parsed cleanly 3/3, even though its
   direct-bbox grounding failed). Screenshot/VLM grounding is explicitly the _fallback_ path
   (`PERCEPTION-DESIGN.md` §1) for canvas/Electron/game content the AX tree cannot see — which is
   exactly the content our two negative grounding results are about. **The AX-first design sidesteps
   our own worst-measured capability for the majority of real macOS apps.**

### 3.2 The ONE benchmark to publish a falsifiable number on first

**Indic DiarBench, ASR-only WER on single-speaker segments, Hindi + Gujarati, grouped by
`recording_id`.**

Why this one, not a ScreenSpot-family number and not a general-agent benchmark:

- It is the only benchmark surveyed here that (a) is publicly reproducible, (b) directly measures our
  actual differentiator (Hindi/Gujarati + English code-switching), (c) has published comparator
  numbers from real competitors (Sarvam, AWS, Azure, Deepgram, ElevenLabs, GPT-4o, Gemini 3 Pro) to sit
  next to, and (d) requires **zero new data collection** — no IRB gate, because it is already
  collected, consented, and CC BY 4.0 licensed. Every agent benchmark in §1 either needs a live
  environment we do not have (browser sandbox, Android emulator, full desktop VM) or scores a task
  Astro's architecture is not built for.
- It matches `ASTRO-MARKET-AND-MOAT.md` §7 item 3's own advice: "publish one falsifiable number
  against a public benchmark... the cheapest credibility you can buy" — and DiarBench is the specific
  instance that document names as "the highest-value thing in this document."
- It is honest about scope: reporting ASR-only WER, never DER/cpWER, keeps the claim inside what our
  architecture (no diarizer) actually does. A wrong or overreaching claim on a public, citable
  benchmark is far more reputationally costly than an admitted narrower scope.

**The defensible headline claim, once measured:** _"On the Hindi/Gujarati single-speaker segments of
Indic DiarBench (CC BY 4.0, Sarvam + AI4Bharat, Interspeech 2026), Astro's fully on-device,
4-bit-quantized ASR scores an ASR-only WER of X% — measured with zero network calls, on a laptop, with
no diarization pipeline."_

**Claims we must NOT make:**

1. **No DER or cpWER claim, ever, without a diarizer** — we have none. Any DER/cpWER number reported
   from our pipeline would be comparing single-speaker output against a multi-speaker-labelled ground
   truth in a way that misrepresents what the system does.
2. **No blended DiarBench number** — the source doc's rule stands: report the single-speaker WER
   slice _separately_ from anything resembling the conversational multi-speaker table in §2.1, never
   folded into one figure.
3. **No claim that beats or competes with a general agent benchmark** (OSWorld, GAIA, SWE-bench,
   tau-bench) — we have not run any of them, our architecture is not built for most of them, and a 12B
   4-bit on-device model publishing a number there would read as either aspirational or misleading.
4. **No claim from our own `eval/codeswitch_bench.py` / `eval/e1/` corpus as "WER"** until a human
   reference transcript exists — `eval/README.md` and `PROJECT-SUMMARY.md` are explicit: **T-024/E1
   pass 1 is blocked on the human**, and "no WER may be computed or reported until human reference
   transcripts exist." The 3.76% WER figure cited in §2.3 is Astro's own internal measured number
   against its own model-generated corpus context, not a `--publish`-gated, human-verified claim.
5. **No claim that a recording_id-unweighted average represents DiarBench performance** — the
   21-clip-from-one-recording skew must be corrected by grouping before any mean is reported.
6. **No claim of GUI-grounding competitiveness** — both models we have actually measured
   (LFM2.5-VL-3B, Gemma 4 12B) failed the small-target case completely (0/14) and neither clears
   "click-worthy" on large targets either. If asked "can Astro's brain click things," the honest
   answer is: not via direct VLM bbox grounding, and the current architecture routes around that
   weakness via AX-tree addressing rather than solving it.

---

## 4. Our own harness as a benchmark

`HARNESS-PLAN.md` §5 wants `eval/score.py` to become "the promotion gate, not a report." Concretely,
what already exists and what a model swap should be gated on:

| gate                        | metric                                                                                                                                        | source                                                                                                  | status                                                                                                                                                                                                                                            |
| --------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Accuracy (headline)         | WER, CER                                                                                                                                      | `eval/score.py`, fixed `NORMALISATION_POLICY_VERSION = "1"`                                             | **Cannot compute today** — no human reference transcripts exist. `eval/e1/` (27-clip disagreement set) needs pass 1, blocked on the human (T-024). `eval/readaloud/` (71 utterances) has reference text but has not been recorded.                |
| Code-switch quality         | `per_language.<tag>.error_rate`, `switch_point_accuracy`, `switch_adjacent_wer` vs `non_switch_wer`                                           | `eval/score.py` (already implemented)                                                                   | Same blocker — needs a scored reference set to compute against.                                                                                                                                                                                   |
| Orthography discipline      | `script_fold_rate`, `case_error_rate`, `punct_error_rate`                                                                                     | `eval/score.py`                                                                                         | Same blocker.                                                                                                                                                                                                                                     |
| Latency                     | p50/p95 ms                                                                                                                                    | `Astro --transcribe-file --repeat N --json` (headless CLI mode, per `ASTRO-RD-CONTROL-VOICE-HUB.md` §1) | **Runnable today**, independent of the WER blocker — this binary needs no reference transcript, only wall-clock timing.                                                                                                                           |
| Learning-loop effectiveness | edit-replay pass rate: does a candidate config reproduce `edited_text` for every stored D3 triple?                                            | `HARNESS-PLAN.md` §4.4, not yet implemented (`edits` table is migration-8, not yet landed)              | Not measurable until migration 8 + `edits` capture exist. This is the metric HARNESS-PLAN calls "the only metric that measures learning rather than accuracy" — worth prioritizing once the D3 corpus starts accruing.                            |
| Screen-grounding accuracy   | in-box rate, mean pixel/point error, by size class                                                                                            | `server/vlm/grounding_bench.py` (already implemented, already run twice)                                | **Runnable today**, and already run — this is the one gate with real measured numbers (§1.1, §3.1).                                                                                                                                               |
| Promotion rule (composite)  | HARNESS-PLAN §4.4: (a) no E1-gold metric regresses >0.5pp, (b) edit-replay pass rate strictly improves, (c) p50 latency does not regress >10% | `eval/promote.py`, **not yet written**                                                                  | Design exists (`HARNESS-PLAN.md` §4.4), no code. This is the actual "promotion gate, not a report" ask — it needs (a) a scored gold set (blocked), so the gate itself is currently blocked on the same human dependency as the WER blocker above. |

**What can ship now, given the blocker:** the grounding-bench and headless-CLI-latency gates are
already runnable and already informative (they produced this document's two negative results and
would catch a latency regression on any model swap). The WER/CER/code-switch gates and the full
promotion script are correctly specified but cannot fire until a human sits down for the E1 pass —
this is a real, named, long-lead dependency, not a code task.

---

## If you only do three things

1. **Publish ASR-only WER on Indic DiarBench's Hindi + Gujarati single-speaker segments**, grouped by
   `recording_id`, reported separately from any DER/cpWER table — this is the one falsifiable, citable
   number available to us with zero new data collection and the strongest "cheapest credibility"
   payoff (§3.2).
2. **Do not chase a general agent-benchmark number** (OSWorld, GAIA, SWE-bench, WebArena, tau-bench,
   AndroidWorld) — none is directly runnable on Astro's architecture, and the one family that is
   (ScreenSpot-style grounding) we have already run twice, with two honest negative results. Let those
   stand; do not re-run hoping for a better number, and do not imply GUI-grounding competitiveness
   anywhere in messaging.
3. **Get the E1 human-transcription pass done before promising any WER/code-switch-quality claim from
   our own corpus.** Every internal gate in §4 that would let `eval/score.py` become the promotion gate
   HARNESS-PLAN wants is blocked on this one step, not on any further engineering.
