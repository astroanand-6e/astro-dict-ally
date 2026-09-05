"""Named tasks the CLI's `--task` selects. Each is just a goal string handed
to the loop as the first user turn — the loop and its tool surface
(`tools.py`) do the rest. Kept tiny and file-based, matching the "read a
published eval file, compute a summary stat" tool surface this task's brief
asks for.
"""

from __future__ import annotations

TASKS = {
    "summarize-codeswitch": (
        "Read the published eval file 'codeswitch_bench.json', then call "
        "summarize_stat to compute a summary statistic over any numeric "
        "series you find in it, then call finish with a one-sentence "
        "summary of what you found."
    ),
    "noop": (
        "Call finish immediately with the text 'noop task complete', "
        "without calling any other tool."
    ),
}

DEFAULT_TASK = "summarize-codeswitch"


def goal_for(task: str) -> str:
    try:
        return TASKS[task]
    except KeyError:
        known = ", ".join(sorted(TASKS))
        raise SystemExit(f"Unknown task {task!r}. Available: {known}") from None
