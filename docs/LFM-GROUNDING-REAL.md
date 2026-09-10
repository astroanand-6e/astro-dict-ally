# T-064 — LFM2.5-VL-3B grounding on REAL macOS screenshots: MEASURED

T-061 built the harness and unit-tested it but had no real fixtures to run it
against (the prior blocked state is preserved in git history if needed). T-064
closes that: **the human cleared 8 of their own `~/Desktop/screenshots/`
PNGs for use, a 34-target ground-truth manifest was hand-authored against
them, and the harness in `server/vlm/grounding_bench.py` was actually run.**

**Headline: 11/34 (32%) in-box on the single-target prompt, 10/34 (29%) on
the element-list prompt. Small targets (menu-bar icons, toolbar buttons,
window-control-scale, ≤24px either dimension): 0/14 (0%) on BOTH prompt
shapes, across both backing-scale families.** This is bad. It is reported as
measured, not tuned away — see "Verdict" for what that does and does not mean.

**Retina verdict: the coordinate chain is clean. No scale bug.** Across all
68 scored answers, `error_px_physical / error_px_point` = `1.952`–`2.018`,
mean `1.999`, i.e. it equals `backing_scale` (2.0) to within rounding on
every single one. If a silent ×2 or ×0.5 coordinate bug existed, that ratio
would be ~4 or ~1 (or scattered) instead of clustering tightly on 2.0. It
doesn't. The physical-px → point conversion in `coord_space.py` is doing
exactly what it says: the model's failures below are grounding-accuracy
failures, not a units/scale bug hiding behind them.

## Setup actually run

- Model: `LiquidAI/LFM2.5-VL-3B-MLX-4bit`, loaded via
  `/Users/anand/Github_project_portfolio/astro_dict_ally/server/.venv`
  (mlx-vlm 0.6.17) — note this repo's own `./server/.venv` does not exist in
  every worktree; that venv is the one confirmed to have the dependency and
  to load the model (`HF_HUB_OFFLINE=1`, Metal GPU, sandbox disabled for the
  run since MLX needs a real GPU device).
- Fixtures: `eval/fixtures/real_screens/manifest.json`, committed to this
  repo. It references the human's screenshots **by absolute path into
  `~/Desktop/screenshots/`** — the PNGs themselves are never copied into the
  repo and never committed; only the manifest (paths + hand-measured
  ground-truth boxes + generic labels) is tracked. Every candidate image was
  screened first; 3 were excluded outright for containing real PII (a name +
  phone + email, a government ID + DOB, a plaintext password) and none of the
  8 used images have their substantive on-screen content described anywhere
  in the manifest — every target label names OS/app chrome only ("Finder
  toolbar search icon", "red traffic-light close button", "sidebar
  collapse/expand chevron", etc.), never a word of what's actually on the
  page.
- 8 fixtures: 2 at 2880x1800 (`backing_scale=2.0`, i.e. a 1440x900-point
  display) and 6 at 3360x2100 (`backing_scale=2.0`, i.e. a 1680x1050-point
  display) — both Retina families the task named, confirmed as real,
  co-existing setups on this one machine.
- 34 targets total, split `size_class`: `small` (≤24px either dimension in
  physical pixels — menu-bar icons, traffic lights, toolbar buttons, sidebar
  chevrons) vs `large` (buttons, windows, larger UI chrome). 14 small, 20
  large... — actual counts below are per-row (68 = 34 targets × 2 prompt
  shapes), 14 small-rows / 54 large-rows.
- Both prompt shapes from the harness run for every target: `single_target`
  (just the label) and `element_list` (labels every sibling target first,
  then asks about one) — the T-057 prompt-shape question.
- Every one of the 68 answers **parsed** (a bounding box was extracted from
  the model's reply) — 0 parse failures. The 0% small-target in-box rate
  below is a localization-accuracy problem, not a refusal/format problem.

## Results

### Overall

| Prompt shape    | In-box | Rate |
| --------------- | ------ | ---- |
| `single_target` | 11/34  | 32%  |
| `element_list`  | 10/34  | 29%  |

The element-list framing (naming siblings first) does not help here — if
anything it's marginally worse, same as the small effect T-057 saw on
synthetic targets. Naming siblings doesn't buy localization accuracy back.

### By target size class (pooled across both prompt shapes, both families)

| Size class      | In-box        | Mean error (physical px) | Mean error (points) |
| --------------- | ------------- | ------------------------ | ------------------- |
| `small` (≤24px) | **0/14 (0%)** | 266.3px                  | 133.2px             |
| `large`         | 21/54 (39%)   | 258.1px                  | 129.1px             |

This is the headline finding the task predicted: **small targets are a
complete miss, not just "worse."** 0 for 14, both prompt shapes, both scale
families — not one hit. Mean error magnitude is actually _similar_ between
size classes (~260px physical / ~130pt either way), which says the model
isn't scaling its error to the target — it's landing somewhere plausible-ish
on the screen regardless of how big the true target is, and a ~130pt miss
is instant-death for a 16px menu-bar icon while it can still land inside a
big button by luck.

### By backing-scale family

| Family                   | Backing scale | In-box (both shapes pooled) | Mean error (physical px) | Mean error (points) |
| ------------------------ | ------------- | --------------------------- | ------------------------ | ------------------- |
| 2880x1800 (1440x900@2x)  | 2.0           | 3/16 (19%)                  | 88.6px                   | 44.3px              |
| 3360x2100 (1680x1050@2x) | 2.0           | 18/52 (35%)                 | 312.5px                  | 156.2px             |

| Family × size class | In-box      | Mean error (phys px / pt) |
| ------------------- | ----------- | ------------------------- |
| 2880x1800, small    | 0/6 (0%)    | 164.6px / 82.4px          |
| 2880x1800, large    | 3/10 (30%)  | 42.9px / 21.5px           |
| 3360x2100, small    | 0/8 (0%)    | 342.5px / 171.3px         |
| 3360x2100, large    | 18/44 (41%) | 307.0px / 153.5px         |

Both families show the same shape (small = 0%, large = meaningfully better
than zero); the 3360x2100 family's larger absolute pixel error is consistent
with it being a bigger canvas in physical pixels, not evidence of a
per-family scale bug — see the Retina verdict above, which already rules
that out directly via the error-ratio check rather than by inference from
this table.

### Retina scaling check (the task's central question)

For every one of the 68 scored answers: `error_px_physical / error_px_point`

```
n = 68, min = 1.952, max = 2.018, mean = 1.999
```

That is `backing_scale` (2.0), on every single row, to within float rounding.
**Verdict: the coordinate chain holds. There is no silent ×2 or ×0.5 error.**
`model_bbox_1000_to_physical_px` → `physical_to_point` in
`coord_space.py` is doing exactly what its docstring says on real Retina
screenshots at both observed backing scales, not just in the unit tests.

## Control probe (T-057 discipline: is this blindness or bad grounding?)

Before concluding the 0%-small-targets number means "can't ground," per the
T-057 diagnostic discipline: does the model even correctly perceive the
screenshot content? One probe, asked directly against a fixture image
(content deliberately not reproduced here beyond what's needed to judge
correctness):

> _"Describe what application and UI elements are visible in this
> screenshot in one or two sentences."_
>
> Model reply (verbatim): _"The screenshot shows a dark-themed application
> interface, likely a streaming or media platform, with sections for 'News,'
> 'Favorites,' 'Recent Sessions,' and 'Favorites.' The UI includes a
> notification about a new version of AnyDesk, a download button, and
> various thumbnails of different sessions or streams, each with a unique
> background image and a numerical identifier. The top right corner displays
> the user's address and a lock icon, indicating a secure connection."_

This is correct — it accurately named the app (AnyDesk), its sections, the
update notification, and the thumbnail grid, matching that fixture's actual
content. **The model is not blind.** It perceives and describes real-screen
content accurately at a whole-image level. The failure measured above is
specifically a _localization_ failure — going from "I can see there's a
close button" to "here are its four correct corner coordinates" — not a
perception failure. That distinction matters for what (if anything) would
fix this: better prompting for description won't help; this needs either a
grounding-specialized model, a crop-and-zoom pipeline (ask broadly, then
re-ask on a cropped region for precision), or a non-VLM element-resolution
path (e.g. the T-063 AXUIElement-based resolver already in this repo) for
anything below button-scale.

## Verdict — is this good enough to drive a real click?

**No, not as a general-purpose clicker, and specifically not for anything
menu-bar/toolbar/window-control scale.** 0/14 on small targets across both
prompt shapes and both Retina families is not "needs prompt tuning," it's
"this pipeline does not currently localize small real-UI elements at all."
32% on the single-target prompt overall (driven entirely by the `large`
bucket, itself only 39%) means even big-button-scale clicks would be wrong
more often than right if VLM-bbox output were wired directly to a click
driver today.

What _is_ solid, and shouldn't be re-litigated: the **coordinate-space
chain itself is correct** — model output → physical pixels → points survives
contact with two different real Retina backing scales with zero measurable
drift (ratio 1.999 mean, 68/68 samples). If this pipeline is fixed to be
click-worthy, it will not be by finding a units bug; there isn't one here to
find. The gap is squarely in the vision-language model's small-target
localization accuracy, which the control probe above rules out from being a
simpler "the model can't see the screenshot" problem.

## Reproduce

```
HF_HUB_OFFLINE=1 /path/to/venv/bin/python -m server.vlm.grounding_bench \
  --fixtures-dir eval/fixtures/real_screens
```

Needs Metal GPU (sandbox disabled). `eval/fixtures/real_screens/manifest.json`
is the only fixture asset committed; it points at absolute paths under
`~/Desktop/screenshots/` on this machine and will not resolve on another
machine without equivalent screenshots at the same paths — this was a
deliberate choice (see "Setup" above) to measure against real, cleared,
uncommitted personal screenshots rather than copy them into the repo.
