"""T-055 smoke test: load LFM2.5-VL-3B for real and prove (or disprove) it can
read a synthetic UI screenshot and emit a structured tool call.

Run from the repo root, with the venv that already has mlx-vlm installed —
NOT bare `python3` (that's miniconda and lacks it):

    ./server/.venv/bin/python -m server.vlm.smoke_test

MLX needs a real GPU. Under this harness's default bash sandbox you get
`[metal::load_device] No Metal device available`; run with the sandbox
disabled for this one command (see docs/LFM-SMOKE-TEST.md).

Prints one JSON report to stdout with load metrics + the RAW model output for
both probes (grounding and tool-call). Does not judge/tune — a malformed or
wrong answer is printed as-is; that is the whole point of the task.
"""

import json
import sys
import tempfile
from pathlib import Path

from .lfm_backend import Lfm25VL3BAdapter
from .synthetic_ui import build_synthetic_ui, button_by_id

CLICK_TOOL = {
    "type": "function",
    "function": {
        "name": "click",
        "description": "Click a UI element identified by its element id.",
        "parameters": {
            "type": "object",
            "properties": {
                "element_id": {
                    "type": "string",
                    "description": "The id of the element to click, e.g. 'submit_btn'.",
                }
            },
            "required": ["element_id"],
        },
    },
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
            "peak_rss_mb": round(adapter.load_peak_rss_mb, 1),
        }

        # --- Probe 1: grounding ---
        target = button_by_id("delete_btn")
        instruction = (
            f"This is a screenshot of a {ground_truth['canvas_size'][0]}x"
            f"{ground_truth['canvas_size'][1]} pixel application window. "
            f"Find the '{target.label}' button and reply with ONLY its pixel "
            "coordinates as 'x,y' (the center of the button), nothing else."
        )
        grounding = adapter.ground(image_path, instruction)
        report["grounding_probe"] = {
            "instruction": instruction,
            "target_id": target.id,
            "target_center": list(target.center),
            "raw_output": grounding.raw_text,
            "error": grounding.error,
            "latency_ms": round(grounding.latency_ms, 1),
            "ttft_ms": round(grounding.ttft_ms, 1) if grounding.ttft_ms else None,
            "tokens_per_sec": round(grounding.tokens_per_sec, 2),
        }

        # --- Probe 2: tool call ---
        tc_instruction = "Click the Submit button."
        tool_call = adapter.tool_call(image_path, tc_instruction, [CLICK_TOOL])
        report["tool_call_probe"] = {
            "instruction": tc_instruction,
            "tools": [CLICK_TOOL],
            "raw_output": tool_call.raw_text,
            "parsed": tool_call.parsed,
            "parse_error": tool_call.parse_error,
            "error": tool_call.error,
            "latency_ms": round(tool_call.latency_ms, 1),
            "tokens_per_sec": round(tool_call.tokens_per_sec, 2),
        }

    return report


if __name__ == "__main__":
    result = run()
    json.dump(result, sys.stdout, indent=2)
    sys.stdout.write("\n")
