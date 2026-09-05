"""The engine seam — Python sibling of `src-tauri/src/managers/cua_agent/engine.rs`.
`ToolCallRequest`/`EngineTurn`/`InferenceEngine` are the only shapes that
cross from the loop to the model side; `InferenceEngine` is the trait/ABC any
backend implements so `HarnessLoop` never assumes which one it's driving.

Two `EngineTurn` kinds map straight across from the Rust enum
(`ToolCalls`/`FinalAnswer`); this module adds a third, `ParseFailure`, because
`engine.rs`'s `EngineError::Malformed` is an error there, whereas here the
loop needs to record a parse failure as an ordinary transcript step *and*
fail closed on it — see `loop.py`'s `stop_reason == "parse_failure"` path.
"""

from __future__ import annotations

import random
import time
from dataclasses import dataclass, field
from typing import Any, Dict, List, Optional


@dataclass
class ToolCallRequest:
    call_id: str
    name: str
    arguments: Dict[str, Any]


@dataclass
class ToolCallTurn:
    calls: List[ToolCallRequest]


@dataclass
class FinalAnswerTurn:
    text: str


@dataclass
class ParseFailureTurn:
    raw_text: str
    detail: str


EngineTurn = object  # ToolCallTurn | FinalAnswerTurn | ParseFailureTurn — see below


class EngineError(Exception):
    """Raised by an engine for anything that isn't a clean `EngineTurn`.

    `retryable=True` marks transient failures (timeout, transport, backend
    momentarily unavailable) the loop's retry-with-backoff should retry.
    `retryable=False` (the default) marks terminal failures (backend cannot
    be constructed, model refuses to load) the loop must not retry — same
    retryable/terminal split `engine.rs`'s doc comment on `EngineError`
    implies but never had to encode explicitly (Rust's turn loop never
    retried at all; retry is new here, see `policy.py`)."""

    def __init__(self, message: str, *, retryable: bool = False):
        super().__init__(message)
        self.retryable = retryable


class InferenceEngine:
    """`generate(messages, tools) -> EngineTurn`, raising `EngineError` on
    anything that isn't a clean turn. Concrete engines: `VLMEngine` (wraps a
    real `server/vlm` adapter) and `StubEngine` (canned, no inference — the
    Python analogue of `engine.rs`'s `ScriptedEngine`, used both in tests and
    as the harness's own degraded fallback per this task's brief)."""

    def generate(self, messages: List[Dict[str, Any]], tools: List[Dict[str, Any]]):
        raise NotImplementedError


class StubEngine(InferenceEngine):
    """Deterministic canned engine — not a real model. Scripted via a list of
    turns to return in order; raises `EngineError` (terminal) if asked for
    more turns than were scripted, mirroring `ScriptedEngine`'s panic-on-
    exhaustion behavior but as a catchable error rather than a test-only
    panic, since this class is also used as a production fallback."""

    def __init__(self, turns: Optional[List[Any]] = None):
        self._turns = list(turns or [])
        self._i = 0

    def generate(self, messages, tools):
        if self._i >= len(self._turns):
            raise EngineError("StubEngine ran out of scripted turns", retryable=False)
        turn = self._turns[self._i]
        self._i += 1
        if isinstance(turn, EngineError):
            raise turn
        return turn


class VLMEngine(InferenceEngine):
    """Wraps a real `server/vlm` adapter (`make_adapter`) so the loop can
    exercise a local, on-device model via its `tool_call()` primitive.

    The adapters are vision-language: `tool_call()` needs an `image_path`.
    Rather than requiring real screen-capture (forbidden — see
    `synthetic_ui.py`'s own docstring on why: no Screen Recording TCC access
    for this kind of task), this engine renders the same fixed synthetic UI
    `server/vlm/synthetic_ui.py` already uses for grounding probes, once per
    process, and reuses that PNG for every step. That keeps every image
    local and reused (no per-step image generation cost) while still giving
    the model something to "look at" when asked to call a UI tool.

    Fully on-device: `make_adapter` only ever loads local MLX weights from
    the HF cache (`HF_HUB_OFFLINE=1`, set by the backends themselves) — this
    class makes no network call of its own.
    """

    def __init__(self, backend: str, max_tokens: int = 256, image_path: Optional[str] = None):
        self.backend_name = backend
        self.max_tokens = max_tokens
        self._adapter = None
        self._image_path = image_path

    def _ensure_loaded(self):
        if self._adapter is not None:
            return
        from server.vlm.registry import make_adapter

        try:
            adapter = make_adapter(self.backend_name)
            adapter.load()
        except (Exception, SystemExit) as e:  # noqa: BLE001 — `make_adapter` raises
            # `SystemExit` for an unknown backend id (see `registry.py`), not
            # a plain `Exception` — caught here too so an unknown/unusable
            # backend degrades to a clean `engine_error`, never a crash.
            raise EngineError(
                f"backend {self.backend_name!r} failed to load: {e}", retryable=False
            ) from e
        self._adapter = adapter

    def _ensure_image(self) -> str:
        if self._image_path:
            return self._image_path
        import tempfile

        from server.vlm.synthetic_ui import build_synthetic_ui

        fd, path = tempfile.mkstemp(suffix=".png", prefix="harness-ui-")
        import os as _os

        _os.close(fd)
        build_synthetic_ui(path)
        self._image_path = path
        return path

    @staticmethod
    def _instruction_from_messages(messages: List[Dict[str, Any]]) -> str:
        # The adapters' `tool_call()` takes a single instruction string, not
        # a message list — fold the conversation into one prompt, most
        # recent turn last, same shape `_apply_template` in the backends
        # already expects (a single user-role instruction).
        parts = []
        for m in messages:
            role = m.get("role", "user")
            text = m.get("text") or ""
            if text:
                parts.append(f"[{role}] {text}")
        return "\n".join(parts)

    def generate(self, messages: List[Dict[str, Any]], tools: List[Dict[str, Any]]):
        self._ensure_loaded()
        image_path = self._ensure_image()
        instruction = self._instruction_from_messages(messages)

        try:
            result = self._adapter.tool_call(image_path, instruction, tools)
        except Exception as e:  # noqa: BLE001 — treat as transient/retryable
            raise EngineError(f"{self.backend_name} generate failed: {e}", retryable=True) from e

        if result.error:
            # A raised-but-caught error inside the adapter itself (e.g. the
            # T-071/T-074 known mlx_vlm/transformers drift bug) — transient,
            # since a retry may land on a warmer/different code path, but
            # this is exactly the "model backend is unusable" case the task
            # brief says to degrade from cleanly, so the loop's retry budget
            # is what bounds how long we keep trying before failing closed.
            raise EngineError(f"{self.backend_name}: {result.error}", retryable=True)

        if result.parsed is None:
            # Fail closed: never fabricate a tool call from unparseable text.
            return ParseFailureTurn(
                raw_text=result.raw_text, detail=result.parse_error or "no tool call parsed"
            )

        parsed = result.parsed
        name = parsed.get("name") or parsed.get("tool") or parsed.get("function")
        args = parsed.get("arguments") or parsed.get("args") or {}
        if not name:
            return ParseFailureTurn(raw_text=result.raw_text, detail="parsed call has no name")

        if name in ("finish", "final_answer"):
            # The tool surface's designated "I'm done" call (see `tools.py`)
            # — the adapters have no separate free-text completion path, so
            # this is how a tool-calling-only model signals a final answer.
            text = args.get("text") or args.get("summary") or ""
            return FinalAnswerTurn(text=str(text))

        call = ToolCallRequest(call_id=f"c{random.randint(0, 1 << 32)}", name=name, arguments=args)
        return ToolCallTurn(calls=[call])
