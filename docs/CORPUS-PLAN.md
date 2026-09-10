# Training data corpus plan for Astro-as-a-harness — T-082

**Written 2026-09-05.** Research only — no code touched, no benchmark run, no dataset
downloaded. Astro is two products sharing one harness: a **voice** (code-switched ASR)
product and a **hands** (computer-use / GUI-agent) product, glued together by the
**self-generated D3/receipt corpus** the harness itself produces. This doc answers "what
data could train this" for all three, in the order the human's own docs already rank
them: self-generated first, voice second (because DiarBench is sitting there unused),
hands third (because the honest answer is mostly "don't train, borrow a general VLM").

Evidence convention, per the human's own docs (`ASTRO-MARKET-AND-MOAT.md`,
`ASTRO-HARNESS-PLAN.md`): every claim is `[hard]` (primary source, cited, dated) or
`[soft]` (inference/estimate). Unverifiable claims are marked `unverified` rather than
invented. I did not re-verify facts already established in the human's own docs
(DiarBench's numbers, the E4B quantization results, the LFM grounding measurement) —
those are cited and trusted, not re-derived.

---

## 0. The answer in one paragraph

Do **not** start a training pipeline. Start a **capture** pipeline: turn on `edits`
capture (HARNESS-PLAN §4.2, migration 8) this week, because every day without it is a
day of D3 triples that can never be reconstructed after the fact — this is true of
nothing else in this document. In parallel, spend one day mining Indic DiarBench's
gloss pairs into the loanword lexicon (zero training, ships this week). Everything
downstream of that — L1 rule induction, L2 few-shot context, L3 adapters, any hands
fine-tune — is gated on volume this project does not have yet, and for the hands side,
gated on a grounding number (32%, NO-GO, `docs/LFM-GROUNDING-REAL.md`) that a training
run will not fix on its own. The honest first move for most of this stack is: use an
off-the-shelf model, capture data now, and revisit fine-tuning only once a captured
corpus and an eval gate both exist to defend the claim "this got better."

---

## 1. Voice / code-switched ASR corpus

### 1.1 Indic DiarBench — the anchor, extended not repeated

Already researched in full in `ASTRO-MARKET-AND-MOAT.md` §6 (Sarvam + AI4Bharat, Aug 11
2026, Interspeech 2026, arXiv 2607.23808 — 108h, 1,164 samples, 22 languages, CC BY 4.0,
Hindi 10.7h/16.6% overlap, Gujarati 11.1h/7.6% overlap, published baselines Sarvam DER
16.0/cpWER 38.8) **[hard, restated, not re-verified here]**. That doc already states the
two uses this plan will not repeat: mine the `देवनागरी(english)` gloss pairs into the
loanword lexicon ("a day of work," ships this week, zero training), and use it as a
robustness axis reported separately from single-speaker dictation. What's new here is
placing DiarBench inside a _training-vs-eval_ framework alongside everything else:

- **Training use:** permitted by license (CC BY 4.0), but it is conversational
  multi-speaker meeting/YouTube audio, not single-speaker dictation. If ever used to
  fine-tune the ASR decoder, it should be a robustness-augmentation slice, weighted
  small, never the majority of a training mix — training an acoustic model that has
  only ever heard conversational overlap on a dictation product risks regressing exactly
  the single-speaker case that matters. `unverified` whether this transfer works; no
  such training run has been attempted.
- **Eval use (the one already committed to):** ASR-only WER on single-speaker segments,
  grouped by `recording_id` (1,164 clips from 590 recordings, one contributes 21 clips
  — group before averaging or a few recordings dominate, per MOAT §6 point 3).

### 1.2 The rest of the Hinglish/Indic ASR landscape, per source

| dataset                                                                   | size / langs                                                                                                                                                                                                                                         | license                                                                                                                                                               | code-switching actually present?                                                                                                                                                                                                                                                                                                                                                                                                                                             | train or eval-only                                                                                                                                                   |
| ------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Indic DiarBench**                                                       | 108h, 22 langs (Hindi 10.7h, Gujarati 11.1h)                                                                                                                                                                                                         | CC BY 4.0                                                                                                                                                             | Yes — natively code-mixed conversational speech, annotated in both native-script and normalized (Roman-English-in-brackets) formats                                                                                                                                                                                                                                                                                                                                          | Both, but see caveat above — eval axis is the committed use                                                                                                          |
| **AI4Bharat Shrutilipi**                                                  | >6,400h across 12 Indian languages incl. Hindi, Gujarati [hard, HF dataset card, `ai4bharat/Shrutilipi`]                                                                                                                                             | CC0 (packaging) / underlying All India Radio news audio — check redistribution terms per-language before training, since it's mined from broadcast news, not elicited | **No** — this is monolingual All-India-Radio news-bulletin audio, formal register, not conversational code-switching. `unverified` whether any code-switched segments exist incidentally; the dataset was not designed for it                                                                                                                                                                                                                                                | Training (as a monolingual acoustic-diversity source), **not** an eval-only set and **not** a code-switch set — do not cite Shrutilipi WER as a code-switch number   |
| **AI4Bharat IndicSUPERB**                                                 | benchmark suite over multiple Indic ASR tasks [hard, github AI4Bharat/IndicSUPERB]                                                                                                                                                                   | CC0 (data) / MIT (code)                                                                                                                                               | No — a monolingual per-language SUPERB-style benchmark, not code-switch by design                                                                                                                                                                                                                                                                                                                                                                                            | Eval-only for its stated tasks; not a code-switch source                                                                                                             |
| **AI4Bharat Svarah**                                                      | 9.6h, 117 speakers, 65 districts, 19 states, transcribed **English** speech with Indian accents [hard, github AI4Bharat/Svarah]                                                                                                                      | open (check card for exact terms; AI4Bharat's pattern is CC0/permissive)                                                                                              | **No** — accented monolingual English, not code-switching. Useful for accent robustness on the English half of Hinglish, not for the switch itself                                                                                                                                                                                                                                                                                                                           | Eval-only for English-accent robustness; not a substitute for a code-switch set                                                                                      |
| **MUCS 2021 (Interspeech Multilingual & Code-Switching ASR Challenge)**   | Hindi-English code-switch subset: 89.85h train / 5.18h dev / 6.24h blind test [hard, ISCA archive, openslr.org/104]                                                                                                                                  | OpenSLR-hosted — check the specific challenge's stated terms before training use; `unverified` here whether it's research-only or fully open for commercial training  | **Yes** — this is an actual code-switch challenge set, purpose-built, and the single largest genuinely code-switched Hindi-English training corpus on this list                                                                                                                                                                                                                                                                                                              | Training — this is the one dataset here that should be seriously evaluated for direct fine-tuning use, license permitting                                            |
| **Mozilla Common Voice (Hindi, Gujarati splits)**                         | Overall corpus 31,841h across all languages (20,789h community-validated) [hard, Mozilla Foundation blog]; Hindi/Gujarati-specific hour counts `unverified` in this pass — check the per-language split on the CV website before relying on a number | CC0                                                                                                                                                                   | **No** — read-sentence single-language recordings, no code-mixing by construction                                                                                                                                                                                                                                                                                                                                                                                            | Eval-only for monolingual Hindi/Gujarati robustness; wrong as a code-switch source, and wrong as a _dictation-register_ source (read sentences, not spoken commands) |
| **Google FLEURS (hi_in, gu_in)**                                          | ~12h/language across 102 languages [hard, HF `google/fleurs` card]                                                                                                                                                                                   | CC BY                                                                                                                                                                 | **No** — FLEURS is n-way parallel monolingual read speech (FLoRes text read aloud), one language per utterance by design                                                                                                                                                                                                                                                                                                                                                     | Eval-only, and thin (12h/language is a benchmark slice, not enough to train on regardless)                                                                           |
| **LibriSpeech-style baselines (LibriSpeech, GigaSpeech, TED-LIUM, etc.)** | 960h+ / 10,000h+ English-only                                                                                                                                                                                                                        | CC BY 4.0 (LibriSpeech)                                                                                                                                               | **No — the wrong default here entirely.** Purely monolingual English, formal/read register (LibriSpeech is audiobooks). Cited constantly as a WER benchmark in the ASR literature, but Gemma E4B's differentiator is code-switch preservation, and no LibriSpeech-trained or LibriSpeech-benchmarked claim says anything about that. `ASTRO-RD-CONTROL-VOICE-HUB.md` §2 makes exactly this point: Parakeet's 1.35% WER "cannot compete because it cannot speak Hindi at all" | **Not useful for this product at all**, training or eval — the wrong axis, not just a weaker one                                                                     |

**What is missing from the public landscape, stated plainly:** there is no public
corpus of _spoken commands to a dictation app_ in Hinglish/Gujlish — every dataset
above is either conversational (DiarBench), broadcast news (Shrutilipi), a formal
challenge read (MUCS), or read-aloud sentences (Common Voice, FLEURS). The
dictation-register, command-shaped utterance ("naya document banao aur usme heading
generate karo") does not exist publicly. That register gap is exactly what `eval/e1/`
and `eval/readaloud/` were built to fill, and it is exactly what the self-generated
corpus (§3) will eventually supply at volume — nobody else has this register at all,
public or private.

### 1.3 What this means for training vs. off-the-shelf

The shipped ASR (Gemma 4 E4B, 4-bit decoder, 3.76% WER, 386ms) is already
code-switch-capable out of the box (`ASTRO-HARNESS-PLAN.md` §1). None of the datasets
above, alone, currently justifies a full fine-tune: MUCS is the only genuinely
code-switched _training_ set of real size, and even it is a different register
(challenge-recorded conversational speech, not dictation commands) from the product.
The defensible near-term training move is **not** "fine-tune the ASR on MUCS" — it is
the L1/L2 path in §3 (deterministic rules and few-shot context over the self-generated
corpus), which needs zero external dataset and starts compounding immediately.

---

## 2. Computer-use / GUI-agent corpus

### 2.1 The honest headline: the macOS gap is real, and it is structural

`docs/PERCEPTION-DESIGN.md` and `docs/LFM-GROUNDING-REAL.md` already establish the two
facts that shape this section: Astro's primary addressing scheme is the **AX tree**
(`element_index`, not pixels — set-of-mark, never raw coordinates as primary), and the
one grounding number actually measured on real macOS screenshots was **32%/29% in-box,
0% on small targets (menu-bar/toolbar scale), NO-GO** (`docs/LFM-GROUNDING-REAL.md`,
LFM2.5-VL-3B, 34 hand-labelled targets). Every dataset below has to be judged against
that: does it teach **AX-tree-mediated action** (transfers directly) or **pixel-only
grounding** (the thing Astro deliberately does not use as its primary path, and the
thing already measured as failing)?

| dataset                                                                                          | what it is                                                                                                                                                                                                                                                                                       | platform                                                                                   | license                                                                          | transfers to AX-tree addressing?                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **ScreenSpot / ScreenSpot-v2 / ScreenSpot-Pro**                                                  | GUI element grounding benchmark, 600+ screenshots (v1), instruction → click-point ground truth, spanning mobile/desktop/web incl. macOS [hard, HF `lmms-lab/ScreenSpot-v2`, `likaixin/ScreenSpot-Pro`]                                                                                           | mobile (iOS/Android), desktop (macOS/Windows), web                                         | Apache 2.0 (ScreenSpot), MIT (ScreenSpot-Pro)                                    | **No** — this is pixel-coordinate grounding by construction (instruction → x,y). Astro's own measured result on this exact task shape (LFM2.5-VL-3B, real macOS screenshots) is the 32%/0%-small-targets NO-GO. ScreenSpot is useful only as an **eval** for a pixel-fallback path (the canvas/Electron/game case in `PERCEPTION-DESIGN.md` §5), never for the AX-tree-primary path                                                                                                                                                                                 |
| **Mind2Web / Multimodal-Mind2Web**                                                               | 2,000+ open-ended web tasks, 137 websites, 31 domains, action sequences [hard, github OSU-NLP-Group/Mind2Web]                                                                                                                                                                                    | web (DOM-based, not native macOS AX)                                                       | CC BY 4.0 (data) / MIT (code)                                                    | **Partial.** DOM element addressing is structurally the same _idea_ as AX-tree addressing (a labelled node graph, not pixels) — the training signal "given a labelled tree, pick the right node for an instruction" transfers conceptually. But it is web DOM, not macOS AX roles/actions, and Astro's target surface is native macOS apps (Mail, Slack, VS Code), not a browser DOM Astro already has other ways to reach. Treat as an architecture reference and a possible pretraining warm-start for "tree-node selection," not as in-domain data               |
| **AndroidControl**                                                                               | 15,000+ demonstrations, 833 apps, screenshots + accessibility trees + dual-granularity instructions [hard, arXiv 2406.03679-adjacent card, HF `cheryyunl/androidcontrol`]                                                                                                                        | Android                                                                                    | MIT                                                                              | **Partial, and the closest public analogue to what Astro actually needs.** It pairs an accessibility tree with an instruction and an action, which is exactly Astro's addressing scheme's shape — but it's Android's accessibility model (different roles, different action verbs, different app catalog), not AppKit/AXUIElement. Worth a serious look as a **pretraining warm-start** for "read a labelled a11y tree, emit a node+action," even though the tree schema needs translation                                                                          |
| **Android in the Wild (AITW)**                                                                   | 715k episodes, 30k task instructions, screenshots + tap/drag coordinates, hundreds of apps [hard, arXiv 2307.10088, github google-research/android_in_the_wild]                                                                                                                                  | Android                                                                                    | `unverified` — license not confirmed in this pass; check the repo before any use | **No** — pixel/gesture coordinates, not a11y-tree addressing, and Android UI conventions, not macOS                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| **AMEX (Android Multi-annotation Expo)**                                                         | mobile GUI agent dataset with multi-level annotation                                                                                                                                                                                                                                             | Android                                                                                    | `unverified`                                                                     | **No** — same platform/addressing mismatch as AITW                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| **OSWorld / OSWorld 2.0 / OSWorld-Human**                                                        | 369 tasks (OSWorld), 108 long-horizon tasks (2.0), executable environment + evaluation scripts, **not** a fixed trajectory dataset — agents generate trajectories at eval time; OSWorld-Human adds human-annotated optimal action sequences [hard, github xlang-ai/OSWorld, alphaxiv 2506.16042] | **Ubuntu, Windows, and macOS** — one of the only CUA benchmarks that includes macOS at all | `unverified` — check per-repo license before any use                             | **This is an eval harness, not training data**, and worth naming precisely for that reason: it is the closest thing to a macOS-inclusive CUA benchmark that exists, but it ships task specs + verifier scripts, not labelled AX-tree action pairs. Use it (if at all) as an **evaluation target for the bounded action loop** in `ASTRO-HARNESS-PLAN.md` §5.4, not as fine-tuning data                                                                                                                                                                              |
| **MacAgentBench**                                                                                | 676 tasks across 25 macOS apps, ~60% mixing GUI+CLI, Docker-containerized, deterministic rule-based scoring, fine-grained multi-checkpoint eval [hard, arXiv 2606.22557, submitted Jun 21 2026]                                                                                                  | **macOS specifically**                                                                     | `unverified`                                                                     | Same as OSWorld: **an eval benchmark, not a training corpus.** Genuinely the single most on-platform artifact in this whole section (macOS-native, GUI+CLI, checkpoint scoring resembles the harness's own `done_when` verification idea) — but it measures agents, it doesn't supply action-labelled training pairs                                                                                                                                                                                                                                                |
| **MacPaw Screen2AX-Tree**                                                                        | macOS screenshots paired with hierarchical accessibility-tree JSON annotations (roles, bounds, child relationships), 1K-10K samples, 618MB [hard, HF `MacPaw/Screen2AX-Tree`, arXiv 2507.16704, MacPaw Research 2025]                                                                            | **macOS specifically, native AXUIElement schema**                                          | **Apache 2.0**                                                                   | **Yes — the one dataset on this list that is directly in-schema.** Built for the inverse task (screenshot → reconstruct the AX tree, i.e. "give a11y info to apps that don't expose it well"), but the _data itself_ — real macOS screenshots labelled with real AXUIElement roles/bounds/hierarchy — is exactly the shape Astro's perception layer consumes. This is the closest thing to "in-distribution" GUI training data macOS has publicly, and it is small enough (618MB) to actually use                                                                   |
| **Function-calling / tool-use trace corpora (Gorilla APIBench, Salesforce xLAM-60k, ToolBench)** | APIBench: 1,600+ API calls (Apache 2.0, `gorilla-llm/APIBench`); xLAM: 60k function-calling samples (Salesforce, HF card); ToolBench: large-scale multi-stage tool-use instruction tuning [hard for APIBench license and xLAM size; ToolBench license `unverified`]                              | N/A — API/function schemas, not GUI                                                        | Apache 2.0 (Gorilla/APIBench); others `unverified`                               | **Orthogonal, not GUI-transferring, but directly relevant to the _brain's_ structured-output habit.** `ASTRO-RD-CONTROL-VOICE-HUB.md` Appendix B.4 already committed to JSON-schema structured output over native function-calling dialects for exactly the reason these corpora exist to teach — a model that reliably emits `{"candidate_id": N, "action": ...}` inside a schema. If Gemma 4's baseline schema-following is ever found lacking (not yet measured), this class of corpus is where a small supervised warm-start would come from, not a GUI dataset |

### 2.2 What this table says, stated as a verdict

1. **Astro's addressing scheme (AX tree, set-of-mark, never raw pixels as primary) has
   almost no public training data that matches it natively.** Screen2AX-Tree is the one
   exception, and it is small and solves the _reverse_ problem (infer AX from pixels,
   not act given AX).
2. **Every large, well-resourced public GUI dataset (ScreenSpot, AITW, AMEX) teaches
   pixel-coordinate grounding** — the thing `LFM-GROUNDING-REAL.md` already measured
   failing at 32%/0%-small-targets on real macOS screenshots, and the thing
   `PERCEPTION-DESIGN.md` §3 deliberately keeps as a fallback, not the primary path.
   Training harder on more pixel-grounding data does not obviously fix a 0%-on-small-
   targets localization failure — that failure was diagnosed as a _localization_
   problem, not a _perception_ problem, in `LFM-GROUNDING-REAL.md`'s own control probe
   (the model correctly describes screen content, it just can't produce accurate
   bounding boxes for small targets). A crop-and-zoom pipeline or a dedicated small-
   object grounding specialist is a more targeted fix than a general fine-tune on more
   ScreenSpot-shaped data.
3. **Mind2Web and AndroidControl are the two datasets worth a real pretraining
   experiment**, not because they're on-platform, but because they teach the right
   _shape_ of decision (pick a node from a labelled tree, not a pixel) on a large scale
   that macOS-native data cannot currently match. Any such experiment should be framed
   as "does labelled-tree-selection pretraining transfer across a11y schemas," which is
   a real, nameable research question, not an assumption.
4. **OSWorld and MacAgentBench are eval targets for the bounded loop in
   `ASTRO-HARNESS-PLAN.md` §5.4**, once that loop exists to be measured — they are not
   training data at all, and citing them as "the GUI-agent training corpus" would be a
   category error.

---

## 3. The self-generated corpus — the centrepiece

HARNESS-PLAN §4 names this "the actual moat" and MOAT §5 point 1 says the same thing
from the competitive side: Wispr has 60B words of _cloud_ dictation but no consented
per-user acoustic-and-edit history it can train from at the personal level without
becoming the privacy villain — "that asymmetry is yours." This section makes the object
concrete enough to build against.

### 3.1 What a D3 triple and a receipt actually are

A **D3 triple** is `(prior_script, spoken_command, edited_script)` — HANDOFF's original
name for the asset, adopted verbatim in HARNESS-PLAN §4. Concretely, per the `edits`
table (HARNESS-PLAN §4.2, migration 8):

```sql
CREATE TABLE edits (
  id INTEGER PRIMARY KEY, utterance_id TEXT, ts INTEGER,
  prior_text TEXT, spoken_command TEXT, edited_text TEXT,
  source TEXT,              -- voice_edit | ax_diff | cancel | custom_word
  bundle_id TEXT, script_mode TEXT, accepted INTEGER
);
```

Four capture paths (HARNESS-PLAN §4.1), each with a stated privacy boundary:

- **Explicit voice edit** — "Astro, change _stock_ to _inventory_" while the last
  commit is in scope. Full D3 triple, local only.
- **Implicit text edit** — re-reading the focused field 30s after paste, diffed
  against what was pasted, via AX. `AXSecureTextField` and any blocklisted-bundle
  window are **never read**, checked in the sidecar not a setting.
- **Cancelled utterance** — `escape` mid-transcribe → a negative example (mode
  confusion or false trigger).
- **Custom word added** — the existing `custom_words` UI path.

The **receipt** (HARNESS-PLAN §2.1) is the broader per-utterance object — `mode`,
`target` (bundle id, AX role, editable), VAD/turn timings, `asr` (model, latency),
`normalizer` (lexicon version, rules applied), `outcome` (pasted, edited-within-30s,
cancelled), `policy_version`, and `cloud_calls: 0` asserted as a mechanical check, not a
promise. Receipts are the superset that make every claim about the D3 corpus
attributable — "WER changed because lexicon v7 shipped" is a join on `lexicon_version`,
not a guess.

### 3.2 Volume: what "viable" means at each tier

No volume threshold here is measured — this project has not started capturing edits
yet, so every number below is `[soft]`, stated as an order-of-magnitude planning
target, not a claim.

- **L1 (rule induction, no training at all):** HARNESS-PLAN §4.3's own promotion rule —
  **support ≥ 3 occurrences, zero counterexamples in 30 days** — means L1 rules start
  shipping from single-digit counts of a _specific_ correction pattern. This is viable
  almost immediately; it does not wait for a corpus, it _is_ the corpus at its smallest
  useful size. `[soft]` estimate: a few weeks of normal dictation use plausibly produces
  the first handful of promotable rules, given the loanword-table precedent already
  moved script-consistency 0.5→1.0 with a 30-entry hand-built table (HARNESS-PLAN §4.3).
- **L2 (few-shot context, no weight training):** needs enough accepted/edited pairs to
  populate "the last K accepted/edited pairs" as in-context examples per app — K is
  small (tens, not thousands) by construction, so this tier is bottlenecked by _having
  any_ captured edits at all, not by a large-N threshold.
- **L3 (adapter/LoRA, the only tier that is actually "training"):** the general
  fine-tuning literature's rule of thumb for a LoRA-scale adapter to move a specific,
  narrow behavior is **hundreds to low thousands of examples** `[soft, general ML
practice, not an Astro-specific measurement]` — nowhere near the 60B-word scale Wispr
  operates at, because the target behavior (personal lexicon, personal style, personal
  script preference) is narrow and per-user, not "learn a language." The encoder-bridge
  precedent already in this codebase (`ASTRO-RD-CONTROL-VOICE-HUB.md` §2 point 4: "0.464
  WER at 9,600 clips, still descending") is the one _measured_ data point in this
  project for "how much paired audio data moves a number," and it says thousands of
  clips is still on the ascending part of the curve for that specific bridge
  architecture — not directly transferable to a LoRA-over-decoder adapter, but the
  closest real evidence this project has for what "not enough yet" looks like.
  L3 is gated behind the eval promotion rule regardless of volume (§3.4) and is
  explicitly **never** trained on the 621 self-labelled rows (a hard constraint, both
  in HARNESS-PLAN §7 decision 7 and restated as non-negotiable in this task's brief) —
  those are Gemma's own output, so training on them is self-distillation, not learning
  from correction.

### 3.3 How personalization (LoRA over Gemma 4) consumes the corpus

`ASTRO-RD-CONTROL-VOICE-HUB.md` Appendix B.2 point 4, about the encoder-free Gemma 4
12B design: **"one adapter now adapts everything... a single LoRA over the shared
weights can absorb Hinglish acoustics _and_ screen-reading/formatting behaviour in one
pass, with no encoder co-tuning."** This is the concrete mechanism the D3 corpus feeds:
because vision, audio, and text share one weight space in the encoder-free design (no
separate frozen towers to co-tune, per Appendix B.1), a personalization adapter trained
on a user's `edits` table is not narrowly an "ASR adapter" — it is one artifact that can
absorb the user's lexicon preferences (from D3 triples), their per-app formatting habits
(from AX-diff edits), and potentially their screen-reading/click behavior (from hands
receipts), in a single LoRA, without the encoder-bridge-style architecture surgery the
E4B-era design would have required. That is a cheaper personalization story than the
one this project originally designed against E4B, and it is a direct answer to "what
does personalization consume": it consumes the _same_ `edits` table that feeds L1/L2,
just at a much higher volume bar (§3.2) and behind the promotion gate (§3.4).

### 3.4 The privacy story, because this is derived from real keystrokes

This corpus is, definitionally, derived from what the user actually typed, said, and
corrected — a stricter privacy bar than anything else in this document, because unlike
DiarBench or MUCS it was never consented-and-collected by a third party for research;
it accrues silently from ordinary use unless the harness is deliberately built to
protect it. The constraints already specified (HARNESS-PLAN §4.1, restated here as the
non-negotiable list a corpus plan must honor):

- **`AXSecureTextField` and blocklisted-bundle windows are never read, full stop** —
  enforced in the sidecar, not a togglable setting, so it cannot be silently disabled.
- **Fully on-device, no exceptions.** The `edits`/`utterance_receipts` tables live in
  the local SQLite `history.db`; nothing in this corpus should ever be proposed as a
  cloud training path — the hard constraint in this task's brief ("Astro is FULLY
  ON-DEVICE... never recommend a cloud training/eval path that ships user data off-
  machine") applies to this corpus more than to any external dataset, because this one
  actually is the user's private data, not someone else's already-published corpus.
- **The repo is public.** No individual user's `edits`/`utterance_receipts` rows, or
  any derived lexicon mined from them, should ever be committed to the repo — that is a
  different failure mode from a bad license, but the same outcome (private data made
  permanently visible). If a future aggregate statistic from this corpus is ever
  published (e.g. "edit-replay pass rate improved from X to Y"), the aggregate number is
  fine to commit; the underlying rows are not.
- **IRB applies the moment this corpus is used for anything beyond the individual
  user's own device improving for that same user.** Personal on-device personalization
  (a user's own LoRA, trained on their own edits, used only by them) is a materially
  different question from "collect edits across users to train a shared model" — the
  latter is new data collection from humans and is IRB-gated before it starts, full
  stop, per this task's hard constraints. This plan does not propose cross-user
  aggregation of the `edits` corpus; if that is ever considered, it needs IRB sign-off
  first, not after.
- **`AXSecureTextField`, password managers, and banking apps** are the concrete
  blocklist examples already named (HARNESS-PLAN §4.1) — any corpus plan should treat
  this list as a floor to extend, not a ceiling; new blocklist entries are cheap to add
  and the cost of missing one is a captured password.

---

## 4. Ranked start-here list

Ordered by (a) legal/ethical friction, ascending, then (b) value unlocked. Effort is
`[soft]` unless otherwise noted.

### (a) Usable today, zero legal friction

1. **Mine Indic DiarBench's gloss pairs into the loanword lexicon.** Already scoped in
   MOAT §6 as "a day of work" that "improves the shipping product immediately." Zero
   training, CC BY 4.0, ships this week. **Unlocks:** an immediate normalizer quality
   jump, and it validates the D3-triple mining pattern the self-generated corpus will
   later reuse at scale.
2. **Start `edits` capture (migration 8) now.** Not a dataset acquisition at all — it's
   turning on the tap. HARNESS-PLAN §9 item 5, verbatim: "every day without it is a day
   of D3 triples you never get back." **Unlocks:** L1 rule induction within weeks, and
   is the single highest-leverage item in this entire document because nothing else on
   this list compounds the way a running capture pipeline does.
3. **Use Indic DiarBench as the robustness eval axis**, reported separately from
   single-speaker dictation (MOAT §6 point 2), grouped by `recording_id`. Zero training,
   already-licensed, already-collected. **Unlocks:** a real published number
   ("ASR-only WER on single-speaker DiarBench segments") without waiting on IRB.
4. **Evaluate (not train on) ScreenSpot/OSWorld/MacAgentBench as eval targets** for
   whatever grounding or bounded-loop work follows the current NO-GO. **Unlocks:**
   a comparison point once a new grounding approach (crop-and-zoom, a specialist model,
   or AX-tree-first-always) is tried — nothing to build, just harnesses to point at.
5. **L1 rule induction over `edits`, once §2 has run for a few weeks.** Deterministic,
   no training, ships as code not a model. **Unlocks:** the first measurable
   "self-improving" claim, and it is the metric (`eval/promote.py`'s edit-replay pass
   rate) that makes the moat claim falsifiable rather than a marketing sentence.

### (b) Usable but licence-restricted or needing a closer look before committing to

6. **MUCS 2021 Hindi-English code-switch set (89.85h train)** as a _candidate_ ASR
   fine-tune source — the one dataset in §1.2 that is both large and genuinely
   code-switched. **Before using it:** confirm the exact OpenSLR/challenge licence terms
   for commercial/redistributive training use (this pass could not verify that beyond
   "check the challenge's stated terms"), and confirm the register gap (challenge
   speech vs. dictation commands) doesn't make it a net negative the way training on
   the 621 self-labelled rows would be. **Unlocks, if clean:** the first external
   code-switch training set at meaningful scale, as an ASR robustness supplement, not a
   replacement for the shipped model.
7. **Mind2Web / AndroidControl as a "tree-node selection" pretraining warm-start.**
   Both are open-licensed (CC BY 4.0/MIT, MIT respectively) but the restriction is
   effort, not law: this requires building a schema-translation layer from web-DOM or
   Android-a11y trees into something resembling AXUIElement roles before any training
   signal transfers, and the transfer itself is `unverified` — a real experiment, not a
   known win. **Unlocks, if it works:** the closest thing to "GUI-agent pretraining
   data" macOS currently has no native equivalent for.
8. **MacPaw Screen2AX-Tree** (Apache 2.0, 618MB, real macOS AX-tree annotations) as a
   perception-layer training/validation source — e.g. for verifying or improving
   client-side tree pruning (`PERCEPTION-DESIGN.md` §2) or as ground truth for an
   AX-tree-quality sanity check. **Unlocks:** the one macOS-native, in-schema dataset
   on this entire list; low effort because it's small, but it solves the _reverse_
   problem (screenshot→tree) so the applicability to Astro's actual forward task
   (tree→action) needs a specific framing before it's worth the day of integration
   work.

### (c) IRB-gated (long-lead, do not start without sign-off first)

9. **Any new elicitation recording** — `eval/readaloud/` completion (71 utterances,
   already-written reference text, exempt from Gate E1 per `eval/README.md`, but still
   new human recording) and the `eval/e1/` paraphrased dictation corpus. Per this
   task's hard constraints: **IRB approval is required before any new data collection
   from humans**, and this applies regardless of how small or already-scoped the
   recording session is. **Unlocks, once cleared:** the L3 adapter-training gold set
   named in HARNESS-PLAN §4.3, and the only path to a real, human-verified Hinglish/
   Gujlish dictation-register training set — which does not exist publicly (§1.2's
   "what is missing" note) and cannot be manufactured any other way.
10. **Cross-user aggregation of the self-generated `edits`/receipt corpus** (§3.4) —
    explicitly not proposed as a near-term item, listed here only to say plainly: if
    this project ever wants a shared, cross-user personalization or fine-tune corpus
    rather than strictly per-user on-device adapters, that is new data collection from
    humans and needs IRB sign-off before the first row is aggregated, not after.

### (d) Not worth it

11. **LibriSpeech-style monolingual English baselines** (LibriSpeech, GigaSpeech,
    TED-LIUM) — wrong axis entirely for a code-switch product; see §1.2. Do not spend
    time evaluating these as training candidates.
12. **AITW / AMEX (Android gesture-coordinate datasets)** — wrong platform (Android)
    and wrong addressing scheme (pixel/gesture, not AX-tree). No plausible transfer
    path to Astro's macOS-native, AX-tree-first design.
13. **A full ASR or VLM fine-tune before the capture pipeline exists** — the single
    biggest "not worth it" in this document. Every fine-tuning candidate above is
    either too small, too off-register, or too legally uncertain to justify displacing
    an already-good shipped model (3.76% WER, 386ms) or an already-honest NO-GO
    grounding result. The self-generated corpus (§3) is the one asset that gets
    strictly better every day it is allowed to accrue, and it accrues for free right
    now if capture is turned on — spending effort on an external-dataset fine-tune
    before that tap is open is optimizing the wrong variable.

---

## 5. What we do NOT need — where off-the-shelf beats training

Stated plainly, because the task asked for it directly and because "fine-tune it" is
the wrong first move for most of this stack:

- **The ASR decoder does not need a fine-tune to ship.** Gemma 4 E4B 4-bit already
  measures 3.76% WER / 386ms with zero training beyond what Google shipped — the
  differentiator so far has been a **deterministic normalizer** (`script_normalizer.py`,
  30-entry table, zero training) and now the DiarBench lexicon mine (§4.1), not a
  fine-tune. The lesson HARNESS-PLAN §4.3 already draws explicitly: L1 (rule induction,
  no training) and L2 (few-shot context, no weight training) come _before_ L3, and both
  have historically produced the biggest measured wins for the least risk (the
  loanword table moving script-consistency 0.5→1.0, per HARNESS-PLAN §4.3).
- **The CUA brain does not need a fine-tune either — it needs a better perception
  pipeline.** `LFM-GROUNDING-REAL.md`'s own control probe shows the model is not blind:
  it correctly describes real screen content. The 0%-on-small-targets failure is
  localization, not perception, and the doc's own suggested fixes are architectural
  (crop-and-zoom, a dedicated small-object grounding specialist, or routing sub-button-
  scale targets through the AXUIElement resolver in `docs/ELEMENT-RESOLUTION.md`
  instead of the VLM at all) — none of those are "collect more GUI screenshots and
  fine-tune." A general-purpose VLM (Gemma 4 12B, or a swap to a grounding-specialist
  like Qwen3-VL or Holo2 per `ASTRO-HARNESS-PLAN.md` §5.3) plus a harness-level fix beats
  training a bespoke model on any of the GUI datasets in §2.
- **Structured tool-calling does not need a fine-tune yet either.** `llm_client.rs`
  already speaks JSON-schema structured output (`ASTRO-RD-CONTROL-VOICE-HUB.md` Appendix
  B.4), and the candidate-set validator (reject any `candidate_id` outside the supplied
  set) is a harness-level safety net that makes schema-following failures survivable
  without needing the model to be perfect. Only reach for a function-calling corpus
  (Gorilla/xLAM/ToolBench, §2.1) if a measured schema-adherence failure rate on the
  actual Gemma 4 12B / LFM2.5 stack shows this is a real bottleneck — not measured yet.
- **TTS does not need a fine-tune for the near term.** `ASTRO-VOICE-TRACKS.md` §0
  already concludes the code-switch TTS gap is closed by _orchestration_ (a
  language-span segmenter routing Hindi/Gujarati spans to Indic Parler-TTS and English
  spans to Kokoro, both off-the-shelf Apache-2.0 models) rather than by training a
  single model to do intra-sentence switching — "the only system that natively
  code-switches in one forward pass is Sarvam Bulbul v3, and it is proprietary and
  cloud." Building the orchestration layer is cheaper and more on-device-honest than
  chasing a from-scratch code-switching TTS fine-tune.
- **In general: on Apple Silicon at the M4 16GB / M5 Pro 48GB tiers named in this
  task's constraints, a fine-tuning run has to fit the same memory budget as inference**
  (`docs/MEMORY-BUDGET.md`'s own two-tier table) — there is no A100 in this stack, and
  every fine-tune candidate above should be sized against that before it is scheduled,
  not after. The LoRA-scale adapters in §3 (trains in hours on the M5, per
  `ASTRO-RD-CONTROL-VOICE-HUB.md` §2 Route A) are the only training shape this hardware
  comfortably supports; a from-scratch pretrain or a full-parameter fine-tune of a
  12B-class model is not actionable on this hardware and should not be proposed.

---

## What I could not verify

- Per-language (Hindi/Gujarati) hour counts for Common Voice were not confirmed in this
  pass — only the aggregate corpus figure (31,841h) was found; check the CV language
  page directly before quoting a Hindi- or Gujarati-specific number.
- Exact redistribution/commercial-training terms for MUCS 2021 (OpenSLR-hosted) were
  not confirmed — flagged `unverified` in §1.2 and §4(b) item 6; verify before using it
  as a training source.
- License terms for AITW, AMEX, ToolBench, and the OSWorld/MacAgentBench repos were not
  confirmed in this pass — flagged `unverified` in the relevant table rows.
- Whether DiarBench-style conversational audio actually improves (rather than
  regresses) a single-speaker dictation ASR model if blended into training was not
  tested — flagged as an open question in §1.1, not a claim.
- Whether Mind2Web/AndroidControl tree-selection pretraining transfers to macOS
  AXUIElement schemas was not tested — flagged as a real, open research question in
  §2.2 point 3, not an assumed win.
- The `[soft]` volume estimates in §3.2 (L1's "a few weeks," L3's "hundreds to low
  thousands") are general ML practice and this project's one adjacent measured data
  point (the encoder-bridge curve), not an Astro-specific measurement — no `edits`
  capture has started yet, so no real volume-vs-quality curve exists for this corpus.

---

## References

- `ASTRO-HARNESS-PLAN.md` §2 (harness spine), §2.1 (the receipt), §4 (Track B, the
  moat), §7 (decisions), §8 (hard constraints) — `/Users/anand/.aside/u/0/sessions/2026-09-03_Od1L828k8wdSdGz8/artifacts/`.
- `ASTRO-MARKET-AND-MOAT.md` §5 (moat), §6 (Indic DiarBench) — same session.
- `ASTRO-RD-CONTROL-VOICE-HUB.md` §2 (fine-tuning routes A/B), Appendix B (Gemma 4 12B
  encoder-free design) — same session.
- `ASTRO-VOICE-TRACKS.md` §0 (why TTS code-switching is an orchestration problem, not a
  training problem) — same session.
- In-repo: `docs/PROJECT-SUMMARY.md`, `docs/CUA-BRAIN.md`, `docs/PERCEPTION-DESIGN.md`,
  `docs/LFM-GROUNDING-REAL.md`, `docs/MEMORY-BUDGET.md`, `eval/README.md`.
- Web sources cited inline per claim: HF dataset cards for `ai4bharat/Shrutilipi`,
  `ai4bharat/Svarah`, AI4Bharat IndicSUPERB (github), Mozilla Foundation Common Voice
  blog, HF `google/fleurs`, ISCA archive + OpenSLR for MUCS 2021, HF
  `lmms-lab/ScreenSpot-v2` and `likaixin/ScreenSpot-Pro`, github OSU-NLP-Group/Mind2Web,
  HF `cheryyunl/androidcontrol`, arXiv 2307.10088 (AITW), github xlang-ai/OSWorld,
  arXiv 2606.22557 (MacAgentBench), HF `MacPaw/Screen2AX-Tree` + arXiv 2507.16704,
  HF `gorilla-llm/APIBench` + arXiv 2305.15334, HF `Salesforce/xlam-function-calling-60k`.
