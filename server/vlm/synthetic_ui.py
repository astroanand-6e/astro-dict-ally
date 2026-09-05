"""Generates a fake UI screenshot in-process (PIL), so grounding/tool-call
probes never need real Screen Recording TCC access (forbidden for this task —
see docs/LFM-SMOKE-TEST.md and T-055's task boundaries).

The layout is a plain window with a few labelled rectangular buttons at known
pixel coordinates, returned alongside the image so a probe can compare the
model's answer against ground truth.
"""

from dataclasses import dataclass
from typing import Dict, List, Tuple


@dataclass
class Button:
    id: str
    label: str
    box: Tuple[int, int, int, int]  # (x0, y0, x1, y1)

    @property
    def center(self) -> Tuple[int, int]:
        x0, y0, x1, y1 = self.box
        return ((x0 + x1) // 2, (y0 + y1) // 2)


# Fixed, deterministic layout — the ground truth every probe is scored against.
BUTTONS: List[Button] = [
    Button("save_btn", "Save", (40, 40, 160, 90)),
    Button("cancel_btn", "Cancel", (200, 40, 320, 90)),
    Button("delete_btn", "Delete", (360, 200, 500, 250)),
    Button("submit_btn", "Submit", (600, 400, 760, 460)),
]

CANVAS_SIZE = (800, 500)


def build_synthetic_ui(out_path: str) -> Dict:
    """Renders the fixed button layout to `out_path` (PNG) and returns a JSON-
    serializable ground-truth dict: canvas size + each button's id/label/box/
    center."""
    from PIL import Image, ImageDraw

    img = Image.new("RGB", CANVAS_SIZE, color=(235, 235, 240))
    draw = ImageDraw.Draw(img)
    for b in BUTTONS:
        draw.rectangle(b.box, fill=(70, 120, 200), outline=(20, 40, 80), width=2)
        x0, y0, x1, y1 = b.box
        tw = draw.textlength(b.label)
        draw.text((x0 + (x1 - x0 - tw) / 2, y0 + (y1 - y0) / 2 - 8), b.label, fill=(255, 255, 255))
    img.save(out_path)

    return {
        "canvas_size": CANVAS_SIZE,
        "buttons": [
            {"id": b.id, "label": b.label, "box": list(b.box), "center": list(b.center)}
            for b in BUTTONS
        ],
    }


def button_by_id(button_id: str) -> Button:
    for b in BUTTONS:
        if b.id == button_id:
            return b
    raise KeyError(button_id)
