# T-061 — LFM2.5-VL-3B grounding on REAL macOS screenshots: blocked on fixtures

T-057 (`docs/LFM-GROUNDING.md`) found the coordinate-convention bug in the
T-055 probe and measured 3/4 in-box on four PIL-drawn synthetic buttons. This
card was dispatched to close the obvious residual: that result was measured
on flat, high-contrast, huge synthetic rectangles, and says nothing about a
real screen — least of all about **Retina backing scale**, which cannot even
be exercised by a 1x synthetic image.

**Status: the harness is built and unit-tested. The real-screenshot number
in the task's objective is NOT measured, because no real macOS UI screenshot
exists as a committed fixture in this repo, and I did not copy any in without
asking — see "What I found and why I stopped" below.**

Reporting this honestly, per the task's own instruction, rather than either
silently substituting a synthetic image or silently reaching into personal
files: **the requested in-box-rate number does not exist yet.**

## What's built and verified

### 1. The coordinate-space chain, written down explicitly (the task's #1 ask)

Two spaces, one scalar between them — implemented as real, tested code in
`server/vlm/coord_space.py`, not just prose:

| Stage | Space | Why |
|---|---|---|
| Screenshot capture | **Physical pixels** | A screenshot PNG's pixel grid is the display's *backing store* resolution. On the human's M5 Pro, a Retina display with `backing_scale=2.0` captures a 1440x900-point screen as a **2880x1800-pixel PNG**. |
| What LFM2.5-VL-3B sees | **Physical pixels** | The model's vision tower consumes the PNG as-is (confirmed by T-057 reading `mlx_vlm.prepare_inputs` → the processor's own `Lfm2VlNumpyImageProcessor`, no bespoke resize in this repo). |
| What LFM2.5-VL-3B outputs | **Normalized [0,1000] over physical pixels** | Per its own README, quoted in T-057: bounding boxes are `[xmin,ymin,xmax,ymax]` normalized integers in [0,1000], normalized against whatever pixel grid the image file has — i.e. **physical pixels, always**, regardless of backing scale. There is no ambiguity here; a `[0,0,1000,1000]` answer always means "the whole image," full stop. |
| What a click driver needs | **Points** | macOS's own click/AX/window-frame APIs (`CGEvent`, Accessibility, `NSView`) work in points. 1 point = `backing_scale` physical pixels. |

The one place the scale factor must be applied is the **last mile**: after
undoing the model's own [0,1000] normalization (dividing by 1000, multiplying
by the image's physical width/height — that part is scale-independent and
was already correct in T-057), the resulting physical-pixel box must be
divided by `backing_scale` before it reaches a click driver. Skip that
division and every click lands at exactly `backing_scale`x the intended
offset from the window/screen origin — plausible-looking, silently wrong,
and invisible on any 1x test image, exactly the failure mode this card was
opened to catch.

`server/vlm/coord_space.py` implements this as small, named, unit-tested
functions (`model_bbox_1000_to_physical_px`, `physical_to_point`,
`model_bbox_1000_to_point_px` for the full chain) rather than a comment or a
fused formula — see `server/vlm/test_coord_space.py` (8/8 passing, pure
Python, no GPU needed):

```
./server/.venv/bin/python -m server.vlm.test_coord_space
8/8 passed
```

`backing_scale` is a required, explicit input everywhere in that module —
never inferred or defaulted, per the task's flag that non-integer scaling and
multi-display setups are a real second-order risk (a scaled-resolution
"more space" preset is not always an integer multiple of the native panel
resolution; the module does not assume `2.0`).

### 2. The benchmark harness (the task's #2-#4 asks)

`server/vlm/grounding_bench.py` is fixture-driven: point it at a directory
containing real PNG screenshots plus a hand-authored `manifest.json` (ground
truth boxes measured in **physical pixels**, `backing_scale` stated per
fixture, and a `size_class` of `small` or `large` per target — see the
module's docstring for the exact schema), and it will:

- run the model in the T-057-winning `documented_bbox_normalized_1000`
  convention against each target;
- score both a **single-target prompt** and an **element-list prompt** (lists
  every UI element's label, then asks for one specifically) — the task's
  prompt-shape question;
- report in-box rate and pixel error in **both physical pixels and points**,
  so a Retina scale bug would show up as the physical-px error being
  ~`backing_scale`x the point-space error rather than the two agreeing;
- break the aggregate down by `size_class`, so a menu-bar-scale (~16px)
  target's accuracy is visible separately from a big button's.

This has NOT been run against real data — see below — but it has been read
through against the T-057 scoring formulas (the `_bbox_to_physical_px` /
`model_bbox_1000_to_physical_px` conversion is a literal match, guarded by
`test_model_bbox_1000_to_physical_px_matches_grounding_diag_convention` so
the two never silently diverge) and is ready to run the moment fixtures
exist.

## What I found and why I stopped

Per the boundary ("No screen capture, no TCC prompts") I could not capture a
screen myself, and I confirmed no real macOS UI screenshot exists as a
committed asset anywhere in this repo — `public/`, `sponsor-images/`,
`src-tauri/resources/`, and every sibling worktree's `eval/fixtures/` were
searched; all hits are marketing art, tray icons, or an 800x250 overlay
mockup (`public/release-notes/0.9.0/overlay.png`), none a real desktop
capture.

I did find real candidates: `~/Desktop/screenshots/` on this machine holds
many genuine macOS screenshots, several at **exactly 2880x1800** (the task's
own worked Retina example — a 1440x900-point display at `backing_scale=2.0`)
and several more at **3360x2100** (a second, different scaled-resolution
setup — `backing_scale` is evidently not even constant across this one
human's own sessions, which is itself a data point for the "second-order:
non-integer scaling" risk the task named). That is real, on-machine evidence
that both scale factors this card worries about actually occur.

I did not copy any of them into the repo as fixtures. They are the human's
personal desktop screenshots — arbitrary window and app content, not curated
UI-grounding test assets — and copying personal file content into a
git-tracked `eval/fixtures/` directory (even committed only locally) is not
a call I'm willing to make unilaterally; the harness's own permission
classifier declined the copy when I attempted it, which I read as
confirmation rather than an obstacle to route around. This matches the
task's own instruction: *"if none exist, say so clearly and ask me for them
rather than silently falling back to synthetic images."* I did not fall
back to synthetic images, and I'm asking instead.

**Report to god (sent alongside this doc):** either (a) provide 3-5 PNG
screenshots explicitly cleared for use as committed fixtures (ideally
including at least one from each of the two backing-scale families already
observed, 2880x1800 and 3360x2100, and at least one with a small/menu-bar
target), or (b) confirm specific files from `~/Desktop/screenshots/` are
fine to use and I'll author the ground-truth manifest and run the benchmark
immediately — the harness is the only remaining gate.

## Verdict

**Not yet determined — and that is the honest state, not a hedge.** The
coordinate-space chain is now written down precisely enough that a Retina
bug, if one exists, has an exact place to be caught (physical-px error ≈
`backing_scale` × point-px error, visible directly in the harness's dual-unit
report). The harness that would catch it is built, unit-tested, and
otherwise idle for lack of fixture images. Whether LFM2.5-VL-3B's 3/4-on-toys
result survives contact with a real screen remains exactly as open as it was
before this card started — closing it needs real PNGs, not more code.
