# LFM2.5-VL-3B grounding diagnosis — T-057

`docs/LFM-SMOKE-TEST.md` (T-055) loaded LFM2.5-VL-3B cleanly and got a
correctly-parsed tool call, but its single grounding probe failed: asked for
the pixel center of the "Delete" button on an 800×500 synthetic UI (ground
truth `(430, 225)`), the model answered `400, 300` — suspiciously close to
the image's literal centre, `(400, 250)`. That is the signature of a model
guessing blind, and T-055 correctly flagged it as unresolved rather than
tuning until it looked good.

**Code:** `server/vlm/grounding_diag.py`, run the same way as `smoke_test.py`:

```bash
./server/.venv/bin/python -m server.vlm.grounding_diag
```

(This worktree has no `server/.venv` of its own — same worktree caveat T-055
noted — run against `/Users/anand/Github_project_portfolio/astro_dict_ally/server/.venv`,
the same `mlx-vlm==0.6.17` install.)

## Method: chase the tell in order, stop as soon as one step explains it

### 1. CONTROL — is the image arriving at all?

Asked the model to simply describe the synthetic UI, no coordinates involved:

> Describe this application window screenshot: how many buttons are there,
> what does each one say, and what colour are they? Be specific and brief.

**Raw output, verbatim:**

> There are four buttons in the application window screenshot. They are all
> blue with white text. The buttons are labeled "Save," "Cancel," "Delete,"
> and "Submit."

Correct count, correct labels, correct colour. **The image is reaching the
model and the model is genuinely looking at it.** This rules out "blind
model" / broken vision-tower / image-not-passed-through as the explanation in
one shot — the single highest-value test, run first as instructed, and it
came back clean.

### 2. Chat template — checked by reading, not re-running

`lfm_backend.py`'s `_apply_template` calls `processor.tokenizer.apply_chat_template`
(T-055 already established this is the correct call — `processor.chat_template`
is `None`, only `processor.tokenizer` has it). Reading the actual
`chat_template.jinja` in the cached snapshot confirms the template's
`parse_content` macro turns a `{"type": "image"}` content item into the
literal `<image>` token expected by the model
(`elif item is mapping and item.get("type") == "image" -> "<image>"`) —
exactly the placeholder the base model's README says
`apply_chat_template()` inserts automatically. No mismatch here: the message
structure the backend builds is the structure the template expects.

### 3. Preprocessing — checked by reading, not re-running

`lfm_backend._generate_with_metrics` calls `mlx_vlm.stream_generate(...,
image=[image_path], ...)`. Inside `mlx_vlm`, that path calls
`prepare_inputs(processor, images=image, ...)` before any generation —
i.e. the image goes through the processor's own `Lfm2VlNumpyImageProcessor`
(the class named in the snapshot's `processor_config.json`), not a
hand-rolled resize/normalize step in this repo's code. There is no bespoke
preprocessing in `server/vlm/` to be wrong; the control probe in step 1 (the
model correctly read all four labels, meaning it received full-resolution,
un-squashed text) is independent confirmation the pipeline handed the model a
readable image.

### 4. Coordinate convention — the actual answer

The base model's own README (`LiquidAI/LFM2.5-VL-3B/README.md`, cached
locally) documents its grounding format explicitly, in the layout-annotation
section: bounding boxes as `[xmin, ymin, xmax, ymax]`, **normalized integer
coordinates in [0, 1000]** — and says so in these exact words: _"same as our
grounding format."_ T-055's probe asked for a single `'x,y'` point in raw
pixel units, in English prose — a format the model was never shown is
correct, not the format its README says it uses for pointing.

`grounding_diag.py` swept three prompt/coordinate conventions across all four
synthetic buttons (Save, Cancel, Delete, Submit — not just the one Delete
probe T-055 ran), scoring each by whether the recovered point/box-centre
landed inside the true button's pixel box:

| Convention                                                        | Prompt asks for                              | Hits (in-box) |
| ----------------------------------------------------------------- | -------------------------------------------- | ------------- |
| `naive_pixel_xy` (T-055's exact wording)                          | raw pixel `'x,y'` center                     | **0/4**       |
| `normalized_1000_point`                                           | `'x,y'` normalized to 0–1000                 | **2/4**       |
| `documented_bbox_normalized_1000` (the model's own README format) | `[xmin,ymin,xmax,ymax]` normalized to 0–1000 | **3/4**       |

Raw verbatim outputs, `documented_bbox_normalized_1000` (the full JSON report
including every convention and every raw string is reproducible via the
command above; this table is the load-bearing evidence):

| target | true center (px) | raw output             | box→px               | box centre (px) | in box? | error (px) |
| ------ | ---------------- | ---------------------- | -------------------- | --------------- | ------- | ---------- |
| Save   | (100, 65)        | `[50, 80, 220, 260]`   | (40, 40, 176, 130)   | (108, 85)       | **yes** | 21.5       |
| Cancel | (260, 65)        | `[80, 120, 220, 260]`  | (64, 60, 176, 130)   | (120, 95)       | no      | 143.2      |
| Delete | (430, 225)       | `[500, 400, 650, 500]` | (400, 200, 520, 250) | (460, 225)      | **yes** | 30.0       |
| Submit | (680, 430)       | `[750, 750, 950, 930]` | (600, 375, 760, 465) | (680, 420)      | **yes** | 10.0       |

Compare that to `naive_pixel_xy`'s raw outputs on the same four buttons —
`50,30` / `160, 200` / `400, 300` (the T-055 result, reproduced identically)
/ `900,250` — no consistent relationship to any of the true centers, and (per
the task's own tell) `400,300` sits almost exactly on the image's literal
midpoint `(400, 250)`. In the documented format, by contrast, three of four
boxes are tight around their true button (10–30 px error on an 800×500
canvas, i.e. 2–6% of image height) and even the miss (Cancel) produced a
plausible-shaped box just in the wrong place, not a centre-of-canvas guess.

### 5. The documented prompt format — this is what step 4 used

Step 4's `documented_bbox_normalized_1000` prompt already _is_ the model's
documented format (asking for `[xmin, ymin, xmax, ymax]` normalized to
0–1000, per the README quote above) — there was no separate step needed.

### 6. Not reached

Steps 1–5 already explain the original failure (a convention mismatch, not a
missing capability), so the task's own stopping rule applies: no need to
escalate to a full-precision `LiquidAI/LFM2.5-VL-3B` A/B to isolate
quantization loss. That A/B remains a reasonable follow-up if someone wants
to chase the one remaining miss (Cancel) specifically, but it is not required
to answer "is this our bug or the model's" — it's ours.

## Verdict: **COORDINATE CONVENTION**

The model is not blind (control probe: correct count, correct labels, correct
colour) and the harness's chat-template and preprocessing paths check out by
inspection (both traced to the exact code/config that runs, not assumed).
T-055's naive `'x,y'` raw-pixel prompt asked LFM2.5-VL-3B for an output
format it was never trained to produce reliably; asking in the model's own
documented format (`[xmin, ymin, xmax, ymax]`, normalized to 0–1000) took
in-box accuracy from **0/4 to 3/4** on the same four targets, same image,
same model weights, same quantization. That is a large enough swing,
reproduced across four independently-positioned buttons (not tuned on one
until it looked good — this is the first and only bbox-convention prompt
tried), to call this resolved rather than "leaning negative."

The one remaining miss (Cancel, 143 px off) is a real, honestly-reported
data point: this is not "grounding is perfect once you ask right," it's
"grounding works well enough to be worth pursuing further, and the original
0/4 result was almost entirely a convention bug in the probe, not a model or
harness defect." A `cua-driver` integration should prompt LFM2.5-VL-3B for
bounding boxes in its documented normalized-1000 format (or its point
equivalent), never raw pixel `'x,y'` in English prose.

## What did _not_ need fixing

- **Image pipeline**: confirmed working by the control probe and by reading
  `mlx_vlm`'s `prepare_inputs` call path — no code change.
- **Chat template invocation**: `processor.tokenizer.apply_chat_template` was
  already correct (T-055's fix); confirmed against the actual
  `chat_template.jinja` — no code change.
- **`server/vlm/lfm_backend.py`**: no bug found in the adapter itself. The
  bug was entirely in the _prompt text_ used by the one grounding probe in
  `smoke_test.py`, which is left as-is (T-055's honest, untuned, single-try
  negative result is a valid historical artifact and should not be quietly
  rewritten). The corrected convention lives in the new, separate
  `server/vlm/grounding_diag.py` rather than mutating `smoke_test.py`.
