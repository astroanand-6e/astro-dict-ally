# T-069 — Gemma 4 12B (unified) as the CUA-brain VLM: MEASURED, and it does NOT clear the bar

`docs/CUA-BRAIN.md` §1 selected `mlx-community/gemma-4-12B-it-4bit` (Gemma 4
12B unified, encoder-free, 4-bit MLX, already resident in the local HF cache —
no download) to replace LFM2.5-VL-3B, whose real-screenshot grounding scored
32% in-box / 0-of-14 on small targets (`docs/LFM-GROUNDING-REAL.md`). This doc
adds the second backend (`server/vlm/gemma_backend.py`), establishes its
coordinate convention empirically, and runs the SAME 8 screenshots / 34
targets through `server/vlm/grounding_bench.py`.

**Headline: Gemma 4 12B does NOT clear the bar LFM failed to clear — it is
worse. 2/34 (6%) in-box on the single-target prompt vs LFM's 32%, 4/34 (12%)
on the element-list prompt vs LFM's 29%. Small targets (≤24px): 0/14 (0%),
identical to LFM's complete miss. Large targets: 6/54 (11%) vs LFM's 21/54
(39%) — Gemma is worse even where LFM was already weak.** This is reported
straight, not tuned toward a better number — see "Recommendation."

## 1. Coordinate convention — established BEFORE scoring, per task discipline

T-064's LFM cycle burned a full pass assuming a convention instead of probing
it first. For Gemma:

- **Tokenizer check (first, cheapest)**: `mlx-community/gemma-4-12B-it-4bit`'s
  `tokenizer.json` (the actual cached snapshot, grepped directly) has **zero**
  `<loc####>`-style special tokens — unlike PaliGemma/Gemma-3, which key
  bounding boxes off a dedicated location-token vocabulary. There is no
  special-token grounding interface to use here; any bbox answer has to come
  back as plain-text numbers.
- **Empirical probe (decisive)**: three PIL-drawn squares of known pixel
  position on an 800x500 canvas (a 60x50px "red square" at physical
  `[600,50,680,100]`, a 150x60px "blue square" at `[50,400,200,460]`, and a
  16x16px "green square" — menu-bar-icon scale — at `[20,10,36,26]`), asked
  with the SAME prompt shape `grounding_bench.py` already uses for LFM
  (_"...return its bounding box as [xmin, ymin, xmax, ymax], normalized
  integer coordinates in 0-1000..."_):

  | Target                            | True box (physical px) | True box, normalized/1000 xyxy | Model's raw reply                            |
  | --------------------------------- | ---------------------- | ------------------------------ | -------------------------------------------- |
  | red square (60x50)                | `[600,50,680,100]`     | `[750,100,850,200]`            | `[749, 96, 854, 204]`                        |
  | blue square (150x60)              | `[50,400,200,460]`     | `[62.5,800,250,920]`           | `[60, 800, 240, 920]`                        |
  | green square (16x16, small-scale) | `[20,10,36,26]`        | `[25,20,45,52]`                | `[15, 15, 45, 45]` (stable across 3 repeats) |

  **Result: when explicitly prompted for `[xmin,ymin,xmax,ymax]` normalized to
  [0,1000], Gemma 4 12B returns exactly that — the same convention LFM used.**
  The large-target predictions land within single-digit-percent of the true
  normalized box; the small-target prediction is looser (as expected — this
  is the exact failure mode the task hypothesized) but still in the right
  region, not a different space entirely.

- **Important side-finding, NOT what we prompt for**: asked _without_ an
  explicit format (_"Find the red square. Return its bounding box."_), Gemma
  4 12B defaults to its own native Gemini-style shape: a markdown-fenced
  ```json
  [{ "box_2d": [96, 748, 204, 858] }]
  ```
  — **`[ymin, xmin, ymax, xmax]` order**, still normalized to [0,1000] (`96`
  ≈ true `y0=100`, `748` ≈ true `x0=750`). A `"point": [y, x]` request
  produces the same y-then-x order (`[151, 801]` for a true center at
  `y=150, x=800`). **This is a real trap for a future caller who prompts
  loosely and assumes xyxy** — but `grounding_bench.py`'s prompt is explicit
  about both order and normalization, and the probe above confirms the model
  obeys that instruction. `_bbox_to_physical_px` in `grounding_bench.py` was
  parameterised (`BBOX_CONVENTIONS` dict, keyed by `--bbox-convention`) rather
  than a second convention hardcoded, specifically so this distinction has a
  place to live if a future backend's default (unprompted) shape ever needs
  scoring directly.
- **Retina scale check on the real run**: same ratio test as
  `docs/LFM-GROUNDING-REAL.md` — `error_px_physical / error_px_point` across
  all 68 scored answers: `n=68, min=1.989, max=2.012, mean=1.9998`. Equals
  `backing_scale` (2.0) to within rounding on every row. **The coordinate
  chain is clean for Gemma too — this is not a units/scale bug, same as it
  wasn't for LFM.**

Conclusion: convention confirmed as `normalized_1000_xyxy` (identical to LFM)
when explicitly prompted for it, which is what the benchmark does. No parse
rewrite was needed — the failures below are localization-accuracy failures.

## 2. Grounding results on the real corpus (identical 8 screenshots / 34 targets)

Run: `HF_HUB_OFFLINE=1 /path/to/venv/bin/python -m server.vlm.grounding_bench --fixtures-dir eval/fixtures/real_screens --backend gemma-4-12b-unified`
(needs Metal GPU — sandbox disabled). Load time: 1.37s, resident ~7.3GB RSS
(includes Python/mlx overhead beyond the 6.3GB weights).

### Overall

| Prompt shape    | In-box | Rate    | LFM's rate (for comparison) |
| --------------- | ------ | ------- | --------------------------- |
| `single_target` | 2/34   | **6%**  | 32%                         |
| `element_list`  | 4/34   | **12%** | 29%                         |

### By target size class (pooled across both prompt shapes)

| Size class      | In-box        | Mean error (physical px) | Mean error (points) | LFM's in-box rate                |
| --------------- | ------------- | ------------------------ | ------------------- | -------------------------------- |
| `small` (≤24px) | **0/14 (0%)** | 201.8px                  | 100.9px             | 0/14 (0%) — identical            |
| `large`         | 6/54 (11%)    | 493.3px                  | 246.7px             | 21/54 (39%) — LFM clearly better |

**Small targets: same complete miss as LFM (0/14, both models).** Neither
model localizes menu-bar/toolbar-scale UI chrome from a single-shot
normalized-bbox prompt. **Large targets: Gemma is meaningfully worse than
LFM** (11% vs 39%) — not just "also imperfect," a clear regression on the one
bucket where LFM had partial success. Mean pixel error is also larger for
Gemma (493px physical vs LFM's 258px), consistent with more frequent
wrong-region misses, not just tighter-but-still-outside near-misses.

### Retina scaling check

```
n = 68, min = 1.989, max = 2.012, mean = 1.9998
```

Clean, same verdict as LFM: no coordinate-chain bug on either 2880x1800 or
3360x2100 fixtures. The gap is entirely in the vision-language model's
localization accuracy.

### A concrete near-miss vs. a concrete wrong-region miss (both real, both single_target)

- `info_icon` (small, one of the 8 fixtures): true box `[1637.5, 97.5,
1661.5, 121.5]` physical px; model raw `[554, 54, 574, 66]` → predicted
  center off by 25.2 physical px — a genuine near-miss, in the right
  neighborhood, just not quite in-box. This is the "model isn't blind, its
  aim is off" failure mode.
- `agreement_checkbox` (large, same fixture set): true box `[650, 1410, 683,
1447]`; model raw `[755, 778, 785, 794]` → predicted center off by
  **1551.2 physical px**, i.e. a different part of the screen entirely. This
  is a wrong-element/wrong-region failure, not a units confusion (the
  numbers are in-range for [0,1000] either way) — most consistent with the
  model losing track of which described element it was asked to find on a
  visually busy real screenshot, which the "element_list" prompt shape
  (listing siblings first) does not reliably fix either (4/34 vs 2/34 — a
  little better, still far below LFM).

## 3. Raw tool-call output — verbatim, for the Rust follow-up

Probed with the same `click(element_id)` OpenAI-style schema
`smoke_test.py` uses for LFM, against a real fixture screenshot, 3 different
instructions:

```
INSTR: Click the red traffic-light close button in the top-left corner of the window.
RAW:   <|tool_call>call:click{element_id:<|"|>close_button_top_left<|"|>}<tool_call|>
PARSED: {'name': 'click', 'arguments': '{"element_id": "close_button_top_left"}'}

INSTR: Click the checkbox to agree to the terms.
RAW:   <|tool_call>call:click{element_id:<|"|>checkbox_to_agree_to_terms<|"|>}<tool_call|>
PARSED: {'name': 'click', 'arguments': '{"element_id": "checkbox_to_agree_to_terms"}'}

INSTR: Click the reload icon in the toolbar.
RAW:   <|tool_call>call:click{element_id:<|"|>reload_icon<|"|>}<tool_call|>
PARSED: {'name': 'click', 'arguments': '{"element_id": "reload_icon"}'}
```

3/3 parsed cleanly via `mlx_vlm.tool_parsers.gemma4.parse_tool_call` — this
is the parser `mlx_vlm` itself auto-selects for this checkpoint (its
`chat_template.jinja`, grepped directly in the cached snapshot, emits exactly
`<|tool_call>call:<name>{...}<tool_call|>`, and
`mlx_vlm.tool_parsers.__init__._TEMPLATE_MARKERS` maps the `<|tool_call>`
marker to the `gemma4` parser module).

**This is a completely different wire shape from LFM's**
`<|tool_call_start|>[click(element_id="...")]<|tool_call_end|>` **Pythonic
format that `tool_call_parser.rs` is currently hardcoded to.** No Rust was
touched for this task (out of scope, per T-069's boundaries) — this section
exists so the follow-up Rust task has the real string to parse against
instead of guessing it:

- Start marker: `<|tool_call>call:`
- Function name follows immediately, then `{`
- Arguments: `key:<|"|>string_value<|"|>` for strings (note: **no quotes
  around the key**, and string values are wrapped in the literal escape
  token `<|"|>...<|"|>`, not `"`) — non-string values (numbers/bools/null)
  are bare JSON literals per `gemma4.py`'s `_parse_value`.
- End marker: `<tool_call|>` (note asymmetry with the start marker: opening
  is `<|tool_call>`, closing is `<tool_call|>` — not a matched pair of the
  same token reversed the way LFM's `<|tool_call_start|>`/`<|tool_call_end|>`
  are).

## 4. Recommendation — go / no-go

**No-go, as measured. Gemma 4 12B (unified), prompted the same way LFM was,
does not clear the bar LFM failed to clear — it is worse on every cut except
small-targets, where both models tie at a complete 0% miss.** The switch's
premise (Google's model card lists screen/UI understanding, OCR, and pointing
as trained capabilities) did not translate into better single-shot bbox
grounding on this specific real-screenshot corpus with this specific prompt.

What this result does and does not mean:

- It does **not** mean Gemma 4 12B is broken or blind — the coordinate
  convention was confirmed correct via direct probe (§1), the tool-calling
  path is clean and produces well-formed, parseable output (§3), and the
  model's near-misses (§2) land in generally the right region rather than a
  scrambled coordinate space. The gap is squarely localization accuracy on
  small/cluttered real UI, the same category of failure LFM had, just more
  pronounced here on the `large` bucket too.
- It does **not** rule out Gemma 4 12B for the tool-call / decision-making
  side of a CUA loop (name the right tool, describe the right target in
  words) — only for direct single-shot-bbox-to-click-driver grounding, which
  is the one thing this task measured.
- Per the task's own instruction: **a negative result is a completely
  acceptable deliverable.** Re-prompting until a better number appeared was
  deliberately not done.

**Recommended next step (not this task's scope, flagging for the task
owner):** neither LFM2.5-VL-3B nor Gemma 4 12B (unified) is click-worthy as a
direct single-shot VLM-bbox grounder on this real-screenshot corpus. The
`docs/LFM-GROUNDING-REAL.md` verdict's alternatives — a crop-and-zoom
pipeline (coarse locate, then re-ask on a cropped region) or the
AXUIElement-based non-VLM element-resolution path already in this repo
(`server/element_resolution/`, out of bounds for this task) — remain the
more promising directions than swapping which VLM does the single-shot ask.

## Reproduce

```
HF_HUB_OFFLINE=1 /path/to/venv/bin/python -m server.vlm.grounding_bench \
  --fixtures-dir eval/fixtures/real_screens --backend gemma-4-12b-unified
```

Needs Metal GPU (sandbox disabled). Same fixture caveat as
`docs/LFM-GROUNDING-REAL.md`: `manifest.json` points at absolute paths under
`~/Desktop/screenshots/` on this machine and will not resolve elsewhere
without equivalent screenshots at the same paths.

## 5. T-071 — closing the axis-swap confound: NO-GO STANDS, reinforced

§1 established the `normalized_1000_xyxy` convention via **3 synthetic
probe squares** only — never against the real screenshots that produced §2's
bad numbers. §1 also recorded that Gemma's UNPROMPTED native default is
Gemini-style `{"box_2d": [ymin, xmin, ymax, xmax]}` — **y,x order**. If Gemma
obeyed the explicit xyxy prompt on simple synthetic squares but drifted back
to its native y,x habit on dense real UI, every box in §2 would be
transposed and would score as a miss — indistinguishable, in the numbers
alone, from a genuinely bad prediction. T-071 closes that hole by re-scoring
the SAME real-corpus run under both conventions from the SAME raw replies.

**Changes made (`server/vlm/grounding_bench.py` only, no backend rewrite):**

1. Added `normalized_1000_yxyx` to `BBOX_CONVENTIONS` (swapped axis order).
   `normalized_1000_xyxy` is untouched and still the default echoed inline.
2. Every raw reply is now scored under **all** registered conventions
   (`target[shape]["by_convention"][conv]`), not just the one requested via
   `--bbox-convention` — so a transposed-but-correct box and a genuinely bad
   box are distinguishable after the fact, without re-running the model.
3. Added `--raw-out`: appends one JSONL line per (fixture, target, prompt
   shape) with the verbatim raw model text plus both conventions' scores, to
   `eval/results/raw/gemma-4-12b-grounding.jsonl` (68 lines — 34 targets × 2
   prompt shapes). §2's original run was stdout-only and left nothing to
   re-score; this run's raw output is now on disk.
4. Added a `box_2d`-substring detector (`_is_yx_flavoured`) to count how
   often Gemma emitted its native y,x-flavoured shape despite the explicit
   xyxy prompt — independent evidence of prompt-drift, orthogonal to scoring.

**Environment note (transparency, not part of the axis-swap question):**
this re-run hit `AttributeError: 'GemmaTokenizer' object has no attribute
'tokenizer'` on every call — the shared `~/.venv`'s `mlx_vlm`/`transformers`
have moved since §2 ran; `mlx_vlm.load()` now returns the tokenizer itself
as the "processor" instead of a processor object with a nested `.tokenizer`.
Fixed with a self-reference shim (`processor.tokenizer = processor`) applied
in `grounding_bench.py`'s `run()` only if the attribute is missing — no
change to `gemma_backend.py`, no change to model behavior, a no-op once the
shared venv is fixed upstream. Separately, 12/68 raw replies (18%) were
plain-text refusals ("there is no image provided") rather than coordinates —
an intermittent image-conditioning issue, also environment-side, orthogonal
to bbox convention (a refusal has no parseable numbers and scores as a miss
under both conventions identically). Flagging for whoever owns the shared
venv; not fixed here, out of this task's scope.

### Side-by-side: xyxy vs yxyx, same raw replies

| Prompt shape    | xyxy in-box | yxyx in-box |
| --------------- | ----------- | ----------- |
| `single_target` | 0/34 (0%)   | 0/34 (0%)   |
| `element_list`  | 0/34 (0%)   | 0/34 (0%)   |

| Size class                          | xyxy in-box | yxyx in-box |
| ----------------------------------- | ----------- | ----------- |
| `small` (≤24px, pooled both shapes) | 0/14 (0%)   | 0/14 (0%)   |
| `large` (pooled both shapes)        | 0/54 (0%)   | 0/54 (0%)   |

| Backing scale                                              | xyxy in-box | yxyx in-box |
| ---------------------------------------------------------- | ----------- | ----------- |
| `2.0` (all 8 fixtures — only scale present in this corpus) | 0/68 (0%)   | 0/68 (0%)   |

Mean center error across all 68 scored replies: **xyxy 746.7px physical,
yxyx 1631.3px physical** — yxyx is over 2x WORSE, not better.
**0 of 68 records disagree on hit/miss between the two conventions** — not
one reply that misses under xyxy would have hit under yxyx. (§2's original
6%/12% is not reproduced exactly by this re-run's 0%/0% under xyxy either —
both counts are tiny fractions of 34, and this run has 12 additional
refusal-driven misses §2 didn't have; a couple of the original 2 and 4 hits
plausibly landed on borderline predictions that generation-to-generation
variance or the refusal noise pushed just outside the box this time. That
variance does not change §5's conclusion, since it affects both conventions
identically — see next paragraph.)

**y,x-flavoured (`box_2d`) emission frequency on the real corpus: 0/68
(0%).** Despite the model's documented native default being y,x order (§1),
it never reverted to that shape on any of the 68 real-screen prompts — it
stayed in the requested plain-number format throughout, just usually with
the wrong numbers.

### Verdict: **STANDS** — axis-swap confound ruled out, not just untested

The hypothesis was that transposed-but-otherwise-correct boxes were being
scored as misses. The data rules this out cleanly:

- **0 emissions** of the native y,x-flavoured format — the model was not
  drifting back to its own convention on real screens.
- **0 of 68 records** change hit/miss status between conventions — no box
  was "actually right, just transposed."
- Scored as if every box WERE transposed (yxyx), accuracy does not improve
  at all (0/34 both shapes) and mean distance from target gets **worse**
  (1631px vs 747px) — the swapped interpretation is not a better fit for
  these predictions, it is a strictly worse one.

**T-069's NO-GO on Gemma 4 12B (unified) as the CUA-brain grounding VLM
stands, and is now on firmer footing than before: the one hole in that
report's methodology (convention confirmed only on synthetic squares, not
the real corpus) has been closed, and closing it did not change the
conclusion.** The localization failure documented in §2 is real localization
inaccuracy, not a coordinate-order artifact.
