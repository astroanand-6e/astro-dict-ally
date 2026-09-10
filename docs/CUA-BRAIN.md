# CUA brain model pick — T-039

Recommending the local vision-language model (VLM) to sit behind Clicky's `cua-driver`
skill (Phase 5 of the Clicky→Astro integration, see
`~/Desktop/Clicky-Astro Integration Plan.md`). Astro is fully on-device; **no cloud
model is proposed anywhere below.**

## 1. What "Gemma 4 24B" actually resolves to

The user asked for "a gemma 4 24b style model, or the same." There is no 24B Gemma 4
variant. Checked directly (Google's own model card, `ai.google.dev/gemma/docs/core`,
and the local HF cache) — **Gemma 4 is real** (released April 2, 2026, Apache-2.0,
encoder-free, native image+audio+text), shipped in five sizes:

| size    | params                              | notes                                |
| ------- | ----------------------------------- | ------------------------------------ |
| E2B     | 2.3B effective (5.1B w/ embeddings) | edge/mobile                          |
| E4B     | 4.5B effective (8B w/ embeddings)   | edge/mobile                          |
| **12B** | 11.95B dense                        | "unified" encoder-free architecture  |
| 26B A4B | 27B total / 4B active (MoE)         | server-leaning                       |
| 31B     | 30.7B dense                         | closest to the user's "24B" ballpark |

The 31B dense and 26B MoE variants are **not** in the local HF cache and are not
already-quantized in `mlx-community` at the time of writing — pulling either would be a
fresh multi-GB download, out of scope per the task boundaries (research only, no
fetches). The 12B is the largest Gemma-4 size **already resident on disk** in MLX
format, in three precisions (`mlx-community/gemma-4-12B-it-4bit`, `-8bit`, `-bf16`).
That local presence, not just capability, is why it is the pick below — see §3.

## 2. Comparison table

Ship quant = the smallest quant with acceptable output quality (verified project
convention for Astro's own ASR models, which run 4–8bit).

| Model                     | Params                | Ship quant       | Size on disk (this quant)                                                                             | Max context                                  | MLX support                                                                                                                                                                                                                                 | Vision quality (UI screenshots)                                                                                                                                                                         | Licence                                                                            |
| ------------------------- | --------------------- | ---------------- | ----------------------------------------------------------------------------------------------------- | -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| **Gemma 4 12B (unified)** | 11.95B dense          | 4-bit MLX        | 6.3 GB (measured, `mlx-community/gemma-4-12B-it-4bit`)                                                | 256K (262,144)                               | **Native** — `mlx_vlm.models.gemma4_unified` ships in the installed `mlx-vlm` package; already-converted 4bit/8bit/bf16 weights exist in `mlx-community`                                                                                    | Google's model card explicitly lists screen/UI understanding, OCR, chart comprehension, pointing as trained capabilities (encoder-free — image patches project straight into the LLM's embedding space) | Apache 2.0                                                                         |
| Qwen3.8-27B (dense VLM)   | 27B dense             | Q4_K_XL GGUF     | 17.9 GB (measured, `unsloth/Qwen3.8-27B-GGUF`, `mmproj-F16.gguf` present → confirmed vision-capable)  | 262K native, 1M via YaRN (per release notes) | **Not found** as a named arch in the installed `mlx-vlm` (closest existing classes are `qwen3_vl` / `qwen3_vl_moe`, unconfirmed whether they load Qwen3.8's checkpoint format) — GGUF/llama.cpp is the only path verified from this machine | Not directly tested; reviews describe it as a strong 27B-class VLM, above Gemma-4-12B on general VLM benchmarks, at ~3x the resident memory                                                             | Apache 2.0                                                                         |
| Gemma 4 31B dense         | 30.7B                 | 4-bit (would-be) | not cached; est. ~17–18 GB at 4-bit (extrapolated from the 12B's params:size ratio, **not measured**) | 256K (assumed, unconfirmed for this size)    | Unconfirmed — no `mlx-community` quant found; would need conversion or an upstream drop                                                                                                                                                     | Assumed same encoder-free vision path as 12B, unconfirmed                                                                                                                                               | Apache 2.0                                                                         |
| Gemma 4 26B A4B (MoE)     | 27B total / 4B active | 4-bit (would-be) | not cached, not estimated (MoE sizing differs from dense)                                             | 256K (assumed)                               | Unconfirmed                                                                                                                                                                                                                                 | Unconfirmed                                                                                                                                                                                             | Apache 2.0                                                                         |
| LFM2.5-VL-3B (MLX 4bit)   | 3B                    | 4-bit MLX        | 2.2 GB (measured, cached)                                                                             | 128,000 (measured from `config.json`)        | Native — `mlx_vlm.models.lfm2_vl`                                                                                                                                                                                                           | Small-model UI-reading quality untested here; LiquidAI markets it for lightweight agent/vision tasks, not frontier accuracy                                                                             | LFM Open License (custom, permissive for most commercial use — not OSI Apache/MIT) |

## 3. Recommendation

**Primary: Gemma 4 12B (unified), MLX, 4-bit — `mlx-community/gemma-4-12B-it-4bit`.**

Reasoning:

- It is the real, current answer to "Gemma 4 ~24B-class" — the actual 31B/26B siblings
  exist but aren't locally staged and pulling one is out of scope for this task; the
  12B is the largest Gemma-4 tier that costs zero additional download.
- **Context is the hard gate**, not vision quality: Phase 5's own numbers are ~10,900
  tokens for the skill file + 978 for a screenshot + ~47,500 for a Finder accessibility
  tree ≈ 59,400 tokens, against a _configured_ 16,384-token window. Gemma 4 12B's
  native 256K window comfortably covers that with headroom for multi-turn tool loops —
  the real fix needed is raising the **configured** context (16,384 → e.g. 65,536),
  which is orthogonal to model choice but only pays off if the model itself can
  actually use that many tokens. Gemma 4 12B can; a short-context model would not, no
  matter how good its vision was — this is the disqualifier the task called out.
- MLX support is not aspirational — `mlx_vlm` on this machine already has the
  `gemma4_unified` architecture, and 4bit/8bit/bf16 weights are already in the HF
  cache. No conversion work, no download, no unverified architecture bring-up.
- Vision is purpose-built for exactly this job: Google's own model card lists screen/UI
  understanding, OCR, and pointing as trained capabilities — pointing in particular
  matters for a CUA that has to target click coordinates.
- Apache 2.0 — no usage-cap or field-of-use terms to check before shipping.

**Second choice: Qwen3.8-27B, GGUF, Q4_K_XL — `unsloth/Qwen3.8-27B-GGUF`.**

Take this if Gemma 4 12B's UI-reading accuracy proves insufficient in practice.
Reasoning: it's a real step up in raw capability (27B dense vs. 12B dense, reviews put
it above Gemma-4-12B on general VLM benchmarks) and it's already fully downloaded on
this machine (Q4_K_XL, 17.9 GB, mmproj included) with a matching 262K context — so no
extra fetch is needed to try it either. It loses to Gemma 4 12B on two counts: (1) no
confirmed native MLX path was found for this specific checkpoint (would run via
llama.cpp/GGUF instead — Astro already has a GGUF runtime in `transcribe-cpp` for ASR,
so the plumbing exists, but it's a second inference engine to keep warm rather than
reusing whatever serves Gemma 4), and (2) at ~2.8x Gemma 4 12B's resident size, it
eats far more of the machine's unified memory budget for a task (screenshot + AX-tree
reading) that Gemma 4 12B's model card says it's explicitly trained for.

## 4. Memory arithmetic

The task specifies an **M4 MacBook Pro** as the target; this development machine is
actually an M5 Pro / 48 GB (confirmed via `system_profiler`), so the sizes below are
what would need to fit on the _target_ hardware, not this one. M4-family unified
memory ships at 16, 24, 32 GB (base M4) or 24/48 GB (M4 Pro) or 48/64/128 GB (M4 Max).

Astro's existing resident ASR weight, per the task's own measured figure: **5.18 GB**
(code-switch model; the on-disk HF cache copy measured here is 4.8 GB — the 5.18 GB
figure is the task's stated _resident_ number, likely reflecting a different loaded
precision than the cached download, so it is treated as authoritative for "already
resident" arithmetic below rather than re-derived).

| Config            | Gemma 4 12B 4-bit weights | + Astro ASR (5.18 GB) | + KV cache @ ~60K ctx (est., see caveat) | Total         | Fits?                                                                                                         |
| ----------------- | ------------------------- | --------------------- | ---------------------------------------- | ------------- | ------------------------------------------------------------------------------------------------------------- |
| M4, 16 GB         | 6.3 GB                    | 11.5 GB               | +2–4 GB (rough)                          | ~13.5–15.5 GB | Tight — no other apps, no margin. Not recommended.                                                            |
| M4/M4 Pro, 24 GB  | 6.3 GB                    | 11.5 GB               | +2–4 GB                                  | ~13.5–15.5 GB | Comfortable, ~8–10 GB free for OS + Astro app + other tools.                                                  |
| M4 Pro/Max, 48 GB | 6.3 GB                    | 11.5 GB               | +2–4 GB                                  | ~13.5–15.5 GB | Plenty of headroom; could run the 8-bit Gemma 4 12B (12 GB) instead for better fidelity and still fit easily. |

KV-cache caveat (flagged, not confidently computed — see §5): Gemma 4 uses a mixed
local/global attention pattern (`sliding_window: 1024` for most layers, a smaller
subset of global layers holding the full context) rather than every one of its 48
layers caching the full 60K-token context. A naive "full dense attention" KV estimate
for 60K tokens across all 48 layers would come out to a implausible ~20+ GB, which
does not match how Gemma-family sliding-window architectures actually behave in
practice — so that number is not used here. The "+2-4 GB" placeholder above is a rough
order-of-magnitude guess for the global-layer subset only; it has not been verified
against real runtime memory profiling and should be measured empirically (e.g.
`mlx_lm.server` with `--max-tokens` and a real 60K-token prompt) before treating any
of these totals as load-bearing for hardware selection.

**Bottom line:** on any M4 config with ≥24 GB unified memory, Gemma 4 12B (4-bit) and
Astro's ASR model can both be resident simultaneously with room to spare. The base
16 GB M4 is not a safe target for running both at once.

## 5. What could not be verified

- **Exact KV-cache footprint at ~60K tokens** for Gemma 4 12B — not measured at
  runtime; the config-file numbers (`head_dim: 256`, `num_key_value_heads: 8`,
  `sliding_window: 1024`, a separate `global_head_dim: 512` for the global-attention
  layers) imply a local/global split that makes a precise byte-count nontrivial
  without running it. Treated as an estimate only, flagged above.
- **Whether `mlx-vlm`'s `qwen3_vl` / `qwen3_vl_moe` architecture classes actually load
  a Qwen3.8-27B checkpoint** — no `mlx-community` MLX conversion of Qwen3.8-27B was
  found in the local cache or via search, so this was not testable here. Qwen3.8-27B's
  only confirmed-working path on this machine is GGUF/llama.cpp.
- **Real-world UI-screenshot accuracy, head-to-head** — neither Gemma 4 12B nor
  Qwen3.8-27B was actually run against a screenshot in this task (boundaries were
  research/write-up only, no execution). The vision-quality claims above are sourced
  from Google's and Qwen's own release material and third-party review summaries, not
  from a local eval run against Clicky's actual screenshots.
- **Gemma 4 26B A4B and 31B dense**, sizing and MLX/vision support — neither is
  locally cached; figures for the 31B row in §2 are extrapolated from the 12B's
  params-to-size ratio, not measured, and are called out as such in the table.
- **`astro-code-switch-0.5_7.9B`'s exact resident (loaded) memory** — the task states
  5.18 GB; the on-disk HF cache measured here is 4.8 GB. Used the task's figure per
  above; did not independently re-derive it from the model's own config.

## 6. T-070 follow-up — where the "configured 16,384-token window" actually lives

T-070 (wiring Gemma 4 12B in as the Rust-side CUA brain, `gemma_engine.rs`)
was told to raise this doc's "configured 16,384-token window" to 65,536.
**Searched this repo directly for that setting — it does not exist as code
anywhere in `src-tauri/` or `server/`.** `grep -rn "16384\|16_384\|context_window\|n_ctx\|context_length"` across both trees returns nothing but this
doc's own prose and `docs/PERCEPTION-DESIGN.md`'s citation of it. The 16,384
figure traces back to `~/Desktop/Clicky-Astro Integration Plan.md` (Phase
5's own planning numbers, outside this repo and outside `docs/`) describing
the _upstream_ `cua-driver`/`clicky-astro` skill's assumed context budget,
not a literal `max_tokens`/`n_ctx`/context-window field either side of this
codebase declares. `server/vlm/gemma_backend.py`'s `max_tokens` parameter
(default 128) is output-token budget for `generate`/`stream_generate`, a
different axis from input context window, and is not this setting either.

**Nothing was changed in `server/` or elsewhere to "raise" this number** —
there is nothing in this repo to raise. Gemma 4 12B's actual usable window is
its own native 262,144-token limit (`docs/CUA-BRAIN.md` §2), which
`server/vlm/gemma_backend.py`'s `mlx_vlm.load`/`generate` calls already use
by default (no truncating wrapper around it exists in this repo either).
If a real input-context cap needs to be enforced against Gemma specifically,
that would be new code, not an existing default to edit — flagging for
whoever owns `server/vlm/` next, since `server/` is out of this task's
boundaries.

**T-090 update:** that per-engine constant now does exist as code —
`src-tauri/src/managers/cua_agent/budget.rs::context_window_for` — and both
values are measured from each model's own cached `config.json`
(`text_config.max_position_embeddings`): LFM2.5-VL-3B is 128,000 (not the
phantom 16,384 above), Gemma 4 12B is 262,144, matching §2's table.

## References

- [Gemma 4 model card](https://ai.google.dev/gemma/docs/core/model_card_4)
- [Google Gemma 4 12B: Encoder-Free Multimodal Model](https://datanorth.ai/news/google-releases-gemma-4-12b)
- [Google announces open Gemma 4 model with Apache 2.0 license](https://9to5google.com/2026/04/02/google-gemma-4/)
- [Qwen3.8-27B: Vision, 262K Context & Apache 2.0](https://sutopo.com/qwen-38-27b-vision-262k-context/)
- [Qwen3.8-27B GitHub](https://github.com/AlibabaCloud-Official/Qwen3.8-27B)
- Local HF cache (`~/.cache/huggingface/hub`) and installed `mlx-vlm` package
  (`~/.venv/lib/python3.13/site-packages/mlx_vlm/models/`), inspected directly on this
  machine.
- `~/Desktop/Clicky-Astro Integration Plan.md` (Phase 5 token measurements).
