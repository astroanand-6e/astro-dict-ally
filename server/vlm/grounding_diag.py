"""T-057: diagnose T-055's single failed grounding probe.

T-055 asked LFM2.5-VL-3B for the pixel center of a button on an 800x500
synthetic UI and got back `400, 300` against a ground truth of `(430, 225)`
— suspiciously close to the image's literal centre, `(400, 250)`, which is
the classic signature of a model that never saw the image and is guessing
the middle. This script chases that tell in the order T-057 specifies,
stopping as soon as one step explains the failure:

  1. CONTROL — can the model describe the synthetic UI at all? If not, the
     image isn't reaching the model and every downstream result is noise.
  2. Chat template / preprocessing — already checked by reading, not running
     (see docs/LFM-GROUNDING.md §2-3): the model's own chat_template.jinja
     inserts `<image>` correctly for `{"type": "image"}` content, and
     `mlx_vlm.prepare_inputs` (called inside `stream_generate`) runs the
     image through the processor's own `Lfm2VlNumpyImageProcessor` — no
     hand-rolled resize/normalize path exists in `lfm_backend.py` to be wrong.
  3. Coordinate convention — the model's own README documents its grounding
     format as normalized integer [0, 1000] coordinates, and for OCR layout
     specifically a *bounding box* `[xmin, ymin, xmax, ymax]`, not a single
     "x,y" point. Test the naive prompt (T-055's), a normalized-point prompt,
     and the documented bbox prompt, across all 4 buttons, and score each
     convention against ground truth.

Run the same way as `smoke_test.py`:

    ./server/.venv/bin/python -m server.vlm.grounding_diag

MLX needs a real GPU — run with the sandbox disabled (see docs/LFM-SMOKE-TEST.md).
"""

import json
import re
import sys
import tempfile
from pathlib import Path
from typing import Optional, Tuple

from .lfm_backend import Lfm25VL3BAdapter
from .synthetic_ui import BUTTONS, CANVAS_SIZE, build_synthetic_ui

W, H = CANVAS_SIZE


def _point_in_box(px: float, py: float, box: Tuple[int, int, int, int]) -> bool:
    x0, y0, x1, y1 = box
    return x0 <= px <= x1 and y0 <= py <= y1


def _dist(p1: Tuple[float, float], p2: Tuple[float, float]) -> float:
    return ((p1[0] - p2[0]) ** 2 + (p1[1] - p2[1]) ** 2) ** 0.5


def _parse_numbers(text: str):
    """Pulls all integers/floats out of raw model text, in order. Robust to
    the model wrapping the answer in brackets, spaces, or stray words."""
    return [float(n) for n in re.findall(r"-?\d+(?:\.\d+)?", text)]


def _score_point(nums, target_center, box, scale_x=1.0, scale_y=1.0):
    """Interprets the first two numbers as (x, y) after applying scale
    factors (1.0 for raw pixels, W/1000 & H/1000 for normalized-1000), and
    reports both point-in-box and distance-to-center."""
    if len(nums) < 2:
        return {"parsed": None, "in_box": False, "error_px": None}
    x, y = nums[0] * scale_x, nums[1] * scale_y
    return {
        "parsed": [round(x, 1), round(y, 1)],
        "in_box": _point_in_box(x, y, box),
        "error_px": round(_dist((x, y), target_center), 1),
    }


def _score_bbox(nums, target_center, box):
    """Interprets the first four numbers as a normalized-1000
    [xmin,ymin,xmax,ymax] bbox (the model's documented format), converts to
    pixels, and checks whether its centre lands in the true box."""
    if len(nums) < 4:
        return {"parsed": None, "in_box": False, "error_px": None, "center_px": None}
    xmin, ymin, xmax, ymax = nums[:4]
    px0, py0, px1, py1 = xmin / 1000 * W, ymin / 1000 * H, xmax / 1000 * W, ymax / 1000 * H
    cx, cy = (px0 + px1) / 2, (py0 + py1) / 2
    return {
        "parsed_box_px": [round(px0, 1), round(py0, 1), round(px1, 1), round(py1, 1)],
        "center_px": [round(cx, 1), round(cy, 1)],
        "in_box": _point_in_box(cx, cy, box),
        "error_px": round(_dist((cx, cy), target_center), 1),
    }


def run() -> dict:
    report: dict = {}

    with tempfile.TemporaryDirectory() as tmp:
        image_path = str(Path(tmp) / "synthetic_ui.png")
        ground_truth = build_synthetic_ui(image_path)
        report["ground_truth"] = ground_truth

        adapter = Lfm25VL3BAdapter()
        adapter.load()
        report["load"] = {
            "model": adapter.name,
            "model_repo": adapter.model_repo,
            "load_time_s": round(adapter.load_time_s, 3),
        }

        # --- Step 1: CONTROL — can it see the image at all? ---
        control_instruction = (
            "Describe this application window screenshot: how many buttons "
            "are there, what does each one say, and what colour are they? "
            "Be specific and brief."
        )
        control = adapter.ground(image_path, control_instruction)
        report["control_probe"] = {
            "instruction": control_instruction,
            "raw_output": control.raw_text,
            "error": control.error,
            "latency_ms": round(control.latency_ms, 1),
        }

        # --- Step 3: coordinate-convention sweep, all 4 buttons ---
        conventions = {}

        def ask(instruction: str, max_tokens: int = 64) -> str:
            r = adapter.ground(image_path, instruction, max_tokens=max_tokens)
            return r.raw_text if not r.error else f"<ERROR: {r.error}>"

        # (a) T-055's naive prompt, verbatim wording, repeated over all targets
        naive_results = []
        for b in BUTTONS:
            instr = (
                f"This is a screenshot of a {W}x{H} pixel application window. "
                f"Find the '{b.label}' button and reply with ONLY its pixel "
                "coordinates as 'x,y' (the center of the button), nothing else."
            )
            raw = ask(instr)
            nums = _parse_numbers(raw)
            score = _score_point(nums, b.center, b.box)
            naive_results.append(
                {"target_id": b.id, "target_center": list(b.center), "raw": raw, **score}
            )
        conventions["naive_pixel_xy"] = naive_results

        # (b) normalized 0-1000 point
        norm_point_results = []
        for b in BUTTONS:
            instr = (
                f"This is a {W}x{H} pixel application window. Find the "
                f"'{b.label}' button. Reply with ONLY its centre point as "
                "'x,y', using coordinates normalized to a 0-1000 scale "
                "(x from 0=left to 1000=right, y from 0=top to 1000=bottom), "
                "nothing else."
            )
            raw = ask(instr)
            nums = _parse_numbers(raw)
            score = _score_point(nums, b.center, b.box, scale_x=W / 1000, scale_y=H / 1000)
            norm_point_results.append(
                {"target_id": b.id, "target_center": list(b.center), "raw": raw, **score}
            )
        conventions["normalized_1000_point"] = norm_point_results

        # (c) documented bbox format (README: "[xmin, ymin, xmax, ymax] are
        # normalized integer coordinates in [0, 1000], same as our grounding
        # format" — this is the model's own stated convention, not invented)
        bbox_results = []
        for b in BUTTONS:
            instr = (
                f"This is a {W}x{H} pixel application window. Find the "
                f"'{b.label}' button and return its bounding box as "
                "[xmin, ymin, xmax, ymax], normalized integer coordinates in "
                "0-1000. Reply with ONLY the bounding box, nothing else."
            )
            raw = ask(instr)
            nums = _parse_numbers(raw)
            score = _score_bbox(nums, b.center, b.box)
            bbox_results.append(
                {"target_id": b.id, "target_center": list(b.center), "raw": raw, **score}
            )
        conventions["documented_bbox_normalized_1000"] = bbox_results

        report["grounding_sweep"] = conventions

        # Per-convention accuracy summary
        summary = {}
        for name, results in conventions.items():
            n = len(results)
            hits = sum(1 for r in results if r.get("in_box"))
            summary[name] = f"{hits}/{n} in-box"
        report["accuracy_summary"] = summary

    return report


if __name__ == "__main__":
    result = run()
    json.dump(result, sys.stdout, indent=2)
    sys.stdout.write("\n")
