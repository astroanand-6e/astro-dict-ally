"""The harness's small tool surface — read-only, safe, exercised by the loop.

Boundary (task brief): no shell execution, no filesystem writes outside
`eval/results/harness/` (the transcript/meta writers own that, not a tool —
no tool below writes anything at all), no network. Every tool here only
reads from `eval/results/` or computes over numbers already in memory.
"""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Any, Dict, List

EVAL_RESULTS_DIR = Path("eval/results").resolve()

# What an `InferenceEngine` is handed as `tools` — OpenAI-style function
# schemas, same shape `server/vlm/*_backend.py`'s `tool_call(tools=...)`
# already expects (see `lfm_backend.py`'s docstring on the wire format).
TOOL_SCHEMAS: List[Dict[str, Any]] = [
    {
        "name": "read_eval_file",
        "description": (
            "Read a published eval result file by name (no path components — "
            "must live directly under eval/results/). Returns up to 4000 "
            "characters of its content."
        ),
        "parameters": {
            "type": "object",
            "properties": {"filename": {"type": "string"}},
            "required": ["filename"],
        },
    },
    {
        "name": "summarize_stat",
        "description": "Compute a summary statistic (mean/min/max/sum/count) over a list of numbers.",
        "parameters": {
            "type": "object",
            "properties": {
                "numbers": {"type": "array", "items": {"type": "number"}},
                "op": {"type": "string", "enum": ["mean", "min", "max", "sum", "count"]},
            },
            "required": ["numbers", "op"],
        },
    },
    {
        "name": "finish",
        "description": "Signal the run is complete with a final text answer.",
        "parameters": {
            "type": "object",
            "properties": {"text": {"type": "string"}},
            "required": ["text"],
        },
    },
]

TOOL_NAMES = {t["name"] for t in TOOL_SCHEMAS}

_SAFE_NAME_RE = re.compile(r"^[A-Za-z0-9_.\-]+$")


class ToolValidationError(Exception):
    """A policy rejection: unknown tool, missing/malformed arguments, or an
    unsafe filename. Distinct from a tool *execution* error — this is the
    Python analogue of `policy.rs`'s `validate_before_call` returning
    `Err(RejectionReason)` before the call ever reaches the tool."""


def validate_before_call(name: str, arguments: Dict[str, Any]) -> None:
    """Raises `ToolValidationError` if `name`/`arguments` should never be
    executed. Structural only (right tool, right required keys, safe path) —
    same "reject before you even try" discipline `turn_loop.rs` applies via
    `ToolCallPolicy::new(...).validate_before_call` before any `mcp.call_tool`."""
    if name not in TOOL_NAMES:
        raise ToolValidationError(f"unknown tool {name!r}")

    if name == "read_eval_file":
        filename = arguments.get("filename")
        if not isinstance(filename, str) or not filename:
            raise ToolValidationError("read_eval_file requires a non-empty 'filename' string")
        if not _SAFE_NAME_RE.match(filename) or "/" in filename or ".." in filename:
            raise ToolValidationError(f"unsafe filename {filename!r}")
    elif name == "summarize_stat":
        numbers = arguments.get("numbers")
        op = arguments.get("op")
        if not isinstance(numbers, list) or not numbers:
            raise ToolValidationError("summarize_stat requires a non-empty 'numbers' list")
        if op not in ("mean", "min", "max", "sum", "count"):
            raise ToolValidationError(f"unknown op {op!r}")
    elif name == "finish":
        if "text" not in arguments:
            raise ToolValidationError("finish requires a 'text' field")


def execute(name: str, arguments: Dict[str, Any]) -> str:
    """Runs an already-validated call. Never raises for a business-logic
    miss (e.g. file not found) — that comes back as a `tool_result` with an
    error string, same as `turn_loop.rs` folding a real `McpError` into
    `ToolCallOutcome::Err` rather than aborting the run."""
    if name == "read_eval_file":
        filename = arguments["filename"]
        path = (EVAL_RESULTS_DIR / filename).resolve()
        if EVAL_RESULTS_DIR not in path.parents and path != EVAL_RESULTS_DIR:
            return f"error: {filename!r} escapes eval/results/"
        if not path.is_file():
            return f"error: no such file {filename!r}"
        try:
            text = path.read_text(encoding="utf-8", errors="replace")
        except OSError as e:
            return f"error: {e}"
        return text[:4000]

    if name == "summarize_stat":
        numbers = [float(n) for n in arguments["numbers"]]
        op = arguments["op"]
        if op == "mean":
            value = sum(numbers) / len(numbers)
        elif op == "min":
            value = min(numbers)
        elif op == "max":
            value = max(numbers)
        elif op == "sum":
            value = sum(numbers)
        else:  # count
            value = len(numbers)
        return json.dumps({"op": op, "value": value})

    if name == "finish":
        return str(arguments.get("text", ""))

    return f"error: unhandled tool {name!r}"
