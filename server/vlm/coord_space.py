"""T-061: the physical-pixel <-> point coordinate conversion, written down
once as a real function instead of left implicit in prompt text or driver
code. See `docs/LFM-GROUNDING-REAL.md` for the full stage-by-stage chain this
plugs into. Deterministic, unit-tested — this is the "if you find a scale/
offset correction, implement it" deliverable, not a note in a doc.

Two spaces, one scalar between them:

  PHYSICAL PIXELS — what a screenshot PNG actually contains, and what
  LFM2.5-VL-3B's vision tower actually sees. On a Retina display with
  backing scale 2.0, a 1440x900-point screen captures as a 2880x1800-pixel
  PNG. The model's documented grounding format (bounding boxes normalized
  to [0,1000], see `docs/LFM-GROUNDING.md`) is normalized against WHATEVER
  pixel grid the image file has — i.e. physical pixels, always, regardless
  of backing scale. There is no ambiguity at the model boundary; the
  ambiguity is entirely on the OUTPUT side, once you convert its [0,1000]
  answer back to real pixels and have to decide what a downstream click
  driver expects.

  POINTS — the coordinate space macOS's own APIs (CGEvent, Accessibility,
  NSView) use for click targets, window frames, and menu-bar geometry.
  1 point = `backing_scale` physical pixels. A click driver fed physical
  pixels on a 2x display will land at exactly 2x the intended offset from
  whatever origin it uses — silently plausible, silently wrong, and (per
  T-061's brief) invisible on any 1x synthetic test image.

`backing_scale` is not invented here — read it from `NSScreen.backingScaleFactor`
(or `physical_px / point_px` for a screenshot of known logical resolution) at
capture time and pass it through explicitly. This module refuses to guess it.
"""

from dataclasses import dataclass
from typing import Tuple

Box = Tuple[float, float, float, float]


@dataclass(frozen=True)
class ScaleFactor:
    """backing_scale physical pixels per point. 1.0 on non-Retina displays,
    2.0 on the common Retina case, but NOT guaranteed to be an integer or
    uniform across displays — see module docstring's "second-order" risks."""

    value: float

    def __post_init__(self) -> None:
        if self.value <= 0:
            raise ValueError(f"backing_scale must be positive, got {self.value}")


def physical_to_point(x: float, y: float, scale: ScaleFactor) -> Tuple[float, float]:
    """Physical pixel -> point. Divide; a click driver takes points."""
    return x / scale.value, y / scale.value


def point_to_physical(x: float, y: float, scale: ScaleFactor) -> Tuple[float, float]:
    """Point -> physical pixel. Multiply; the inverse of the above, useful
    for turning a known point-space UI layout into ground truth against a
    captured PNG."""
    return x * scale.value, y * scale.value


def box_physical_to_point(box: Box, scale: ScaleFactor) -> Box:
    x0, y0, x1, y1 = box
    px0, py0 = physical_to_point(x0, y0, scale)
    px1, py1 = physical_to_point(x1, y1, scale)
    return (px0, py0, px1, py1)


def model_bbox_1000_to_physical_px(
    xmin: float, ymin: float, xmax: float, ymax: float, physical_w: int, physical_h: int
) -> Box:
    """LFM2.5-VL-3B's documented format: [xmin,ymin,xmax,ymax] normalized to
    [0,1000] over the image dimensions it was actually shown, i.e. physical
    pixels (see module docstring). This is the ONLY place that normalization
    should be undone — do it once, here, not re-derived ad hoc per caller."""
    return (
        xmin / 1000 * physical_w,
        ymin / 1000 * physical_h,
        xmax / 1000 * physical_w,
        ymax / 1000 * physical_h,
    )


def model_bbox_1000_to_point_px(
    xmin: float,
    ymin: float,
    xmax: float,
    ymax: float,
    physical_w: int,
    physical_h: int,
    scale: ScaleFactor,
) -> Box:
    """The full chain a click driver actually needs: model's normalized-1000
    output -> physical pixels (undo the model's own normalization) ->
    points (undo the display's backing scale). Two independent divisions,
    kept as two named steps rather than one fused formula, so a caller can
    unit-test or log either stage in isolation."""
    physical_box = model_bbox_1000_to_physical_px(xmin, ymin, xmax, ymax, physical_w, physical_h)
    return box_physical_to_point(physical_box, scale)
