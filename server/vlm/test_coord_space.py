"""Unit tests for `coord_space.py`. Pure math, no model/GPU needed — run with
plain python, no sandbox override required:

    ./server/.venv/bin/python -m server.vlm.test_coord_space
"""

from .coord_space import (
    ScaleFactor,
    box_physical_to_point,
    model_bbox_1000_to_physical_px,
    model_bbox_1000_to_point_px,
    physical_to_point,
    point_to_physical,
)


def test_scale_factor_rejects_nonpositive() -> None:
    for bad in (0.0, -1.0, -2.5):
        try:
            ScaleFactor(bad)
        except ValueError:
            continue
        raise AssertionError(f"ScaleFactor({bad}) should have raised")


def test_physical_to_point_retina_2x() -> None:
    scale = ScaleFactor(2.0)
    # The task's own worked example: 2880x1800 physical <-> 1440x900 points.
    assert physical_to_point(2880, 1800, scale) == (1440.0, 900.0)


def test_point_to_physical_is_inverse() -> None:
    scale = ScaleFactor(2.0)
    x, y = 123.0, 456.0
    px, py = point_to_physical(x, y, scale)
    rx, ry = physical_to_point(px, py, scale)
    assert (round(rx, 6), round(ry, 6)) == (x, y)


def test_non_retina_scale_is_identity() -> None:
    scale = ScaleFactor(1.0)
    assert physical_to_point(500, 300, scale) == (500.0, 300.0)


def test_non_integer_scale_1_5x() -> None:
    # Second-order risk the task calls out explicitly: scaled-resolution
    # setups are not guaranteed to be an integer multiple.
    scale = ScaleFactor(1.5)
    assert physical_to_point(300, 150, scale) == (200.0, 100.0)


def test_box_physical_to_point() -> None:
    scale = ScaleFactor(2.0)
    box = (100.0, 200.0, 300.0, 400.0)
    assert box_physical_to_point(box, scale) == (50.0, 100.0, 150.0, 200.0)


def test_model_bbox_1000_to_physical_px_matches_grounding_diag_convention() -> None:
    # Same formula grounding_diag.py's _score_bbox used (T-057) — a regression
    # guard so this module and that one never silently diverge.
    box = model_bbox_1000_to_physical_px(500, 400, 650, 500, 800, 500)
    assert box == (400.0, 200.0, 520.0, 250.0)


def test_model_bbox_1000_to_point_px_full_chain() -> None:
    # A model answer of the whole normalized image (0,0,1000,1000) on a
    # 2880x1800 physical / 1440x900 point Retina screenshot must resolve to
    # exactly the point-space screen bounds — this is the one number a
    # Retina scale bug would get wrong silently.
    box = model_bbox_1000_to_point_px(0, 0, 1000, 1000, 2880, 1800, ScaleFactor(2.0))
    assert box == (0.0, 0.0, 1440.0, 900.0)


def _run_all() -> None:
    tests = [v for k, v in globals().items() if k.startswith("test_") and callable(v)]
    failures = []
    for t in tests:
        try:
            t()
        except AssertionError as e:
            failures.append((t.__name__, str(e)))
    for name, msg in failures:
        print(f"FAIL {name}: {msg}")
    print(f"{len(tests) - len(failures)}/{len(tests)} passed")
    if failures:
        raise SystemExit(1)


if __name__ == "__main__":
    _run_all()
