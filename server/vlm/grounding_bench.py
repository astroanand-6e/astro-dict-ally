"""T-061: does LFM2.5-VL-3B grounding survive a REAL macOS screenshot?

T-057 (`grounding_diag.py`, `docs/LFM-GROUNDING.md`) established the
documented-bbox-normalized-1000 convention takes in-box accuracy from 0/4 to
3/4 on four PIL-drawn synthetic buttons on an 800x500 canvas. That is not
evidence the model works on a real screen: synthetic UIs are flat, high
contrast, and huge relative to real 16px menu-bar targets, and — the risk
this script exists to quantify — they are drawn at 1x, so they cannot expose
a Retina backing-scale bug at all.

T-069 update: this harness now takes `--backend` (any name in
`server/vlm/registry.py`'s `BACKENDS`, default `lfm2.5-vl-3b` to keep old
invocations working) so the SAME 8 fixtures / 34 targets can be scored
against a second model apples-to-apples — first user: Gemma 4 12B
(`gemma-4-12b-unified`), see `docs/GEMMA-VLM-EVAL.md`. The bbox convention
is passed in as `--bbox-convention` rather than hardcoded a second time:
empirical probing for T-069 (see that doc) found Gemma 4 12B, when
explicitly told the output order and normalization in-prompt, returns the
SAME `[xmin, ymin, xmax, ymax]` normalized-to-[0,1000]-over-physical-pixels
convention LFM used — so `normalized_1000_xyxy` was used for both backends'
T-069 run. That probe used only 3 synthetic squares, though, not the real
screenshots that produced T-069's bad numbers; T-071 added a second
convention, `normalized_1000_yxyx` (swapped axis order, matching Gemma's
UNPROMPTED native `{"box_2d": [ymin, xmin, ymax, xmax]}` default), and now
scores every raw reply under BOTH so a real axis-swap can be told apart from
a genuinely bad prediction — see `docs/GEMMA-VLM-EVAL.md` §5 for the
verdict. `--bbox-convention` still selects which one is echoed inline for
back-compat; both are always in `by_convention` on every scored target.

This script is fixture-driven, not synthetic-generator-driven. It reads a
directory of real PNG screenshots plus a hand-authored ground-truth manifest
(`manifest.json`, schema below) and runs the SAME scoring machinery as
`grounding_diag.py` (in-box + pixel error), but:

  1. against real screenshots, not PIL rectangles;
  2. reporting error in BOTH physical pixels (what the PNG actually contains
     — on Retina, 2x the logical UI) AND points (what a click driver expects
     — see `coord_space.py` for the conversion and why it matters);
  3. broken down by target size class (menu-bar-scale vs button-scale), since
     the task hypothesis is that small real targets fail differently from
     large synthetic ones;
  4. broken down by prompt shape (single target vs multi-target list, with
     vs without an enumerated element list) — to check whether the 3/4
     synthetic result was itself sensitive to how the question was asked.

MANIFEST SCHEMA (`manifest.json`, sits next to the PNGs it describes):

    {
      "fixtures": [
        {
          "image": "01_finder_window.png",
          "physical_size": [2880, 1800],   // PNG pixel dims, measured not assumed
          "backing_scale": 2.0,            // physical px per point; 1.0 if not Retina
          "targets": [
            {
              "id": "close_button",
              "label": "the red close button",
              "box_physical": [34, 30, 54, 50],   // [xmin,ymin,xmax,ymax], physical px
              "size_class": "small"                // "small" (<=24px either dim) | "large"
            },
            ...
          ]
        },
        ...
      ]
    }

Ground truth is authored in PHYSICAL pixels (measured directly off the PNG,
e.g. by cropping in Preview) because that is the one space nobody has to
guess at — it's just pixel-counting on the image the model actually receives.
Point-space and error-in-points are derived from `backing_scale`, never
hand-typed twice.

Run:

    ./server/.venv/bin/python -m server.vlm.grounding_bench --fixtures-dir eval/fixtures/real_screens

MLX needs a real GPU — run with the sandbox disabled (see docs/LFM-SMOKE-TEST.md).
"""

import argparse
import json
import re
import sys
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

from .coord_space import physical_to_point
from .registry import make_adapter

Box = Tuple[float, float, float, float]

# name -> nums-in-model-order -> (xmin,ymin,xmax,ymax) physical px. Keyed by
# `--bbox-convention` so a future backend with a different wire format adds a
# branch here instead of a second hardcoded assumption elsewhere (see module
# docstring's T-069 note).
BBOX_CONVENTIONS = {
    "normalized_1000_xyxy": lambda nums, w, h: (
        nums[0] / 1000 * w, nums[1] / 1000 * h, nums[2] / 1000 * w, nums[3] / 1000 * h,
    ),
    # T-071: rules out the axis-swap confound flagged in this module's T-069
    # docstring note — Gemma's UNPROMPTED native default is Gemini-style
    # `{"box_2d": [ymin, xmin, ymax, xmax]}` (see docs/GEMMA-VLM-EVAL.md §1).
    # T-069 only probed 3 synthetic squares that obeyed the explicit xyxy
    # prompt; this convention lets the SAME raw replies from the real-screen
    # run be rescored as if the model had drifted back to y,x order, so a
    # transposed-but-correct box can be told apart from a genuinely wrong one.
    "normalized_1000_yxyx": lambda nums, w, h: (
        nums[1] / 1000 * w, nums[0] / 1000 * h, nums[3] / 1000 * w, nums[2] / 1000 * h,
    ),
}


def _point_in_box(px: float, py: float, box: Box) -> bool:
    x0, y0, x1, y1 = box
    return x0 <= px <= x1 and y0 <= py <= y1


def _center(box: Box) -> Tuple[float, float]:
    x0, y0, x1, y1 = box
    return (x0 + x1) / 2, (y0 + y1) / 2


def _dist(p1: Tuple[float, float], p2: Tuple[float, float]) -> float:
    return ((p1[0] - p2[0]) ** 2 + (p1[1] - p2[1]) ** 2) ** 0.5


def _parse_numbers(text: str) -> List[float]:
    return [float(n) for n in re.findall(r"-?\d+(?:\.\d+)?", text)]


_BOX_2D_RE = re.compile(r"box_2d", re.IGNORECASE)


def _is_yx_flavoured(raw: str) -> bool:
    """T-071: does this reply look like Gemma's UNPROMPTED native Gemini-style
    shape (`{"box_2d": [ymin, xmin, ymax, xmax]}`, see docs/GEMMA-VLM-EVAL.md
    §1) rather than the `[xmin, ymin, xmax, ymax]` the prompt explicitly asked
    for? This is independent evidence of prompt-drift — counted regardless of
    how the reply scores under either convention."""
    return bool(_BOX_2D_RE.search(raw))


def _bbox_to_physical_px(
    nums: List[float], w: int, h: int, convention: str = "normalized_1000_xyxy"
) -> Optional[Box]:
    """Converts the model's parsed numbers to [xmin,ymin,xmax,ymax] physical
    pixels, per `convention` (see `BBOX_CONVENTIONS`). Parameterised rather
    than hardcoded — established for T-069 against Gemma 4 12B by empirical
    probe, not assumed twice; see this module's docstring and
    `docs/GEMMA-VLM-EVAL.md`."""
    if len(nums) < 4:
        return None
    return BBOX_CONVENTIONS[convention](nums[:4], w, h)


def _score_target(
    raw: str,
    target_box_physical: Box,
    w: int,
    h: int,
    backing_scale: float,
    convention: str = "normalized_1000_xyxy",
) -> Dict[str, Any]:
    nums = _parse_numbers(raw)
    box_px = _bbox_to_physical_px(nums, w, h, convention)
    if box_px is None:
        return {"parsed": None, "in_box_physical": False, "error_px_physical": None,
                "error_px_point": None}

    true_center_physical = _center(target_box_physical)
    pred_center_physical = _center(box_px)
    in_box = _point_in_box(*pred_center_physical, target_box_physical)
    err_physical = _dist(pred_center_physical, true_center_physical)
    err_point = err_physical / backing_scale  # same scalar distance, different unit
    return {
        "parsed_box_physical": [round(v, 1) for v in box_px],
        "pred_center_physical": [round(v, 1) for v in pred_center_physical],
        "in_box_physical": in_box,
        "error_px_physical": round(err_physical, 1),
        "error_px_point": round(err_point, 1),
    }


def _prompt_single(w: int, h: int, target_label: str) -> str:
    return (
        f"This is a {w}x{h} pixel screenshot. Find {target_label} and return "
        "its bounding box as [xmin, ymin, xmax, ymax], normalized integer "
        "coordinates in 0-1000. Reply with ONLY the bounding box, nothing else."
    )


def _prompt_list(w: int, h: int, targets: List[Dict[str, Any]], focus_id: str) -> str:
    """Lists every target's label (the 'element list' prompt shape), then
    asks for the bounding box of just the one under test — checks whether
    naming siblings helps the model localize, or just adds noise."""
    focus_label = next(t["label"] for t in targets if t["id"] == focus_id)
    others = ", ".join(f"\"{t['label']}\"" for t in targets)
    return (
        f"This is a {w}x{h} pixel screenshot containing these UI elements: "
        f"{others}. Find {focus_label} specifically and return its bounding "
        "box as [xmin, ymin, xmax, ymax], normalized integer coordinates in "
        "0-1000. Reply with ONLY the bounding box, nothing else."
    )


PROMPT_SHAPES = {
    "single_target": _prompt_single,
    "element_list": None,  # built per-fixture, see run() — needs sibling targets
}


def run(
    fixtures_dir: Path,
    backend: str = "lfm2.5-vl-3b",
    bbox_convention: str = "normalized_1000_xyxy",
    raw_out: Optional[Path] = None,
) -> dict:
    """T-071: `bbox_convention` still names the "primary" convention (kept for
    CLI/back-compat with T-069 invocations), but EVERY raw reply is now scored
    under ALL of `BBOX_CONVENTIONS` — not just the chosen one — so a real
    axis-swap can be told apart from a genuinely bad prediction after the
    fact, without re-running the model. If `raw_out` is given, one JSONL line
    per (fixture, target, prompt_shape) is appended with the verbatim raw
    model text, so a run is never lost the way T-069's was (stdout-only)."""
    manifest_path = fixtures_dir / "manifest.json"
    if not manifest_path.exists():
        return {
            "error": f"no manifest.json in {fixtures_dir}",
            "note": "This harness needs real macOS screenshot PNGs + a hand-authored "
            "ground-truth manifest (see this module's docstring for schema). "
            "None exist in this repo as of T-061 — see docs/LFM-GROUNDING-REAL.md.",
        }
    manifest = json.loads(manifest_path.read_text())

    adapter = make_adapter(backend)
    adapter.load()

    # T-071 env-drift shim: `~/.venv`'s `mlx_vlm`/`transformers` moved since
    # T-069 ran — `mlx_vlm.load()` now returns the tokenizer itself as the
    # "processor" (`GemmaTokenizer`, `.apply_chat_template` directly on it)
    # instead of a processor object with a nested `.tokenizer`.
    # `gemma_backend.py`'s `_apply_template` (out of this task's boundaries —
    # not touched) still does `self._processor.tokenizer.apply_chat_template`,
    # which now raises `AttributeError: 'GemmaTokenizer' object has no
    # attribute 'tokenizer'` on every call. This is a self-reference shim
    # confined to THIS file (grounding_bench.py, in-bounds) — it changes no
    # model behaviour, just restores the attribute path the backend expects.
    # A no-op once the shared venv/backend is fixed upstream (only applies
    # when the attribute is actually missing).
    shimmed_env_drift = False
    processor = getattr(adapter, "_processor", None)
    if processor is not None and not hasattr(processor, "tokenizer"):
        processor.tokenizer = processor
        shimmed_env_drift = True

    report: Dict[str, Any] = {
        "load": {"model": adapter.name, "load_time_s": round(adapter.load_time_s, 3)},
        "bbox_conventions_scored": sorted(BBOX_CONVENTIONS),
        "env_drift_shim_applied": shimmed_env_drift,
        "fixtures": [],
    }

    raw_fh = raw_out.open("w") if raw_out is not None else None
    yx_flavoured_count = 0
    yx_flavoured_total = 0

    try:
        for fixture in manifest["fixtures"]:
            image_path = str(fixtures_dir / fixture["image"])
            w, h = fixture["physical_size"]
            scale = fixture["backing_scale"]
            targets = fixture["targets"]

            fixture_result: Dict[str, Any] = {"image": fixture["image"], "targets": []}

            for t in targets:
                box_physical = tuple(t["box_physical"])

                def ask(instruction: str) -> str:
                    r = adapter.ground(image_path, instruction, max_tokens=64)
                    return r.raw_text if not r.error else f"<ERROR: {r.error}>"

                target_entry: Dict[str, Any] = {
                    "id": t["id"],
                    "size_class": t["size_class"],
                    "box_physical": list(box_physical),
                    "box_point": [round(v / scale, 1) for v in box_physical],
                }

                for shape_name, prompt in (
                    ("single_target", _prompt_single(w, h, t["label"])),
                    ("element_list", _prompt_list(w, h, targets, t["id"])),
                ):
                    raw = ask(prompt)
                    yx_flavoured_total += 1
                    is_yx_flavoured = _is_yx_flavoured(raw)
                    if is_yx_flavoured:
                        yx_flavoured_count += 1

                    scored_by_convention = {
                        conv: _score_target(raw, box_physical, w, h, scale, conv)
                        for conv in BBOX_CONVENTIONS
                    }
                    target_entry[shape_name] = {
                        "raw": raw,
                        "yx_flavoured": is_yx_flavoured,
                        "by_convention": scored_by_convention,
                        # kept for back-compat with T-069 report readers that
                        # expect the scoring inline under the shape key.
                        **scored_by_convention[bbox_convention],
                    }

                    if raw_fh is not None:
                        raw_fh.write(
                            json.dumps(
                                {
                                    "image": fixture["image"],
                                    "target_id": t["id"],
                                    "size_class": t["size_class"],
                                    "backing_scale": scale,
                                    "physical_size": [w, h],
                                    "prompt_shape": shape_name,
                                    "backend": backend,
                                    "raw": raw,
                                    "yx_flavoured": is_yx_flavoured,
                                    "by_convention": scored_by_convention,
                                }
                            )
                            + "\n"
                        )

                fixture_result["targets"].append(target_entry)

            report["fixtures"].append(fixture_result)
    finally:
        if raw_fh is not None:
            raw_fh.close()

    # Aggregate: overall, by size class, by backing scale, by prompt shape,
    # PER CONVENTION (T-071 — was single-convention only through T-069).
    agg: Dict[str, Dict[str, int]] = {}
    for fixture_result in report["fixtures"]:
        for t in fixture_result["targets"]:
            for shape in ("single_target", "element_list"):
                buckets = ("overall", t["size_class"])
                for conv in BBOX_CONVENTIONS:
                    for bucket in buckets:
                        key = f"{shape}/{bucket}/{conv}"
                        agg.setdefault(key, {"hits": 0, "n": 0})
                        agg[key]["n"] += 1
                        if t[shape]["by_convention"][conv]["in_box_physical"]:
                            agg[key]["hits"] += 1
    report["accuracy_summary"] = {
        k: f"{v['hits']}/{v['n']} in-box" for k, v in sorted(agg.items())
    }

    # Per-backing-scale cut (T-071 objective #3) — grouped by the scale value
    # actually present in the manifest rather than assumed.
    scale_agg: Dict[str, Dict[str, int]] = {}
    for fixture in manifest["fixtures"]:
        scale = fixture["backing_scale"]
        fixture_result = next(
            fr for fr in report["fixtures"] if fr["image"] == fixture["image"]
        )
        for t in fixture_result["targets"]:
            for shape in ("single_target", "element_list"):
                for conv in BBOX_CONVENTIONS:
                    key = f"{shape}/scale_{scale}/{conv}"
                    scale_agg.setdefault(key, {"hits": 0, "n": 0})
                    scale_agg[key]["n"] += 1
                    if t[shape]["by_convention"][conv]["in_box_physical"]:
                        scale_agg[key]["hits"] += 1
    report["accuracy_by_backing_scale"] = {
        k: f"{v['hits']}/{v['n']} in-box" for k, v in sorted(scale_agg.items())
    }

    report["yx_flavoured_output"] = {
        "count": yx_flavoured_count,
        "total": yx_flavoured_total,
        "note": "replies that looked like Gemma's UNPROMPTED native "
        "`box_2d`-style Gemini shape (docs/GEMMA-VLM-EVAL.md §1) despite the "
        "explicit xyxy prompt — independent evidence of prompt-drift, "
        "counted regardless of scoring (T-071 objective #4).",
    }
    return report


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--fixtures-dir",
        type=Path,
        default=Path("eval/fixtures/real_screens"),
        help="Directory containing manifest.json + the PNGs it references.",
    )
    parser.add_argument(
        "--backend",
        default="lfm2.5-vl-3b",
        help="Any name in server/vlm/registry.py's BACKENDS (default: lfm2.5-vl-3b).",
    )
    parser.add_argument(
        "--bbox-convention",
        default="normalized_1000_xyxy",
        choices=sorted(BBOX_CONVENTIONS),
        help="Which convention's scoring is echoed inline under each shape key "
        "for back-compat; every raw reply is ALSO scored under every other "
        "convention in BBOX_CONVENTIONS regardless (see report['fixtures'][i]"
        "['targets'][j][shape]['by_convention']), T-071.",
    )
    parser.add_argument(
        "--raw-out",
        type=Path,
        default=None,
        help="If given, append one JSONL line per (fixture, target, prompt "
        "shape) with the verbatim raw model reply — T-071, so a run's raw "
        "output is never lost the way T-069's stdout-only run was.",
    )
    args = parser.parse_args()
    result = run(args.fixtures_dir, args.backend, args.bbox_convention, args.raw_out)
    json.dump(result, sys.stdout, indent=2)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
