"""The on-disk wire contract — ratified by god, implemented exactly, not
renegotiated here. Sibling of `src-tauri/src/managers/cua_agent/transcript.rs`
(JSONL, one event per line, best-effort, never itself a stopping condition),
but two differences are load-bearing and deliberate:

1. Every line is `flush()`ed (and `os.fsync`'d) immediately after the write,
   not just buffered-then-closed — `eval/site/` (T-072's dashboard) tails
   this file live, so a step must be visible to a reader the instant it
   happens, not just at process exit.
2. The run also gets a `<run_id>.meta.json` header (written at start) and
   footer (rewritten at end) — `turn_loop.rs` has no equivalent because the
   Tauri event stream already carries run status; this harness has no event
   bus, so the meta file *is* the run's status surface for the dashboard.

`run_id` format: `<iso8601-compact>-<model-slug>-<6 hex>`, filesystem-safe
(colons and dots in the timestamp are stripped, matching git's own
compact-timestamp convention).
"""

from __future__ import annotations

import json
import os
import re
import secrets
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Dict, List, Optional

RESULTS_DIR = Path("eval/results/harness")

_SLUG_RE = re.compile(r"[^a-zA-Z0-9._-]+")


def slugify(text: str) -> str:
    slug = _SLUG_RE.sub("-", text).strip("-")
    return slug or "model"


def make_run_id(model: str) -> str:
    ts = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S%fZ")
    return f"{ts}-{slugify(model)}-{secrets.token_hex(3)}"


def now_iso() -> str:
    return datetime.now(timezone.utc).isoformat()


@dataclass
class StepEvent:
    """One JSONL line. Field set fixed by the ratified wire contract — do not
    add/remove fields without god's sign-off, `eval/site/` parses this shape
    positionally by key."""

    run_id: str
    step: int
    kind: str  # prompt|response|tool_call|tool_result|error|retry|compaction
    model: str
    content: str
    tokens_in: Optional[int] = None
    tokens_out: Optional[int] = None
    latency_ms: Optional[int] = None
    error: Optional[str] = None
    ts: str = field(default_factory=now_iso)

    def to_json(self) -> Dict[str, Any]:
        return {
            "ts": self.ts,
            "run_id": self.run_id,
            "step": self.step,
            "kind": self.kind,
            "model": self.model,
            "content": self.content,
            "tokens_in": self.tokens_in,
            "tokens_out": self.tokens_out,
            "latency_ms": self.latency_ms,
            "error": self.error,
        }


class TranscriptWriter:
    """Append-only JSONL writer, flushed (+ fsync'd) after every line — see
    the module docstring for why this is stricter than `transcript.rs`'s
    buffered-is-fine original. Logging failures are swallowed (best-effort,
    per the same contract `transcript.rs` documents): a bad write must never
    abort the run."""

    def __init__(self, run_id: str, results_dir: Path = RESULTS_DIR):
        self.run_id = run_id
        self.results_dir = results_dir
        self.results_dir.mkdir(parents=True, exist_ok=True)
        self.path = self.results_dir / f"{run_id}.jsonl"
        self._fh = open(self.path, "a", encoding="utf-8")

    def log(self, event: StepEvent) -> None:
        try:
            line = json.dumps(event.to_json())
        except (TypeError, ValueError):
            return
        try:
            self._fh.write(line + "\n")
            self._fh.flush()
            os.fsync(self._fh.fileno())
        except OSError:
            pass

    def close(self) -> None:
        try:
            self._fh.close()
        except OSError:
            pass


class MetaWriter:
    """Header written at start (`status: "running"`), footer rewritten in
    place at end — same file, per the ratified contract (not two files)."""

    def __init__(
        self,
        run_id: str,
        model: str,
        task: str,
        step_cap: int,
        token_budget: Optional[int],
        results_dir: Path = RESULTS_DIR,
        extra: Optional[Dict[str, Any]] = None,
    ):
        self.run_id = run_id
        self.results_dir = results_dir
        self.results_dir.mkdir(parents=True, exist_ok=True)
        self.path = self.results_dir / f"{run_id}.meta.json"
        self._header: Dict[str, Any] = {
            "run_id": run_id,
            "model": model,
            "task": task,
            "started_at": now_iso(),
            "status": "running",
            "step_cap": step_cap,
            "token_budget": token_budget,
        }
        if extra:
            self._header.update(extra)
        self._write(self._header)

    def _write(self, doc: Dict[str, Any]) -> None:
        tmp = self.path.with_suffix(".meta.json.tmp")
        with open(tmp, "w", encoding="utf-8") as fh:
            json.dump(doc, fh, indent=2)
            fh.flush()
            os.fsync(fh.fileno())
        os.replace(tmp, self.path)

    def finish(
        self,
        status: str,
        steps_used: int,
        tokens_total: int,
        stop_reason: str,
        extra: Optional[Dict[str, Any]] = None,
    ) -> None:
        doc = dict(self._header)
        doc.update(
            {
                "status": status,
                "ended_at": now_iso(),
                "steps_used": steps_used,
                "tokens_total": tokens_total,
                "stop_reason": stop_reason,
            }
        )
        if extra:
            doc.update(extra)
        self._write(doc)
