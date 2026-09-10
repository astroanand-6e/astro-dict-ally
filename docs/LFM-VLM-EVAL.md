# LFM VLM evaluation — T-051

Can a Liquid AI LFM vision-language model replace Gemma 4 12B (`docs/CUA-BRAIN.md`,
T-039) as Astro's CUA brain, so brain + ASR both fit a base 16 GB M4? Verifying the
proposal honestly, not assuming it.

## 0. Correcting the starting assumption

The task's recollection was that the LFM/LFM2-VL family is entirely sub-2B (~450M and
~1.6B). **That is half right — there is a third, larger member that is the only one
worth evaluating here.** Liquid AI ships three vision-language sizes:

| Model                                          | Params | Vision encoder        | Text backbone |
| ---------------------------------------------- | ------ | --------------------- | ------------- |
| LFM2-VL-450M (deprecated) / **LFM2.5-VL-450M** | 450M   | SigLIP2 Base (86M)    | LFM2-350M     |
| LFM2-VL-1.6B / **LFM2.5-VL-1.6B**              | 1.6B   | SigLIP2 So400M (400M) | LFM2-1.2B     |
| **LFM2.5-VL-3B**                               | 3.1B   | SigLIP2 NaFlex (400M) | LFM2.5-2.6B   |

Everything below evaluates **LFM2.5-VL-3B**, because the 450M and 1.6B model cards
(checked directly on Hugging Face) list **no tool/function-calling support and no
ScreenSpot/grounding benchmark at all**, and the 1.6B card's supported-language field
reads literally `"English"` — none of the three requirements this task is scored on
(tool calling, UI grounding, multilingual) are met by the two smaller sizes. LFM2.5-VL-3B
is the only member of the family that is a real candidate, and it happens to already be
the one flagged (unevaluated) in `docs/CUA-BRAIN.md` §2's table. This doc supersedes
that row with a full evaluation.

## 1. Can it ground a UI? (the decisive question)

**Yes — with a real number, not a marketing claim.** LiquidAI's own model card and blog
post for LFM2.5-VL-3B report **ScreenSpot-v2** scores (accuracy on locating the correct
click target from an instruction, across an 1,272-sample set of mobile/desktop/web
screenshots):

| ScreenSpot-v2 split | LFM2.5-VL-3B |
| ------------------- | ------------ |
| Desktop             | 78.7         |
| Mobile              | 81.2         |
| Web                 | 82.2         |

It also reports **RefCOCO-avg 87.9** (referring-expression grounding — up from 57.1 in
the prior LFM2-VL-3B release per Liquid's own comparison, a stated 30-point jump from
"scaling synthetic grounding data").

This is a stronger evidence position than Gemma 4 12B currently has in
`docs/CUA-BRAIN.md`: that doc's Gemma 4 12B row cites only the model card's prose
("screen/UI understanding, OCR, pointing" listed as trained capabilities) with **no
ScreenSpot number** — a targeted search here for "Gemma 4 12B ScreenSpot" turned up
nothing published. So on this specific axis, LFM2.5-VL-3B is the only one of the two
candidates with a real, cited GUI-grounding benchmark result. That doesn't mean it
grounds _better_ than Gemma 4 12B (no head-to-head exists), only that its grounding
claim is falsifiable and Gemma 4 12B's currently isn't.

Caveat: ScreenSpot-v2 is single-target "where is X" grounding on largely consumer
app screenshots, not the same as OSWorld/WebArena-style long-horizon task success —
no OSWorld, WebArena, or VisualWebBench number was found for any LFM2-VL/LFM2.5-VL
size in searches across Liquid's blog, HF model cards, or third-party benchmark sites.
Multi-step agentic-task success (not just single-glance pointing accuracy) remains
unverified for this family.

## 2. Licence

**Confirmed: NOT Apache-2.0.** It is the **LFM Open License v1.0** ("LFM1.0"), fetched
and quoted directly from the LICENSE file shipped in the locally-cached
`LiquidAI/LFM2.5-VL-3B-MLX-4bit` repo:

- **Grant** (§2–3): perpetual, worldwide, royalty-free copyright + patent licence to
  use, reproduce, modify, and distribute — "including the Commercial Use limitation
  set forth in Section 5."
- **The threshold** (§1, §5): `"Threshold" shall mean annual revenue of 10 million
United States dollars ($10,000,000) or more.` §5(a): `The rights granted under this
License for Commercial Use are conditioned upon You or Your Legal Entity not
exceeding the Threshold.` §5(b): `Any Commercial Use of the Work or a Derivative
Work by a Legal Entity that exceeds the Threshold is not licensed under this
Agreement.`
- **Non-profit carve-out** (§5(c)): the threshold doesn't apply to a qualified
  501(c)(3)-equivalent's non-commercial/research use.
- **Redistribution** (§4): must include the licence text, mark modified files, retain
  attribution/NOTICE — Apache-style conditions, not a blocker.

**Does it constrain shipping in Astro?** Only if Astro (or whatever legal entity
ships it) crosses $10M/yr in revenue — at that point the Commercial Use grant for this
model _specifically_ ends and a separate commercial licence from Liquid AI would be
needed; nothing here caps unit volume, user count, or field of use below that
threshold. This is a real, structural difference from Gemma 4 12B's Apache-2.0 (no
revenue gate at all) and must be tracked as a standing condition, not a one-time check,
if this model ships.

## 3. Tool calling

**Yes — real structured tool calls, not prose-only, with a published benchmark.**
LFM2.5 models (including the VL-3B) use `<|tool_call_start|>...<|tool_call_end|>`
special tokens wrapping a **Pythonic function-call** representation (a Python list of
calls), with tool schemas supplied as a JSON object in the system prompt — the model
card documents the full define→call→execute→respond loop. LFM2.5-VL-3B's blog reports
text-only tool benchmarks: **ToolSandbox 59.5%**, **BFCL V4 32.5%** (both stated as
improvements over the prior LFM2-VL-3B).

Fit against `docs/AGENT-LOOP.md`'s design: the loop needs an `InferenceEngine::generate`
that accepts converted `ToolSchema`s and returns something the loop can parse as a tool
call. LFM2.5-VL-3B's Pythonic-list-between-special-tokens format is **not** the same
wire format Gemma 4 assumes (unconfirmed here, but Gemma models generally use a
JSON-object tool-call convention) — whichever model is picked, the harness-side parser
in `mcp_client.rs`/the turn loop needs to speak that model's specific tool-call syntax.
This is a real integration cost, not a blocker, and is symmetrical: Gemma 4 12B's own
tool-call format was not verified in `docs/CUA-BRAIN.md` either (that doc doesn't
address tool-calling format for either model — see §5 there).

## 4. MLX weights — ready today

**Yes, ready-to-load MLX weights exist today, from Liquid AI directly, and they are
already resident on this machine's HF cache** — confirmed by directory listing, not
supposition:

```
~/.cache/huggingface/hub/models--LiquidAI--LFM2.5-VL-3B-MLX-4bit/   (2.2 GB on disk, measured)
```

`config.json` inside declares `"architectures": ["Lfm2VlForConditionalGeneration"]`,
`"model_type": "lfm2_vl"`, and a native `"quantization": {"bits": 4, "group_size": 64}`.
`mlx_vlm.models.lfm2_vl` is installed in this machine's venv
(`~/.venv/lib/python3.13/site-packages/mlx_vlm/models/lfm2_vl/lfm2_vl.py`) alongside
the matching `transformers` model class — this is a first-party, native MLX
architecture, not a converter/LEAP-SDK bring-up path. The `mlx-community` org also
independently hosts 4/5/6/8-bit and bf16 conversions for both the 1.6B and 450M sizes.
**This clears the bar `docs/CUA-BRAIN.md` set for Gemma 4 12B** ("already-converted
weights, no conversion work, no download").

`text_config.max_position_embeddings: 128000` — 128K native context, half of Gemma 4
12B's 256K but comfortably above Phase 5's measured ~59,400-token worst case (skill
file + screenshot + Finder AX tree) cited in `docs/CUA-BRAIN.md` §3.

## 5. Memory arithmetic — does the 16 GB tier actually become safe?

`docs/CUA-BRAIN.md`'s existing table for Gemma 4 12B on a 16 GB M4:

|                               | Gemma 4 12B (4-bit)                                  |
| ----------------------------- | ---------------------------------------------------- |
| Brain weights                 | 6.3 GB                                               |
| + ASR (5.18 GB)               | 11.5 GB                                              |
| + KV cache @ ~60K ctx (rough) | +2–4 GB                                              |
| **Total**                     | **~13.5–15.5 GB**                                    |
| Fits 16 GB?                   | "Tight — no other apps, no margin. Not recommended." |

Substituting LFM2.5-VL-3B (4-bit, 2.2 GB measured):

|                                                                                              | LFM2.5-VL-3B (4-bit)                                                                                    |
| -------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| Brain weights                                                                                | 2.2 GB                                                                                                  |
| + ASR (5.18 GB)                                                                              | 7.4 GB                                                                                                  |
| + KV cache @ ~60K ctx (rough, smaller model → smaller per-layer KV, not separately measured) | +1–3 GB (scaled down from Gemma's estimate; **not measured**, same caveat as T-039)                     |
| **Total**                                                                                    | **~8.4–10.4 GB**                                                                                        |
| Fits 16 GB?                                                                                  | **Yes, with real headroom** — ~5.5–7.5 GB free for macOS + Astro's own app + any other resident process |

**The swap does what the task asked: it turns the 16 GB tier from "flagged unsafe" to
plausibly safe**, not merely "a smaller number." ~6 GB of headroom on a 16 GB machine
is a materially different risk profile than ~1–2 GB. The KV-cache portion of this
estimate inherits the same unmeasured-at-runtime caveat T-039 flagged for Gemma 4 12B —
it has not been profiled with `mlx_lm.server` against a real 60K-token prompt for
either model, so treat the exact GB figures as directional, not load-bearing.

This is the one number that would most change the picture if wrong: if 128K-context
attention on the 3B model has a much steeper KV curve than assumed (e.g. if it lacks
Gemma 4's sliding-window trick and pays full dense KV per layer), the "+1-3 GB" line
could be understated. That was not checked against LFM2.5-VL-3B's attention config in
this task.

## 6. Code-switching / Indic

**Mixed, and the pattern from T-039/T-047 partially repeats, but not entirely.**
LFM2.5-VL-3B's model card (fetched directly) lists a **named** supported-language set:
`English, Arabic, Chinese, French, German, Italian, Japanese, Korean, Portuguese,
Spanish, Vietnamese, Thai, Indonesian, Hindi, Russian, Polish`. **Hindi is explicitly
named** — unlike the vague "200+ languages" claims flagged as red flags in prior tasks,
this is a short, specific, auditable list rather than a marketing headline. That is a
genuine improvement in evidence quality over the pattern T-039/T-047 called out.

However:

- **Gujarati is not in the list.** No Gujarati support, named or implied, was found
  anywhere in Liquid's documentation.
- **No code-switching evidence exists for any language, including Hindi.** Nothing
  found — not the blog, not the model card, not third-party benchmark write-ups —
  demonstrates or even claims Hindi-English (or any) intra-sentence code-switching
  performance. The named-language list is a multilingual claim, not a code-switch
  claim, and Astro's own stated need (per the task framing and prior T-039/T-047 docs)
  is specifically code-switching, which this does not address. So the specific pattern
  ("every 'multilingual' claim turns out to have zero Indic-specific or code-switch
  evidence") holds for the code-switch axis even though it doesn't hold for the
  bare-Hindi-inclusion axis.
- The smaller LFM2.5-VL-450M/1.6B model cards (checked directly) list **only English**
  — the Indic language support is specific to the 3B size, reinforcing §0's point that
  only the 3B is a real candidate.

## 7. What could not be verified

- **OSWorld / WebArena / VisualWebBench / any multi-step agentic-task benchmark** for
  any LFM2-VL/LFM2.5-VL size — not found anywhere searched. Only single-glance
  grounding (ScreenSpot-v2, RefCOCO) is evidenced; multi-turn tool-use-to-completion
  on real GUI tasks is unproven for this family, same as it is (separately) unproven
  for Gemma 4 12B in `docs/CUA-BRAIN.md`.
- **Hindi-English or Gujarati code-switching** — no evidence found either way beyond
  the named-language list; treat as unproven, not merely "probably fine because Hindi
  is on the list."
- **KV-cache footprint at ~60K–128K context, measured** — same caveat T-039 flagged
  for Gemma 4 12B; scaled down here from that document's rough estimate, not
  independently profiled at runtime for this model's specific attention architecture.
- **Head-to-head UI-reading accuracy against Gemma 4 12B on Clicky's actual
  screenshots** — neither model was run in this task (research/write-up only, per
  boundaries); ScreenSpot-v2 numbers exist for LFM2.5-VL-3B and don't exist (found) for
  Gemma 4 12B, but that asymmetry in _published evidence_ is not the same as an
  asymmetry in _real-world accuracy_ on Clicky's own screenshots and AX trees.
- **Tool-call wire-format compatibility with `docs/AGENT-LOOP.md`'s `InferenceEngine`
  trait** — the Pythonic-special-token format is documented for LFM2.5, but no
  side-by-side check was done against whatever format Gemma 4 12B or the loop's
  `ToolSchema::from_mcp` conversion assumes; likely needs a model-specific parser
  either way.
- **Whether LFM2.5-VL-3B's grounding numbers hold on high-resolution, information-dense
  screenshots** (Clicky's real macOS screenshots are likely higher-res / more
  information-dense than ScreenSpot-v2's mobile-heavy sample mix) — ScreenSpot-Pro
  exists as a harder, high-res-focused benchmark and no LFM2.5-VL score on it was
  found in this search.

## Verdict

**VIABLE ONLY FOR THE 16GB TIER.**

The single fact that decides it: **LFM2.5-VL-3B is the only member of the LFM family
with any tool-calling, grounding-benchmark, or multilingual evidence at all — the two
smaller sizes (450M, 1.6B) have none of the three — and at 2.2 GB (4-bit, MLX,
already resident on this machine) versus Gemma 4 12B's 6.3 GB, it is the one change
that turns `docs/CUA-BRAIN.md`'s "13.5–15.5 GB, not recommended" 16 GB-M4 arithmetic
into roughly "8.4–10.4 GB, real headroom."** It does not replace Gemma 4 12B outright:
Gemma 4 12B has 2x the context (256K vs 128K), Apache-2.0 with no revenue gate, and
(per its model card's prose, though unbenchmarked here) a stronger general-VLM
capability level expected from a 12B dense model versus a 3B one. LFM2.5-VL-3B is the
correct pick specifically for the 16 GB base-M4 tier where Gemma 4 12B was already
flagged unsafe — not a universal replacement across all tiers.

## References

- [LFM2-VL: Efficient Vision-Language Models (Liquid AI blog)](https://www.liquid.ai/blog/lfm2-vl-efficient-vision-language-models)
- [LFM2.5-VL-3B: A Better and Faster Vision-Language Model for the Edge (Liquid AI blog)](https://www.liquid.ai/blog/lfm2-5-vl-3b)
- [LFM2.5-VL-3B model card (Hugging Face)](https://huggingface.co/LiquidAI/LFM2.5-VL-3B)
- [LFM2-VL-1.6B model card (Hugging Face)](https://huggingface.co/LiquidAI/LFM2-VL-1.6B)
- [LFM Open License v1.0 / model-license docs](https://docs.liquid.ai/lfm/help/model-license)
- LICENSE file, `LiquidAI/LFM2.5-VL-3B-MLX-4bit` (local HF cache, quoted directly)
- `config.json`, `LiquidAI/LFM2.5-VL-3B-MLX-4bit` (local HF cache, quoted directly)
- Installed `mlx_vlm.models.lfm2_vl` and `transformers.models.lfm2_vl` (local venv,
  inspected directly)
- `docs/CUA-BRAIN.md` (T-039, existing Gemma 4 12B recommendation and memory table)
- `docs/AGENT-LOOP.md` (T-050, `InferenceEngine`/`ToolSchema` seam this brain must fit)
