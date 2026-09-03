# Evaluating Perplexity's `lily` — T-047

**Headline: `lily` requires Apple GPU family 10 or later (M5 and newer) — the target M4
MacBook Pro is Apple GPU family 9. It will not run on our target hardware, full stop.**
Everything below this line is "inspiration only," per the task's own instruction for
that case; §5 gives the verdict.

Sources: [`perplexityai/pplx-garden/lily`](https://github.com/perplexityai/pplx-garden/tree/main/lily)
(README, fetched 2026-09-03), general `pplx-garden` repo description, Hugging Face/model
listings for `Qwen3.6-35B-A3B`, and Apple's own GPU-family-to-chip mapping. The `x.com`
announcement link in the dispatch (`AravSrinivas/status/2095264908762140823`) returned
**HTTP 402 Payment Required** when fetched — X is evidently paywalled/blocked through
this environment's egress path, exactly as the dispatch anticipated. Nothing below relies
on that post; every claim is sourced from the repo and third-party model documentation
instead.

## 1. What is `lily`, exactly?

A single-purpose **inference *server***, not a general engine and not a model. Its own
README states it plainly: "A small Metal inference server for one checkpoint:
Qwen3.6-35B-A3B converted to MLX affine 4-bit weights." It is not meant to serve any
model you point it at — it validates the exact architecture and quantization layout of
that one checkpoint at load time and refuses anything else (dense variants, BF16, GGUF,
AWQ, GPTQ, int8, fp8 are all explicitly listed as unsupported).

- **License:** Apache-2.0 (confirmed in the repo).
- **Maturity:** Has documented benchmark-report dates (`2026-09-01: MLX 0.31.2`,
  `2026-09-02: MLX 0.32.2`) and build instructions (`cargo build --release --locked`,
  Rust 1.92 pinned via `rust-toolchain.toml`), which reads as an actively-maintained
  internal tool being open-sourced, not a demo. The README gives no explicit statement
  of "this runs Perplexity's production traffic" or "this is a research toy" — that
  framing is not stated either way; treat "used at Perplexity in some capacity" as
  plausible but unconfirmed.
- **Who it's for:** Developers who specifically want to self-host this one Qwen
  checkpoint on very recent Apple Silicon and are fine with a stripped-down API. It is
  explicitly not a drop-in replacement for a general local-inference server like
  `mlx_lm.server` or `llama.cpp`'s server — it does one job.

## 2. Does it run on Apple Silicon? — the gate

Yes, but only on the newest tier. The README states the requirement directly:

> Apple GPU family 10 or later (M5 and newer); macOS 26 or later for Metal tensor
> operations.

Apple's own chip-to-GPU-family mapping: M1 → Apple7, M2 → Apple8, M3 → Apple9, **M4 →
Apple9**, M5 → Apple10. So `lily` requires strictly newer hardware than an M4 — it needs
the M5 generation's GPU (per Apple's M5 launch material, a new-generation 10-core GPU
with a per-core Neural Accelerator, "over 4x peak GPU compute vs. M4," and Metal 4's
tensor-compute kernels, which is presumably why `lily` gates on that family number:
Metal 4's tensor ops are the mechanism it relies on, not a version-string formality).

Astro's stated target is an **M4 MacBook Pro**. `lily` is CUDA-free (it's Metal-only,
the opposite problem) but it is **M5-and-later-only** — it will not build a usable
runtime path on the actual target machine. That disqualifies it as a deployable engine
for Astro today, independent of anything else in this document.

## 3. What is worth stealing architecturally (regardless of adoption)

Three things stood out as concrete, portable ideas — not just "it's fast":

- **Validate the exact checkpoint at load time, then refuse everything else.** `lily`
  checks the loaded weights' architecture and quantization layout against the one
  checkpoint it supports and rejects anything else outright, rather than attempting to
  "just load whatever and hope." Our own `HttpAsrClient`/model-loading code already does
  a version of this for expected file sizes (see `hf_expected_size_mb` checks in
  `settings.rs`'s ASR model defaults) — `lily`'s stricter "wrong quant layout = hard
  refusal, not a silent misbehavior" stance is worth holding as the bar for the MLX-VLM
  brain server we're about to build for CUA (T-039/`docs/CUA-BRAIN.md`), rather than
  letting a wrong-precision checkpoint load and produce subtly bad tool calls.
- **A tiny, fixed-size LRU cache of decode states, keyed on prefix match.** The README:
  "the server keeps a fixed two-entry LRU cache of decode states," reused whenever a new
  request's tokens are a prefix of a cached one. This is a cheap, load-bearing trick for
  exactly our shape of CUA loop: the system prompt / tool schema portion of each MCP
  turn is large and repeats near-verbatim turn over turn (the same accessibility-tree
  schema, the same tool list), while only the tail (the latest screenshot description or
  tool result) changes. A small prefix-keyed KV-state cache in our own MLX VLM server
  would save real recompute on every CUA step without needing a general-purpose
  prompt-caching subsystem.
- **A deliberately narrow API surface as a safety design, not just a scope cut.**
  `lily` rejects sampling parameters, streaming, tools, multimodal content, and
  speculative decoding outright — it would rather 400 a request than silently ignore an
  unsupported field. For a local server that's going to be driven by our own MCP
  client (not third-party callers), that same discipline — reject unknown/unsupported
  request shapes loudly rather than degrade silently — is worth carrying into whatever
  thin serving layer eventually sits in front of the Gemma 4 12B brain, in the same
  spirit our `server/asr/serve_http.py` and `http_asr_client.rs` already apply to ASR.

None of this requires touching `lily`'s code — these are patterns, and were evaluated by
reading the README's stated behavior, not by running the server.

## 4. The model, if there is one — `Qwen3.6-35B-A3B`

There is one, and it's a real model independent of `lily`'s harness:

| Property | Value | Source |
|---|---|---|
| Architecture | Sparse MoE — 35B total params, 3B active per token; hybrid Gated DeltaNet + Gated Attention | Model listings (Qwen3.6 release material) |
| Context | 262,144 native, extensible to ~1,010,000 via YaRN | Model listings |
| Vision | Native — ships with a vision encoder for unified multimodal (text/image/video) reasoning | Model listings |
| License | Apache-2.0 | Model listings, matches `lily`'s own license |
| Quantizations available | MLX 4-bit (`mlx-community`/`unsloth` conversions), GGUF, NVFP4 (Nvidia) among others | HuggingFace listings |
| Multilingual | Marketed generally as covering "100+ languages and dialects" | General Qwen3.x release material |
| Hindi/Gujarati code-switch | **No specific claim found.** General multilingual breadth is claimed; nothing found calling out Indic-language handling specifically, and nothing at all about intra-utterance code-switching (text or speech) for this model | Search — see §6 |

**Two separate disqualifiers for our CUA-brain use case, on top of the hardware gate:**

1. **`lily`'s own API strips vision out.** Even though the underlying `Qwen3.6-35B-A3B`
   checkpoint is natively multimodal, `lily`'s serving contract explicitly rejects
   "multimodal content" — so *as served by lily*, the model is text-only. A CUA brain
   that has to read UI screenshots cannot use `lily` as the front door to this model at
   all, regardless of the hardware question. You'd have to serve the checkpoint some
   other way (e.g. `mlx_vlm`) to get its vision path back, which brings hardware back
   into scope on ordinary terms rather than `lily`'s M5-only requirement.
2. **`lily` rejects `tools`.** Our CUA loop needs the brain to emit MCP tool calls
   (`click`, `type_text`, etc. — see `docs/CUA-RUNTIME.md` §1). `lily`'s minimal chat
   endpoint has no `tools` parameter and explicitly rejects requests that try to use one.
   That alone rules `lily` itself out as the brain's serving layer even setting aside
   the vision and hardware points.

**Versus Gemma 4 12B (T-039's pick):** Gemma 4 12B is smaller (12B dense vs. 35B
total/3B active MoE — roughly comparable *active* compute per token, though Gemma's
weights are all resident whereas MoE keeps most of Qwen's 35B parked unless routed to),
already resident on this machine in `mlx-community` MLX quantizations with a confirmed
working `mlx_vlm` architecture class, and — critically — was picked in `CUA-BRAIN.md`
specifically because it works today, on the target hardware, through a serving path
(`mlx_vlm`) that supports vision and can be driven by a normal MCP-calling client. Qwen
3.6-35B-A3B is a legitimate, larger, Apache-2.0 model with a bigger native context — on
paper, if it could be served with its vision path and tool-calling intact on M4 hardware,
it would be worth a real bake-off against Gemma 4 12B. But that "if" is doing all the
work: the one artifact this task was asked to evaluate (`lily`) cannot get there on our
hardware or through its own API contract, so no such bake-off is enabled by anything in
this repo today.

## 5. Verdict

**Not applicable, as an inference engine or as a way to run this model.** `lily` gates
on Apple GPU family 10+ (M5 and newer) — the target M4 MacBook Pro cannot run it — and
even setting hardware aside, its API contract rejects both multimodal content and tool
calls, both of which the CUA brain role requires. **Take inspiration only**, and only
for the serving-layer patterns in §3 (strict checkpoint validation at load, a small
prefix-keyed decode-state cache, a narrow/loud API surface) — apply those to whatever
MLX-VLM server ends up fronting Gemma 4 12B, not to `lily`'s own code or model. This
does not change T-039's answer: **Gemma 4 12B (MLX, 4-bit) remains the pick** for the
CUA brain.

## 6. What I could not verify

- **Actual throughput/latency numbers.** The README references benchmark report dates
  (MLX 0.31.2, 0.32.2) but the specific tokens/sec or latency figures live in separate
  benchmark documentation files not retrieved in this task (boundaries: no cloning, no
  running anything).
- **The `x.com/AravSrinivas` announcement's content.** The URL in the dispatch returned
  HTTP 402 Payment Required through this environment's fetch path — could not read
  Perplexity's own framing/claims about `lily` or the model from that post. Everything
  above is sourced from the repo and third-party model documentation instead, per the
  dispatch's own contingency instruction.
- **Whether `Qwen3.6-35B-A3B` has been evaluated on Hindi/Gujarati specifically, or on
  any code-switching benchmark.** General "100+ languages" marketing claims were found;
  no Indic-specific evaluation or code-switch claim for this exact model was found in
  the search performed for this task. Note there are separate, smaller Qwen-family
  fine-tunes (e.g. a `Qwen3-TTS-0.6B` Indic LoRA fine-tune) that do claim Indic-language
  support, but those are different models entirely, not `Qwen3.6-35B-A3B`.
- **Whether `lily`'s exact-checkpoint pin
  (`mlx-community/Qwen3.6-35B-A3B-4bit` @ a specific commit hash cited in its README)
  matches any MLX 4-bit conversion already resident on this machine or in
  `mlx-community`** — not checked against the local HF cache; out of scope since `lily`
  is disqualified on hardware/API grounds regardless.
- **Whether `lily` is genuinely used in Perplexity's own production serving path**, or
  is a smaller internal/research tool being open-sourced — the README doesn't say
  either way, and no independent confirmation was sought (would require the blocked
  announcement post or other sourcing outside this task's scope).

## 7. Addendum — the second link (`x.com/ModelScope2022/status/2095039252228678071`)

**Could not identify what this post says or refers to.** X returned HTTP 402 Payment
Required for this URL too, same as the `AravSrinivas` link in §0. Every mirror/alternate
route tried also failed:

- `vxtwitter.com` and `fxtwitter.com` mirrors of the same status — 403 Forbidden, and
  `fxtwitter.com` in particular redirects straight back to the blocked `x.com` URL.
- `nitter.net` — returned a cease-and-desist notice dated 2026-08-25: X Corp. forced
  Nitter's shutdown a week before this post was made, so no Nitter mirror exists for it
  at all.
- General web search for ModelScope announcements dated around this post — nothing
  found matching the date.

One fact *is* derivable without reading the post: X/Twitter status IDs are Snowflake
IDs with an embedded timestamp. Decoding `2095039252228678071` against X's known
Snowflake epoch (1288834974657 ms, 2010-11-04) gives **2026-09-02 06:40:56 UTC** — about
15 hours before the `AravSrinivas` `lily` post in §0 (`2095264908762140823` decodes to
2026-09-02 21:37:37 UTC) and about 8 days after ModelScope's own well-documented
`Qwen3.8-Flash-Next` "countdown" post (`2092205351068184771` decodes to 2026-08-25
11:00:01 UTC, matching that model's confirmed 2026-08-25/26 release). So this is
**a different, later post than the Qwen3.8-Flash-Next announcement** — not the same
tweet re-surfacing.

Beyond that timestamp, nothing about this post's actual content could be confirmed. What
I checked and ruled out or left open:

- **Qwen3.8-Flash-Next** (Alibaba's Qwen4-preview architecture, 125B-A6B hybrid
  Gated-DeltaNet/sparse-attention MoE with a 51B-parameter hashed n-gram table, Qwen
  Community License 1.0) — released 2026-08-25/26, confirmed via multiple independent
  sources (Alibaba Cloud's own blog, HuggingFace, GitHub `QwenLM/Qwen3.8-Flash-Next`).
  Community MLX conversions exist for Apple Silicon (4/6/8-bit, from third parties like
  `pipenetwork` and `Vontra` — not an official ModelScope/Qwen MLX release), but even
  the smallest (4-bit, ~163 GB) is far outside any M4 MacBook Pro configuration's
  unified memory (M4 tops out at 128 GB in the Max tier, and Astro's target is a more
  modest M4 Pro-class machine per earlier tasks' own arithmetic in `docs/CUA-BRAIN.md`
  §4). Its release date (Aug 25/26) also doesn't match the Sept 2 post being asked
  about, so this is very unlikely to be the referent even setting size aside.
- **`Qwen3.6-35B-A3B`** — already covered in §4 above (this is the same model `lily`
  itself serves); released 2026-04-16, nowhere near Sept 2.
- **`Qwen3.8-Max`** — Alibaba's largest flagship (2.4T params, 1M context), announced
  2026-08-03. Cloud-only by its nature (2.4T params has no realistic on-device story);
  also doesn't match the Sept 2 date.
- No ModelScope-branded (as opposed to Qwen-branded) model or engine release dated
  2026-09-01/02 was found anywhere in general search, Alibaba Cloud's own blog index, or
  GitHub.

**Conclusion for this addendum: I do not know what this specific post announces.**
Everything checked above is a plausible nearby Alibaba/Qwen release that does NOT match
the post's timestamp and is presented as ruled-out context, not as a guess at the
answer — per the dispatch's explicit instruction not to present the nearest plausible
release as if it were confirmed. If this needs resolving, it likely requires either (a)
someone with working X access reading the post directly, or (b) a specific
ModelScope/Qwen announcement dated 2026-09-02 surfacing later via a source this search
didn't reach.
