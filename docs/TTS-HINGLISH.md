# TTS for Hinglish: which engine actually handles code-switched Hindi-English

Scope: T-058. `docs/TTS-BAKEOFF.md` (T-052, by Phyllis) already ran the
quality×efficiency bake-off across engines and picked **Chatterbox
Multilingual + a community Indic LoRA + segment-and-concatenate**, gated on
a still-unrun 3-part (now 4-part) spike. This doc does not redo that
comparison. It answers the question that bake-off explicitly did not ask:
**of the candidates that can run on-device, which one is actually best at
Hinglish specifically — mid-sentence code-switching, both Devanagari and
Roman script — and which one can be fine-tuned on Hinglish without wrecking
its other languages?**

**Hard constraint respected:** every candidate discussed below is
on-device-capable. Cloud-only TTS (notably Sarvam Bulbul, and the several
SaaS "Hinglish TTS" wrapper sites turned up in search — Voicely, Audixa,
VoisLabs, AnySpeech) is described only to explain why it is excluded, never
recommended.

**Boundaries respected:** research only, one document. No weights
downloaded, no code written, no benchmark run. Every claim below is tagged
MEASURED / REPORTED-BY-PRACTITIONER / VENDOR-CLAIM in the evidence log —
treat that tagging as load-bearing, not decoration.

---

## 1. Ranked recommendation

### #1 (conditional): Chatterbox Multilingual + Indic LoRA + segment-and-concatenate + IndicXlit Roman-Hindi normalization

This reaffirms `TTS-BAKEOFF.md`'s pick, but for a different reason than
before, and with one addition and one hard gate:

- **No engine anywhere — confirmed again in this pass — does native
  mid-utterance code-switching.** [`resemble-ai/chatterbox` issue #346](https://github.com/resemble-ai/chatterbox/issues/346)
  is an open, uncommented feature request asking for exactly this
  capability, using almost the exact example sentence this task cares
  about ("आज हम Machine Learning के बारे में बात करेंगे"), and the reporter's
  own stated workaround is "segment by language, generate separately,
  concatenate" — the same architecture `TTS-TRACK.md`/`TTS-BAKEOFF.md`
  already committed to. This is not a Chatterbox-specific gap; it's true of
  every candidate found in this pass, including the ones purpose-built for
  Hinglish (below). So the question "which engine is best at Hinglish" is
  really "which engine's per-segment voice quality is best, holds up across
  a cloned voice, and has the least brittle script-splitting story" — not
  "which one code-switches natively," because none do.
- **The addition:** the one genuinely Hinglish-native project found in this
  pass, [`harrrshall/hinglish-tts`](https://github.com/harrrshall/hinglish-tts)
  (built on IndicF5), solves the Roman-script-Hindi half of the problem with
  a specific, reusable technique: **run IndicXlit (AI4Bharat's
  transliteration model, Apache-2.0) as a preprocessing pass to normalize
  Roman-script Hindi to Devanagari before it ever reaches the TTS engine.**
  This decouples "can the engine read `kaise ho`" from "can the engine
  speak Hindi" — any Devanagari-capable engine, including Chatterbox,
  becomes Roman-Hindi-capable by prepending this step. This is worth
  adopting regardless of which engine wins, and it's the concrete answer to
  the task's explicit ask to address Roman-script Hindi as a distinct
  problem from Devanagari.
- **The hard gate, unchanged from `TTS-BAKEOFF.md`:** [issue #218](https://github.com/resemble-ai/chatterbox/issues/218)
  (the Apple Silicon memory leak) is **confirmed still open in this pass** —
  see §4. No maintainer response, no fix, no closing commit found. The
  reporter's own mitigation only cut the leak by ~70% and they call it "not
  production-ready" themselves. This recommendation is conditional on the
  memory-leak soak test `TTS-BAKEOFF.md` already called for; if that test
  fails, there is **no fallback that keeps every hard requirement** (see
  §5 and the "why not X" notes in the table).

### #2: `harrrshall/hinglish-tts` (IndicF5 + IndicXlit) — best pure Hinglish quality, disqualified on efficiency + licence, not fine-tuning-relevant on its own

This is the strongest _quality_ evidence found for Hinglish specifically —
a **MEASURED** intelligibility score (4.70/5.0, 3-ASR-consensus
methodology: AssemblyAI + Deepgram + Groq Whisper, 30-sentence eval set,
handles Devanagari, Roman, mixed-script, and English-with-Indian-entities
in a single call) — but it inherits IndicF5's disqualifying efficiency
profile (`TTS-BAKEOFF.md` already measured RTF 5.56 on MPS from AI4Bharat's
own benchmark) and its licence is non-commercial-restricted on the IndicF5
weights. It requires a CUDA GPU (≥6GB VRAM) per its own README — **no Apple
Silicon path was found for this project at all**, not even an unofficial
one. It is not a fine-tuning target itself (nobody reports fine-tuning it
further); it is included here as the quality bar the #1 pick should be
measured against, and as the source of the IndicXlit trick above.

### #3: Orpheus 3B (canopylabs) + Hindi fine-tune + Hinglish LoRA — the clearest _evidence of the failure mode this task asked about_

canopylabs (Orpheus's maker) itself shipped a Hindi research fine-tune
(`canopylabs/3b-hi-ft-research_release`, Llama-3.2-3B backbone), and a
community member LoRA-tuned that further for Hinglish
(`Aaryan39/hinglish-tts-3b-ft-synthetic`, rank/alpha 64 on
q/k/v/o/gate/up/down projections via Unsloth). This is the one place in
this pass where a practitioner **explicitly documents the degradation this
task asked about**: the model card states the Hinglish-tuned variant "may
not perform well on pure English or pure Hindi in some cases" — i.e.
someone fine-tuned for the code-mixed case and reports the other-language
cost directly, with no LoRA-isolation or rehearsal strategy used to prevent
it. That makes this a useful **negative example**, not a candidate: Orpheus
has no native Apple Silicon path either (CUDA + vLLM required upstream; the
2026 community workaround is a GGUF build in LM Studio over Metal, not a
real MLX/Core ML port), and the SNAC audio decoder is a separate
dependency, adding integration friction beyond the two engines above.

### Not recommended, with reasons

- **Sarvam Bulbul V3**: by far the best-sounding native code-switching demo
  found in this pass — vendor material claims single-pass generation "with
  no pauses at the language boundary, no voice quality shift, and no accent
  change" for Hinglish, Tanglish, and Benglish alike. **Excluded outright**
  under the hard product constraint: this is a cloud API product (Sarvam's
  own docs point at hosted inference; "Sarvam Edge" is described as
  on-device AI for Indian languages but its page returned HTTP 403 in this
  pass and no downloadable Bulbul weights were found anywhere). If the
  human wants this re-checked once Sarvam Edge's actual on-device story is
  confirmed, that's a scoped follow-up, not a recommendation today — audio
  must never leave the device, and nothing found here shows Bulbul running
  without a network call.
- **VibeVoice Hindi LoRA** (Microsoft VibeVoice, Qwen2.5-7B backbone +
  diffusion head, `tarun7r/vibevoice-hindi-lora`): architecturally
  interesting — LoRA on the LLM backbone but _full_ fine-tuning on the
  diffusion head is a form of language isolation — but the model card's own
  warning ("transcripts in language other than English or Chinese may
  result in unexpected audio outputs") suggests the isolation didn't fully
  hold even for Hindi itself, let alone Hinglish, which isn't mentioned at
  all. A 7B backbone is also heavy for the 16GB M4 target once Gemma 4 12B
  - ASR are resident (per `TTS-BAKEOFF.md`'s math). No on-device numbers
    found.
- **Indic Parler-TTS**: 20 Indic languages + English, 1,806-hour training
  set, MIT-adjacent licensing, and handles English product names embedded
  in Indic text — but it's voice-bank/description-conditioned, not
  zero-shot cloning, which `TTS-TRACK.md` already fixed as a hard product
  requirement. No Apple Silicon RTF found either. Under-researched rather
  than disqualified with certainty; a candidate for a future narrower spike
  the same way `TTS-BAKEOFF.md` flagged Supertonic 3.
- **Kokoro v1.0**: still the best efficiency story of anything in this
  space (three independent MLX/Core ML ports, sub-500MB resident estimate)
  but still no voice cloning and still no true code-switching — it's a
  fixed voice bank per language. Stays the right pick for a
  _non-cloned single-language_ surface, not for Hinglish assistant speech.

---

## 2. Comparison table

| Engine                                                    | Hinglish / code-switch quality                                                                                                                              | Roman-script Hindi                                                                         | Licence                                                                                                                                             | Params                                                   | Apple Silicon RTF / memory                                                                                                                                                                          | Fine-tuning path                                                                                                | Multilingual-degradation risk after Hinglish tuning                                                                                                                                                                                                                                                 |
| --------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Chatterbox Multilingual + Indic LoRA** (recommended #1) | No native code-switch (confirmed via #346, same as every candidate); per-segment quality only, cloning holds voice across segments                          | Not solved by the engine itself — needs the IndicXlit normalization step below             | Base MIT; LoRA MIT (`reenigne314/chatterbox-indic-lora`)                                                                                            | 0.5B base + 7.8M LoRA (1.4%)                             | **Unresolved and risky**: no official Apple Silicon build; community MLX port exists but base model has an **open, unfixed memory leak** (~222–800MB/generation, confirmed still open in this pass) | Rank-32 LoRA on q/k/v/o of the T3 Llama backbone, incremental per-language rounds, CER-checked after each round | **Best-documented protection mechanism found in this pass**: incremental rounds + per-round CER eval + only 1.4% of params trainable. But the eval only ever re-checks Hindi, never English/other pre-existing languages — the actual gap this task asked about is _not closed_, only _less likely_ |
| **`harrrshall/hinglish-tts`** (IndicF5 + IndicXlit)       | **Best measured quality found**: 4.70/5.0 intelligibility, 3-ASR-consensus methodology, single call handles Devanagari + Roman + mixed-script + English NEs | **Solved** — this is the project that does it, via IndicXlit transliteration preprocessing | Mixed: IndicF5 weights non-commercial-restricted; F5-TTS arch MIT; IndicXlit Apache-2.0; eval set/inference code need permission for commercial use | 330M (IndicF5 base)                                      | Disqualifying: CUDA GPU ≥6GB VRAM required per README; **no Apple Silicon path found at all**; inherits IndicF5's own 5.56 RTF on MPS (`TTS-BAKEOFF.md`, AI4Bharat's own benchmark)                 | Not designed as a fine-tuning base; it's a preprocessing+patch layer over IndicF5                               | Not applicable — no fine-tuning done here to measure                                                                                                                                                                                                                                                |
| **Orpheus 3B + Hindi FT + Hinglish LoRA**                 | Unknown quality (no MOS/intelligibility number found); explicitly documented to regress on pure English/Hindi                                               | Unknown — not addressed in the model card                                                  | Llama 3.2 licence (restrictive vs MIT/Apache)                                                                                                       | 3B                                                       | No native Apple Silicon path; CUDA+vLLM upstream, GGUF+LM Studio/Metal is the 2026 community workaround, not a real MLX/Core ML port; separate SNAC decoder dependency                              | LoRA (r/alpha 64) via Unsloth on q/k/v/o/gate/up/down                                                           | **Worst on this axis, and the only candidate with direct practitioner-reported evidence of it happening**: model card states the Hinglish tune "may not perform well on pure English or pure Hindi in some cases"                                                                                   |
| **Sarvam Bulbul V3**                                      | Vendor-claimed best native code-switch (single-pass, no boundary artifacts) for Hinglish/Tanglish/Benglish                                                  | Vendor-claimed handled                                                                     | Cloud API; on-device "Sarvam Edge" story unconfirmed                                                                                                | Not disclosed                                            | **Excluded — cloud-only, violates the on-device hard constraint.** Sarvam Edge page returned HTTP 403 in this pass; no downloadable Bulbul weights found                                            | N/A — no accessible weights to fine-tune                                                                        | N/A                                                                                                                                                                                                                                                                                                 |
| **VibeVoice Hindi LoRA**                                  | Not addressed (no Hinglish mention at all)                                                                                                                  | Not addressed                                                                              | MIT                                                                                                                                                 | Qwen2.5-7B backbone + diffusion head                     | Not found; 7B backbone likely too heavy for the 16GB M4 alongside Gemma 4 12B + ASR                                                                                                                 | LoRA on LLM backbone, full fine-tune on diffusion head (a language-isolation-shaped architecture)               | Model card itself warns of "unexpected audio outputs" for non-English/Chinese transcripts even pre-Hinglish-tuning — isolation did not fully hold                                                                                                                                                   |
| **Indic Parler-TTS**                                      | Handles English product names inside Indic text, not true mid-sentence code-switch                                                                          | Not confirmed either way                                                                   | MIT-adjacent (Parler-TTS lineage)                                                                                                                   | Parler-TTS-mini scale (not independently confirmed here) | Not found                                                                                                                                                                                           | Not evaluated here                                                                                              | Not evaluated here                                                                                                                                                                                                                                                                                  |
| **Kokoro v1.0**                                           | No code-switching (fixed voice bank per language); best efficiency reference point only                                                                     | Not applicable (Devanagari voices only, per `TTS-BAKEOFF.md`)                              | Apache-2.0                                                                                                                                          | 82M                                                      | Best of any candidate anywhere in this doc or its predecessor: 3 independent MLX/Core ML ports, sub-500MB estimate                                                                                  | No cloning to fine-tune toward this product's requirement                                                       | N/A — disqualified on cloning before this axis matters                                                                                                                                                                                                                                              |

---

## 3. Fine-tuning recipe for #1 (conditional)

If the memory-leak soak test in §5 passes, the recipe to actually run,
combining what `reenigne314/chatterbox-indic-lora` already validated with
the one addition this task's evidence points to:

1. **Base:** Chatterbox Multilingual (MIT), 0.5B T3 Llama-backbone decoder.
2. **Adapter:** LoRA rank 32, alpha 64, targeting q/k/v/o projections only
   — the same configuration `reenigne314` used to add 8 Indic languages at
   1.4% trainable params. Do not go to full fine-tuning: the arXiv survey
   on catastrophic forgetting in multilingual speech systems found in this
   pass reports that full-parameter updates "severely distort... pre-trained
   multilingual representations, leading to substantially stronger
   forgetting than with LoRA-based updating" — LoRA doesn't eliminate the
   risk but is the better-evidenced starting point of the two.
3. **Data:** Hinglish sentence pairs (Devanagari-normalized via IndicXlit,
   see step 4) plus a genuinely code-mixed corpus rather than
   single-language Hindi data alone — `HiACC`-style Hindi-English
   code-switched corpora exist in the literature (`ncbi.nlm.nih.gov`
   PMC12329218, found in search) as a starting point for what a training
   set should look like, though this pass did not verify its licence or
   availability closely enough to commit to it outright.
4. **The protection technique — the specific thing this task asked for:**
   train incrementally, one round per capability, exactly as
   `reenigne314` did for the 8 Indic languages, but **extend their own
   eval gap**: after every round, re-run CER (or an ASR-consensus
   intelligibility check, borrowing `harrrshall/hinglish-tts`'s 3-ASR
   methodology) against a **fixed held-out set that includes English and
   every previously-supported base language, not just the language just
   added.** `reenigne314`'s own model card only ever re-checks Hindi as
   more languages are added — it never reports what happens to English.
   That is exactly the gap this task's objective 3 is worried about, and
   it is still open after this research pass, not closed by anything
   found. Closing it is inseparable from actually running the fine-tune;
   it cannot be settled by more reading.
5. **Roman-script Hindi:** preprocess with IndicXlit (Apache-2.0,
   AI4Bharat) to normalize `kaise ho`-style Roman Hindi to Devanagari
   _before_ it reaches the tokenizer, exactly as `harrrshall/hinglish-tts`
   does over IndicF5. This is base-model-agnostic and should be added to
   the segment-and-concatenate wrapper regardless of which engine ends up
   underneath it.
6. **Segment-and-concatenate stays mandatory** — nothing found in this
   pass changes that finding from `TTS-TRACK.md`/`TTS-BAKEOFF.md`.

---

## 4. Evidence log

Tiering is strict: MEASURED = a methodology and a number from whoever ran
it. REPORTED-BY-PRACTITIONER = a user/developer describing what they
observed, no formal methodology given. VENDOR-CLAIM = the maker's own
marketing/demo material.

| Claim                                                                                                                                                                                                                       | Tier                                                                                                                                                                               | Source                                                                                                                                                                                       | Date                                           |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------- |
| No engine does native mid-utterance code-switching; Chatterbox's own repo has an open feature request for it                                                                                                                | REPORTED-BY-PRACTITIONER (feature request + no maintainer commitment)                                                                                                              | [resemble-ai/chatterbox #346](https://github.com/resemble-ai/chatterbox/issues/346)                                                                                                          | accessed 2026-09-05                            |
| Chatterbox Apple Silicon memory leak, ~222–800MB per few generations, unfixed, GC cannot reclaim it                                                                                                                         | REPORTED-BY-PRACTITIONER (detailed repro incl. hardware/software versions; 70% self-mitigation, not resolved)                                                                      | [resemble-ai/chatterbox #218](https://github.com/resemble-ai/chatterbox/issues/218)                                                                                                          | opened 2025-08-18, still open as of 2026-09-05 |
| `hinglish-tts` (IndicF5-based) scores 4.70/5.0 intelligibility via 3-ASR consensus (AssemblyAI/Deepgram/Groq Whisper), 30-sentence eval, handles Devanagari/Roman/mixed-script/English-NEs in one call                      | MEASURED (methodology stated, though not independently reproduced here)                                                                                                            | [harrrshall/hinglish-tts](https://github.com/harrrshall/hinglish-tts)                                                                                                                        | accessed 2026-09-05                            |
| `hinglish-tts` requires CUDA GPU ≥6GB VRAM, no Apple Silicon path stated                                                                                                                                                    | MEASURED (README prerequisites, direct statement)                                                                                                                                  | same repo                                                                                                                                                                                    | accessed 2026-09-05                            |
| `chatterbox-indic-lora`: rank-32/alpha-64 LoRA on q/k/v/o, 7.8M/544M (1.4%) trainable, 6 incremental rounds, Hindi CER 0.1058 via Whisper large-v3, "no catastrophic forgetting observed" for Hindi as languages were added | MEASURED for Hindi CER only; the "no forgetting" claim is scoped to Hindi and is **not itself independently verified here** — it's the model author's own report of their own eval | [reenigne314/chatterbox-indic-lora](https://huggingface.co/reenigne314/chatterbox-indic-lora)                                                                                                | accessed 2026-09-05                            |
| `chatterbox-indic-lora` never reports English (or other pre-existing language) CER after adding the 8 Indic languages                                                                                                       | Absence-of-evidence, confirmed by reading the full model card                                                                                                                      | same source                                                                                                                                                                                  | accessed 2026-09-05                            |
| Orpheus-Hindi-Hinglish LoRA (`Aaryan39/hinglish-tts-3b-ft-synthetic`) "may not perform well on pure English or pure Hindi in some cases"                                                                                    | REPORTED-BY-PRACTITIONER (author's own model card, first-person caveat)                                                                                                            | [Aaryan39/hinglish-tts-3b-ft-synthetic](https://huggingface.co/Aaryan39/hinglish-tts-3b-ft-synthetic)                                                                                        | accessed 2026-09-05                            |
| Orpheus 3B has no native Apple Silicon support; CUDA+vLLM required upstream; GGUF+LM Studio/Metal is the 2026 workaround                                                                                                    | REPORTED-BY-PRACTITIONER (setup guide + open feature-request issue)                                                                                                                | [canopyai/Orpheus-TTS #178](https://github.com/canopyai/Orpheus-TTS/issues/178), [codersera.com guide](https://codersera.com/blog/install-and-run-orpheus-3b-tts-on-macos-a-complete-guide/) | accessed 2026-09-05                            |
| Sarvam Bulbul V3 does native single-pass Hinglish/Tanglish/Benglish code-switching with no boundary artifacts                                                                                                               | VENDOR-CLAIM                                                                                                                                                                       | [sarvam.ai/text-to-speech](https://www.sarvam.ai/text-to-speech)                                                                                                                             | accessed 2026-09-05                            |
| Sarvam Edge on-device story could not be verified in this pass                                                                                                                                                              | Fetch blocked (HTTP 403) — genuinely unresolved, not a negative finding                                                                                                            | [sarvam.ai/products/edge](https://www.sarvam.ai/products/edge)                                                                                                                               | attempted 2026-09-05                           |
| VibeVoice-Hindi-LoRA: Qwen2.5-7B + diffusion head, LoRA on backbone / full FT on diffusion head, own card warns of "unexpected audio outputs" for non-English/Chinese transcripts                                           | REPORTED-BY-PRACTITIONER (model author's own card)                                                                                                                                 | [tarun7r/vibevoice-hindi-lora](https://huggingface.co/tarun7r/vibevoice-hindi-lora)                                                                                                          | accessed 2026-09-05                            |
| LoRA mitigates but does not eliminate catastrophic forgetting in multilingual speech systems vs. full fine-tuning                                                                                                           | MEASURED (arXiv study; not independently reproduced here but has a stated methodology)                                                                                             | arXiv 2505.17496 ("Analyzing Mitigation Strategies for Catastrophic Forgetting...") — found via search, full text not fetched in this pass                                                   | accessed 2026-09-05                            |
| Indic Parler-TTS: 20 Indic languages + English, 1,806hr training set, 69 voices, description-conditioned (not zero-shot cloning)                                                                                            | VENDOR-CLAIM (own model card)                                                                                                                                                      | [ai4bharat/indic-parler-tts](https://huggingface.co/ai4bharat/indic-parler-tts)                                                                                                              | accessed 2026-09-05                            |
| Kokoro v1.0: 3 independent MLX/Core ML ports, sub-500MB resident estimate, Apache-2.0, no cloning                                                                                                                           | Carried forward from `TTS-BAKEOFF.md` (T-052), not re-verified here                                                                                                                | `docs/TTS-BAKEOFF.md`                                                                                                                                                                        | 2026 (repo-internal)                           |
| IndicF5 RTF 5.56 on MPS                                                                                                                                                                                                     | Carried forward from `TTS-TRACK.md`/`TTS-BAKEOFF.md`, originally AI4Bharat's own published benchmark                                                                               | `docs/TTS-BAKEOFF.md`                                                                                                                                                                        | 2026 (repo-internal)                           |

**On the Twitter/X requirement:** no X-originated claims were found via
indirect routes (people quoting X posts on Reddit/HN/blogs) that added
anything beyond what's above. The one X result surfaced by search
(`x.com/deepakmohoni/...` on Sarvam) was a general "sovereign LLMs" roundup
with no Hinglish-TTS-specific content, and was not fetched given the known
proxy block on x.com. If the human has specific X threads in mind, paste
them and this doc can be updated with them tagged appropriately.

---

## 5. What could not be determined, and why

- **Whether Chatterbox's memory leak (#218) has been fixed since** this
  pass looked — it was re-checked directly (not just carried forward from
  `TTS-BAKEOFF.md`) and is still open with no maintainer response, but
  GitHub issue state can change after this doc is written; the soak test
  `TTS-BAKEOFF.md` already called for is still the only way to settle this
  for the actual target hardware, and remains the single most important
  open item blocking the #1 recommendation.
- **Whether `chatterbox-indic-lora`'s "no catastrophic forgetting" claim
  holds for English or any other base language** — the model's own eval
  only ever re-checks Hindi CER across training rounds; nobody, including
  its author, appears to have measured what happened to the other 22 base
  languages. This is the single largest evidence gap relative to what this
  task asked for, and closing it requires actually running the eval, not
  more reading.
- **Sarvam Edge's actual on-device capability** — the page 403'd in this
  pass; whether it's genuinely on-device (and thus worth reconsidering
  under the hard constraint) or just marketing language for a
  network-optional client is unresolved.
- **A primary methodology for the arXiv catastrophic-forgetting-in-TTS
  finding** — cited by title/claim from search snippets only; the full
  paper (2505.17496) was not fetched and read in this pass, so treat that
  citation as a pointer to follow up on, not a fully verified MEASURED
  claim.
- **Any Reddit/HN discussion specifically about Hinglish TTS quality** —
  searched for directly and not found; the discourse in this space appears
  to live on model cards and GitHub issues rather than r/LocalLLaMA/HN
  threads, at least under the query terms tried here.
- **HiACC corpus's licence and practical availability** for the fine-tuning
  recipe's data step — found via a title match only (NCBI PMC12329218),
  not opened and read.
