# Reply brain: which local LLM writes Astro's spoken Hinglish replies — T-091

Scope: **research only**, one document. No weights downloaded, no code touched, no
benchmark run. Every claim below is tagged `[hard]` (primary source, URL, dated) or
`[soft]` (inference/estimate/extrapolation); anything neither found nor derivable is
stated as **unverified** rather than guessed, per this repo's own evidence convention
(`docs/CORPUS-PLAN.md`, `docs/CUA-BRAIN.md`). Read first, not re-derived here:
`docs/CUA-BRAIN.md` (model table, §6), `docs/MEMORY-BUDGET.md`, `docs/TTS-HINGLISH.md`,
`docs/TTS-KOKORO-MEASURED.md`, `docs/CORPUS-PLAN.md` §1, `server/tts/segmenter.py`.

---

## 0. The distinction the human is conflating, settled first

**Two different jobs, two different models — argued explicitly below, not asserted.**

|                    | CUA brain (`docs/CUA-BRAIN.md`)                                                                                                        | Reply brain (this task)                                                                                                                                                                                                                                                            |
| ------------------ | -------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Input              | Screenshot + full accessibility tree                                                                                                   | A short intent/state description (no image)                                                                                                                                                                                                                                        |
| Context needed     | ~59,400 tokens for one AX-tree turn `[hard, CUA-BRAIN.md §3]`; up to ~251K tokens over a session `[soft, MEMORY-BUDGET.md §0]`         | A few hundred tokens at most — no vision, no AX tree                                                                                                                                                                                                                               |
| Vision             | Required (screen/UI understanding, pointing)                                                                                           | Not required at all                                                                                                                                                                                                                                                                |
| Output             | Tool-call / action decision                                                                                                            | One short speakable sentence, script-constrained (§4)                                                                                                                                                                                                                              |
| Latency shape      | Throughput-bound (long reasoning turns tolerated)                                                                                      | **TTFT-bound** — the task states this explicitly                                                                                                                                                                                                                                   |
| Residency lifetime | Session-scoped — `docs/MEMORY-BUDGET.md` §3.3 already recommends loading it only for the duration of a CUA session and unloading after | Needed for Astro's **core dictation flow**, which has no CUA/vision component at all (`MEMORY-BUDGET.md` §3.3: "Astro's core dictation flow doesn't need a vision model at all") — implying the reply brain is the more _continuously_ resident of the two, not the occasional one |

That last row is the load-bearing one. `docs/MEMORY-BUDGET.md` §3.3 already designed a
sequencing policy where the CUA brain (Gemma 4 12B, 6.3GB) is **not** kept warm outside
an active CUA session on the constrained tier. If the reply brain _were_ the same model,
every ordinary spoken confirmation during plain dictation (no CUA session running) would
either (a) force a 6.3GB model to stay resident all the time purely to answer a
few-hundred-token prompt a 2–4GB model could handle, defeating the whole point of that
unload policy, or (b) pay `docs/PERCEPTION-DESIGN.md` §0's own cited cold-load penalty
(1.68s cold vs 0.43s warm, for a _smaller_ vision capture step — a 12B LLM's own cold
load is necessarily larger, per `CUA-BRAIN.md` §4's "model loads are multi-second-to-tens-
of-seconds events") on every reply, which directly violates this task's own stated
requirement that "low TTFT matters more than throughput."

**Verdict: two small specialised models beat one big general one here, argued on
residency lifetime and latency shape, not just parameter count.** The CUA brain's 256K
context and vision are unneeded weight for a job that never sees a screenshot; the reply
brain's low-latency, always-on requirement is unneeded weight for a job (screen
reasoning) that only runs in short, occasional sessions. Full memory arithmetic in §5.

---

## 1. Proposal 1 — MLX fp4 quantization for Gemma 4: **plain no for this job**

**The format is real** — this is not vaporware. `mlx_lm.convert`'s own `--q-mode` flag
takes `affine` (default, current int4 path), `mxfp4`, `nvfp4`, and `mxfp8`; `mxfp4` uses
group size 32 and the E2M1 floating-point format, distinct from affine's uniform
scale+zero-point grid `[hard, ml-explore/mlx-lm convert.py, accessed 2026-09-05]`. Apple's
own MLX research post on the M5 GPU discusses MXFP4 directly as a real precision class on
this hardware `[hard, machinelearning.apple.com/research/exploring-llms-mlx-m5, accessed
2026-09-05]`. So: **yes, mxfp4/nvfp4 are a real, available MLX quantization path today,
distinct from the current 4-bit affine int4** — the human's premise is correct on that
narrow point.

**But there is no ready-made, equal-footprint fp4 replacement for the 12B ship quant.**
Searched specifically for `gemma-4-12B` + mxfp4/nvfp4/fp4 and found only:

- `mlx-community/gemma-4-12B-it-qat-assistant-nvfp4` — **238MB** `[hard, HF model page,
accessed 2026-09-05]`. This is a _speculative-decoding draft/assistant model_, not a
  standalone replacement — it runs alongside the main 12B weights, it doesn't replace
  them.
- `AEON-7/Gemma-4-12B-it-AEON-Abliterated-MLXFP4` — a genuine standalone model, but
  **9.3GB** at ~6.64 bits/weight (mixed mxfp4+mxfp8, plus bf16 residual layers)
  `[hard, HF model page, accessed 2026-09-05]` — **bigger** than the current 6.3GB 4-bit
  affine ship quant, not smaller, because it's a higher-precision hybrid aimed at
  quality-at-less-than-8bit, not a same-bit-width int4 competitor. It's also a
  community "abliterated" (safety-stripped) variant, not the vanilla instruct model —
  not appropriate to ship regardless of size.
- No plain, vanilla-instruct, iso-4-bit `mxfp4` full conversion of `gemma-4-12B-it` was
  found in `mlx-community` or elsewhere in this pass.

**What fp4 would actually buy, if someone ran the conversion themselves:** floating-point
4-bit formats generally have a better quantization-error profile than affine int4 at the
same nominal bit width, because they represent an exponent directly rather than a
per-group uniform scale — this is well established in the general MXFP4 literature
`[hard, general finding across the quantization papers surfaced in search, not
specifically re-derived for Gemma 4's own weight distribution — unverified for this
model]`. It is a **quality lever at roughly the same memory**, not a memory or speed win:
`mxfp4`'s fixed group size of 32 (vs affine's looser grouping) means it stores twice as
many per-group scale factors, so its real bits-per-weight lands slightly above a flat 4,
in the same order of magnitude as the current affine quant — not smaller.

**Straight answer: no.** Real format, yes; a ready path to a smaller or faster Gemma 4
today, no; and even if it existed, it would target quality, not the reply brain's actual
constraint (footprint + TTFT). This is a possible future lever for the _CUA_ brain's
quality (out of this task's scope, since that's `docs/CUA-BRAIN.md`'s doc, not this
one) — not something that helps the reply brain.

---

## 2. Proposal 2 — Mixture of Experts (Gemma 4 26B A4B): **plain no for this job, on both tiers**

Confirming the task's correction: Gemma 4 12B is dense (11.95B); the MoE sibling is
**Gemma 4 26B A4B — 26–27B total params, 128 routed experts, ~4B active per token**
`[hard, dev.to/pulkitgovrani MoE explainer + multiple mlx-community/lmstudio-community
model pages, accessed 2026-09-05]`. Contrary to `docs/CUA-BRAIN.md`'s note (written
earlier, T-039) that no `mlx-community` quant was found: **MLX quants of the 26B A4B now
exist** — `lmstudio-community/gemma-4-26B-A4B-it-MLX-4bit`,
`lmstudio-community/gemma-4-26B-A4B-it-QAT-MLX-4bit`, and mlx-optiq's
`mlx-community/gemma-4-26B-A4B-it-OptiQ-4bit` at a **measured 14.9GB on disk**
`[hard, mlx-optiq.com/docs/gemma-4, accessed 2026-09-05]`. This is new information
relative to that earlier doc, flagged here rather than silently used to override it (out
of this task's boundaries to edit `CUA-BRAIN.md`).

**The arithmetic, against this project's own budget:**

- MoE's whole value proposition is ~4B-active _inference speed_ at 27B-total _knowledge/
  reasoning quality_ — but **resident memory holds all 26–27B params regardless of how
  many are active per token** `[hard, standard MoE property, restated correctly by the
task]`. 14.9GB resident is not a "4B model's" footprint.
- **Tier B, M4 16GB:** 14.9GB alone leaves ~1.1GB for ASR (5.18GB) + Kokoro TTS (0.63GB,
  measured, `TTS-KOKORO-MEASURED.md`) + Astro app (0.3–0.5GB) + macOS's own floor
  (4–6GB, `MEMORY-BUDGET.md` §0's stated assumption) — **does not fit, not close.**
- **Tier A, M5 Pro 48GB:** 14.9GB + ASR (5.18) + Kokoro (0.63) + app/OS (~5–7) ≈
  26–28GB — **fits comfortably**, consistent with `MEMORY-BUDGET.md` §1's finding that
  this tier has room for a large brain plus everything else.
- **A second, independent disqualifier for Tier B specifically, found in this pass:**
  a still-relevant GitHub issue reports that **quantized Gemma 4 26B-A4B (128 experts)
  produces garbage output on base-M4-chip GPUs (10 cores) — a `gather_mm` Metal kernel
  dispatch bug — while working correctly on M3 Ultra (80 cores)** `[hard,
ml-explore/mlx#3393, accessed 2026-09-05 — marked Closed on GitHub, but this pass could
not confirm whether "Closed" means fixed-and-verified or triaged-as-hardware-limited;
treat as **unverified whether current mlx builds still exhibit this** and re-check
before relying on the tier-A verdict above too]`. Tier B's target hardware
  (`docs/MEMORY-BUDGET.md` §0: "Apple GPU family 9," i.e. base M4, 10 GPU cores) is
  exactly the machine class this bug report describes — a second, independent reason
  MoE is off the table for Tier B beyond memory alone.
- **Even where it fits (Tier A), it's the wrong shape for this specific job.** The reply
  brain's task — turn an intent into one short spoken sentence — is not a
  knowledge-heavy or complex-reasoning job that would benefit from 27B-total quality; a
  dense 2–4B model already covers it (§3). Scored on this task's own axis ("Hinglish
  reply quality per GB and per ms," not general benchmark rank), MoE's 14.9GB resident
  cost is 4–7x a dense small-model candidate for a job where nothing found suggests the
  extra total-parameter quality is even needed, let alone measured to help.

**Straight answer: no, on both tiers, for different combining reasons** — Tier B fails on
memory and (pending re-verification) a hardware bug; Tier A technically fits but buys
nothing this job needs over a dense small model at a fraction of the resident cost.

---

## 3. Survey: other on-device candidates for Hinglish reply generation

**Honest framing first:** nobody in this pass had a directly measured Hinglish
_reply-generation_ quality number for any small instruct model. The evidence that exists
is either (a) a model's general multilingual-coverage claim from its own card, which says
nothing about code-switch register specifically, or (b) — for `docs/TTS-HINGLISH.md`'s
own candidates — audio-side intelligibility, a different axis (can it be _spoken_, not
can it _write_ natural Hinglish). What follows is the field of models with a genuine,
low-friction MLX text-only path; what would have to be measured to actually rank them is
in §6.

| Candidate                                                          | Size                                                       | MLX path                                                                                                                        | Hinglish signal                                                                                                                                                                                                                                                                                                          | Why included / excluded                                                                                                                                                                                                                                                                                                                                                                                              |
| ------------------------------------------------------------------ | ---------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Gemma 4 E2B**                                                    | 2.3B effective / 5.1B w/ embeddings                        | Native — same `gemma4_unified` family already resident-tested in this repo for the 12B `[hard, CUA-BRAIN.md §2]`                | Google's model card claims broad multilingual coverage (unverified specifically for Hinglish register in this pass)                                                                                                                                                                                                      | Real candidate. **Reply-brain use is text-only**, which sidesteps `mlx-vlm`'s own incomplete vision path found in this pass (mlx-vlm 0.5.0 loads Gemma 4's text+projection weights but not yet the image patch-embedder `[hard, search result on gemma4.dev/mlx-vlm discussion, accessed 2026-09-05]`) — irrelevant baggage for a job that never takes an image, plain `mlx_lm` (not `mlx_vlm`) is the right runtime |
| **Gemma 4 E4B**                                                    | 4.5B effective / 8B w/ embeddings                          | Native, same family                                                                                                             | Same as E2B, larger                                                                                                                                                                                                                                                                                                      | Same reasoning, larger footprint (§5) for presumably somewhat better quality — untested which the reply job actually needs                                                                                                                                                                                                                                                                                           |
| **Qwen3-4B-Instruct-2507**                                         | 4B                                                         | `mlx-community/Qwen3-4B-Instruct-2507-4bit` exists `[hard, HF, accessed 2026-09-05]`; a newer `Qwen3.5-4B-MLX-4bit` also exists | Qwen's own multilingual training is broad (Hindi included per general Qwen documentation); Hinglish-specific quality **not found measured anywhere**                                                                                                                                                                     | Real candidate. **Never had a vision architecture to begin with** — a strictly simpler, more mature `mlx_lm`-only code path than Gemma 4's encoder-free "unified" family, with no vision-stack baggage to reason about at all                                                                                                                                                                                        |
| **Sarvam-M / Sarvam-30B / Sarvam-105B**                            | 22B (Mistral-Small base) / 30B / 105B (MoE, ~10.3B active) | **None found.** No `mlx-community` conversion located for any Sarvam model in this pass                                         | **Best domain match found in this survey** — Sarvam states its models are trained on "native script, romanized Latin script, and code-mixed inputs (like Hinglish)" for the top 10 Indian languages `[hard, sarvam.ai/blogs/sarvam-30b-105b + buildfastwithai.com summary, accessed 2026-09-05]`                         | Excluded on size/availability, not on domain fit — every released size (22B+) is far outside a reply-brain memory budget, and none has an MLX quant. Worth a narrow future follow-up ("does a smaller Sarvam distill exist / can Sarvam-30B be MLX-converted"), not actionable today                                                                                                                                 |
| **Airavata (AI4Bharat, OpenHathi-based)** / **Krutrim-2-Instruct** | ~7B class                                                  | None found                                                                                                                      | Hindi-instruction-tuned, **not specifically Hinglish/code-switch tuned**; third-party comparisons found in this pass report both underperforming newer general models like Llama-3-Gaja-Hindi-8B `[hard/soft mix — aigrants.in summary, accessed 2026-09-05, itself citing others' evals not independently re-run here]` | Not recommended — weaker on the exact axis needed (code-switch, not monolingual Hindi) and no MLX path                                                                                                                                                                                                                                                                                                               |
| **LFM2.5-VL-3B**                                                   | 3B                                                         | Already cached, 2.2GB, native `mlx_vlm.models.lfm2_vl` `[hard, CUA-BRAIN.md §2]`                                                | Untested for text-only Hinglish generation; this is a vision-language model, and its text-only quality in isolation is **not evaluated anywhere found**                                                                                                                                                                  | Under-researched, not disqualified — a candidate for a future narrower spike, same status `CORPUS-PLAN.md` gives similarly under-researched options                                                                                                                                                                                                                                                                  |

**Scoring axis, applied honestly:** "Hinglish reply quality per GB and per ms" cannot be
computed today because the quality numerator has never been measured for any candidate —
only the GB and (partially) the ms denominators are known or estimable (§5, §6). The
field narrows to Gemma 4 E2B/E4B and Qwen3-4B-Instruct-2507 as the only candidates that
clear the "real MLX path + plausible-but-unmeasured multilingual claim + fits the memory
budget" bar simultaneously; nothing else found clears all three at once.

---

## 4. Practical requirements — the one that changes everything: script

**Devanagari output is silently lost today, not just lower quality.**
`server/tts/segmenter.py` splits reply text into script-based spans and routes each to a
per-language engine; Kokoro (the shipped TTS, `docs/TTS-KOKORO-MEASURED.md`) only
synthesizes Latin-script voices. The measured integration test in that doc is direct
evidence: a Devanagari word (`कल`) in a mixed-script reply was routed to
`UnimplementedSink` and reported as "3 chars silently dropped, not mis-spoken" — the
overall call still reports `success=True` (partial speech, not silence) but the Hindi
content itself is never heard `[hard, TTS-KOKORO-MEASURED.md, measured 2026-09-05]`. By
the segmenter's own documented design, **Romanized Hindi is treated as script `latn` →
routed to English/Kokoro and actually spoken** — it's the Devanagari path specifically
that's a dead end right now.

**Consequence for this task:** until a Devanagari-capable TTS voice exists
(`docs/TTS-HINGLISH.md`'s own conditional #1 pick, still gated on an unresolved
memory-leak soak test), **the reply brain's output must be constrained to Romanized
(Latin-script) Hinglish only** — not as a stylistic register preference but as a hard
requirement for the reply to be audible at all. This is a concrete, load-bearing
constraint to put in the system prompt / schema, and it also reframes candidate scoring:
a model's _Devanagari_ Hindi fluency is not what's being tested here — its ability to
produce natural, code-switched **Romanized** Hinglish is, and nobody found in this pass
has measured that specifically for any of §3's candidates (flagged again in §6).

**Structured output / schema constraint:** `llm_client.rs:214`'s
`send_chat_completion_with_schema` already sends an OpenAI-compatible `response_format:
{type: json_schema, strict: true}` payload, currently wired to cloud "post-process"
providers (default custom endpoint is `http://localhost:11434/v1`, i.e. **Ollama**,
`[hard, settings.rs:929]`). Two real findings on whether local MLX serving can honor
this:

- **`mlx_lm.server` (the official convenience server) ignores `response_format`
  entirely** — both `json_schema` and `json_object` modes are silently dropped; without an
  explicit prompt-level instruction it returns free-text `[hard, search result citing
direct testing of mlx_lm's behavior, accessed 2026-09-05]`. Whatever serves the reply
  brain, it is **not** "point `mlx_lm.server` at the model and get free schema
  enforcement" — that path does not work today.
- **Two real ways to actually get it:** (1) **Ollama**, which already supports
  grammar-constrained JSON output natively and is reportedly now MLX-backed on Apple
  Silicon in preview (`[hard, ollama.com/blog/mlx, accessed 2026-09-05]`) — this would
  reuse the exact HTTP contract `llm_client.rs` already speaks, with the existing default
  provider, zero Rust changes. (2) A **custom FastAPI wrapper**, matching the pattern this
  repo already uses for ASR/VLM (`server/asr/serve_http:app` on 8766,
  `server/vlm/serve_http:app` on 8767, per `settings.rs`) implementing schema enforcement
  itself — `mlx-textgen` (built on `mlx_lm` + Outlines) is existence-proof this has been
  done before for MLX models `[hard, PyPI/GitHub search, accessed 2026-09-05]`, but
  nothing in this repo's own `server/` tree does it yet — this is a build task, not a
  currently-shipped capability, flagged as unverified/todo rather than assumed working.

**Low TTFT:** neither serving path above has been measured in this repo for a reply-brain
model; `docs/TTS-KOKORO-MEASURED.md`'s own methodology (cold vs warm call, `dangerouslyDisableSandbox` needed for real Metal access) is the template to reuse for whichever
model is chosen (§6).

---

## 5. Memory arithmetic

Ratio from the one measured data point available: Gemma 4 12B dense, 4-bit affine,
**6.3GB measured for 11.95B params** → **≈0.527 GB/B params** `[hard, CUA-BRAIN.md §2]`,
used below only as an extrapolation baseline, flagged `[soft]` per component.

| Model                  | Params (memory-relevant) | Est. 4-bit resident | Basis                                                                                         |
| ---------------------- | ------------------------ | ------------------- | --------------------------------------------------------------------------------------------- |
| Gemma 4 E2B            | 5.1B w/ embeddings       | ~2.7GB              | `[soft]`, ratio above                                                                         |
| Gemma 4 E4B            | 8B w/ embeddings         | ~4.2GB              | `[soft]`, ratio above                                                                         |
| Qwen3-4B-Instruct-2507 | 4B                       | ~2.1–2.5GB          | `[soft]`, ratio above, consistent with typical Q4 4B-class sizes generally reported elsewhere |

**Tier B (M4, 16GB), core dictation flow, CUA brain unloaded (the common case, per
`MEMORY-BUDGET.md` §3.3's own sequencing policy):**

Fixed always-on cost = ASR (5.18GB, measured) + Kokoro TTS (0.63GB, measured,
`TTS-KOKORO-MEASURED.md` — supersedes `MEMORY-BUDGET.md`'s earlier 3GB Chatterbox
placeholder now that Kokoro has landed and been measured) + Astro app (0.3–0.5GB,
assumption) + macOS floor (4–6GB, assumption) = **~10.1–12.3GB**, leaving **~3.7–5.9GB**
for the reply brain plus its (near-zero — a few hundred tokens, not tens of thousands)
KV cache. Every candidate in the table above fits inside that range; Gemma 4 12B (6.3GB)
does **not**, matching `MEMORY-BUDGET.md` §2's own verdict for the CUA brain on this tier.
**This is the concrete, numeric case for two brains, not one:** a dedicated small reply
brain clears Tier B's _always-on_ budget; reusing the CUA brain would not, on this same
tier, for this same always-on job.

**Tier B, CUA session also active:** `MEMORY-BUDGET.md` §2–§3 already found this tier has
**no headroom left** once the CUA brain is resident (fixed cost + CUA brain already
exceeds budget before any reply brain is considered). Practical answer, extending that
doc's own §3.3 sequencing logic: since replies are only spoken _after_ the agent loop's
final answer (`docs/AGENT-LOOP.md`'s perceive→decide→act→verify shape, already cited by
`MEMORY-BUDGET.md` §3.3 for TTS's own load-on-demand policy), the reply brain does not
need to be simultaneously resident _during_ the CUA reasoning phase — it can load
just-in-time for the final spoken reply, the same load-on-demand treatment already
recommended for TTS on this tier. **Not verified as fast enough in practice** — flagged
for the falsifying experiment in §7.

**Tier A (M5 Pro, 48GB):** Gemma 4 12B (6.3) + ASR (5.18) + Kokoro (0.63) + reply brain
(2.1–4.2) + app/OS (~5–7) ≈ **19.2–23.3GB**, comfortably under 48GB with 25GB+ to spare —
extends `MEMORY-BUDGET.md` §1's "bigger AND longer, not a tradeoff" framing to a third
simultaneously-resident model; no sequencing complexity needed on this tier.

---

## 6. What would have to be measured to actually rank candidates

Nothing above ranks Gemma 4 E2B/E4B against Qwen3-4B on **Hinglish reply quality**
specifically — that number does not exist anywhere found in this pass. To settle it:

1. **Real resident memory** for each candidate on this machine — the §5 table is
   entirely `[soft]` extrapolation from one dense model's own measured ratio; it has not
   been independently confirmed for any of these smaller models.
2. **Cold/warm TTFT** for a short prompt → short reply cycle, same methodology as
   `docs/TTS-KOKORO-MEASURED.md` (cold call pays graph-compile, warm call is steady
   state) — TTFT is this task's stated priority axis and is currently unmeasured for any
   candidate.
3. **A real Romanized-Hinglish register eval** — a small hand-built set (~20–30 short
   intent → reply pairs) spanning the user's own actual code-switch register, scored
   either by a human reviewer or an adapted version of `harrrshall/hinglish-tts`'s
   3-ASR-consensus idea (`docs/TTS-HINGLISH.md` §1) repurposed for _text_ naturalness
   rather than audio intelligibility — nobody has run anything like this for a text-only
   Hinglish generation model in this pass.
4. **End-to-end schema-constrained output**, confirming whichever serving path is chosen
   (Ollama's native `format` param, or a custom Outlines-based wrapper matching the
   ASR/VLM `serve_http` pattern) actually returns valid, schema-conformant JSON for a
   _short-reply_ schema, not just the transcription-shaped schema `llm_client.rs` was
   built around.

---

## 7. Recommendation

**Primary: a dedicated small reply-brain model, separate from the CUA brain — either
Gemma 4 E4B or Qwen3-4B-Instruct-2507, both 4-bit MLX, both real and available today —
served through a path that gives native JSON-schema enforcement (Ollama's MLX-backed
runtime, reusing `llm_client.rs`'s existing HTTP contract, or a custom Outlines-based
FastAPI wrapper matching this repo's own `server/asr`/`server/vlm` pattern), with its
system prompt/schema hard-constrained to Romanized (Latin-script) Hinglish only, because
Devanagari output is currently silently dropped by the TTS router (§4).** This is a
recommendation between two untested candidates, not a single confident pick — §6's
register eval is what would actually decide between them, and this doc does not have
that data.

**fp4: no.** Real format, no available equal-footprint quant for Gemma 4 12B, and even
if converted it would be a quality lever at roughly the same memory, not the memory/speed
win the reply brain actually needs.

**MoE (Gemma 4 26B A4B): no, on both tiers.** Tier B fails on memory (14.9GB alone
exceeds the entire remaining budget) and a second, independent hardware-bug risk on
128-expert MoE at low GPU-core-counts (unverified whether still current — needs
re-checking, `ml-explore/mlx#3393`). Tier A technically fits (14.9GB out of 48GB) but
buys nothing this specific job needs over a dense 2–4GB model at a fraction of the cost.

**Cheapest falsifying experiment (no server, no schema, no download beyond what's likely
already cached, ~10 minutes):** load whichever of Gemma 4 E4B / Qwen3-4B-Instruct-2507 is
already closest to present in the local HF cache, run plain `mlx_lm.generate` (no server,
no JSON schema) against ~10 hand-written short intents in the user's own register (e.g.
"user just clicked send, confirm politely," "user asked to undo, acknowledge") and read
the output by eye. If it comes out stiffly formal, Devanagari-heavy, or simply not
recognisable as the user's own Hinglish register, that alone falsifies "any small general
multilingual model is good enough for this job" — cheaply, before any investment in the
schema/server plumbing in §4, and before choosing between the two candidates at all.

---

## References

- `docs/CUA-BRAIN.md` §2–§6 (Gemma 4 model table, MLX support facts, 12B measured size).
- `docs/MEMORY-BUDGET.md` §0–§3, §6 (two-tier budget, sequencing/unload policy, Kokoro
  placeholder now superseded by `TTS-KOKORO-MEASURED.md`'s real number).
- `docs/TTS-HINGLISH.md` §1, §4 (no engine does native code-switching; Sarvam's
  code-mixed training claim; IndicXlit normalization technique).
- `docs/TTS-KOKORO-MEASURED.md` (Kokoro real measured size/RTF; the Devanagari-drop
  integration test that grounds §4 here).
- `docs/CORPUS-PLAN.md` §1 (evidence-tagging convention reused in this doc; no public
  Hinglish command-register corpus exists — same gap applies to reply-_generation_
  training data, not just ASR).
- `server/tts/segmenter.py` (script-based span routing; Romanized Hindi = `latn` = spoken,
  Devanagari = `hi`/`gu` = currently `UnimplementedSink`).
- `src-tauri/src/llm_client.rs:214` (`send_chat_completion_with_schema`), `settings.rs:929`
  (default custom provider = `http://localhost:11434/v1`, i.e. Ollama), `settings.rs`
  607–711 (existing `serve_http:app` local-server pattern for ASR/VLM, the template for a
  reply-brain server).
- [ml-explore/mlx-lm `convert.py`](https://github.com/ml-explore/mlx-lm/blob/main/mlx_lm/convert.py) — `--q-mode` affine/mxfp4/nvfp4/mxfp8, accessed 2026-09-05.
- [Apple ML Research — Exploring LLMs with MLX and the M5 GPU](https://machinelearning.apple.com/research/exploring-llms-mlx-m5) — MXFP4 on Apple Silicon, accessed 2026-09-05.
- [mlx-community/gemma-4-12B-it-qat-assistant-nvfp4](https://huggingface.co/mlx-community/gemma-4-12B-it-qat-assistant-nvfp4) — 238MB draft/assistant model, accessed 2026-09-05.
- [AEON-7/Gemma-4-12B-it-AEON-Abliterated-MLXFP4](https://huggingface.co/AEON-7/Gemma-4-12B-it-AEON-Abliterated-MLXFP4) — 9.3GB, 6.64 bpw mixed mxfp4/mxfp8, accessed 2026-09-05.
- [lmstudio-community/gemma-4-26B-A4B-it-MLX-4bit](https://huggingface.co/lmstudio-community/gemma-4-26B-A4B-it-MLX-4bit), [mlx-optiq.com/docs/gemma-4](https://mlx-optiq.com/docs/gemma-4) (14.9GB OptiQ-4bit) — accessed 2026-09-05.
- [ml-explore/mlx issue #3393](https://github.com/ml-explore/mlx/issues/3393) — 128-expert quantized MoE garbage output on base-M4 (10-core GPU), works on M3 Ultra; marked Closed, fix status unverified here — accessed 2026-09-05.
- [mlx-community/Qwen3-4B-Instruct-2507-4bit](https://huggingface.co/mlx-community/Qwen3-4B-Instruct-2507-4bit) — accessed 2026-09-05.
- [Sarvam AI — Open-Sourcing Sarvam 30B and 105B](https://www.sarvam.ai/blogs/sarvam-30b-105b) — code-mixed/Hinglish training claim, no MLX path found, accessed 2026-09-05.
- [Airavata](https://ai4bharat.github.io/airavata/), [aigrants.in Hindi SLM guide](https://aigrants.in/topics/open-source-small-language-models-for-hindi-3) — accessed 2026-09-05.
- [Ollama — now powered by MLX on Apple Silicon (preview)](https://ollama.com/blog/mlx) — accessed 2026-09-05.
- [mlx-openai-server](https://github.com/cubist38/mlx-openai-server), [mlx-textgen](https://pypi.org/project/mlx-textgen) — MLX + Outlines structured-output prior art, accessed 2026-09-05.
- mlx_lm.server ignores `response_format` — search-sourced finding, accessed 2026-09-05, not independently reproduced by running the server in this pass.
