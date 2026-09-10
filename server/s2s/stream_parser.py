"""Incremental demultiplexer for the Hermes-style reply stream.

The brain (`pipeline.SpeechToSpeechPipeline`) emits one interleaved token
stream that carries three different things at once: private deliberation
inside `<think>...</think>`, structured actions inside
`<tool_call>{...}</tool_call>`, and the spoken reply, which is simply
everything left over. `pipeline.parse_hermes_output` already splits that
apart — but only once the whole reply exists.

Streaming needs the same split done *as tokens arrive*, and that is a
different problem: a chunk boundary can fall in the middle of `<thi|nk>`, so
naively regexing each chunk would leak half a tag into the spoken channel and
then speak it. This module holds back exactly the bytes that could still turn
out to be the start of a tag, and nothing more — so the spoken channel stays
as low-latency as it can be while never emitting a fragment it would have to
retract.

Kept free of MLX, FastAPI, and Tauri on purpose: it is the one piece of the
streaming path with real edge cases, so it must be unit-testable without a
6 GB model resident.
"""

from __future__ import annotations

import json
import re
from dataclasses import dataclass
from typing import Any, Dict, Iterator, List, Optional

THINK_OPEN = "<think>"
THINK_CLOSE = "</think>"
TOOL_OPEN = "<tool_call>"
TOOL_CLOSE = "</tool_call>"

# Clicky's ad-hoc visual tags, which the brain may emit inline in the spoken
# channel rather than as a tool call (see `visual_protocol.rs` for the Rust
# side that consumes them). Recognised here so they become structured events
# instead of being read aloud as literal bracket soup.
CLICKY_POINT = re.compile(r"\[POINT:(\d+)\s*,\s*(\d+)(?::([^\]:]+))?\]")
CLICKY_RECT = re.compile(r"\[RECT:(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)(?::([^\]:]+))?\]")

# Any literal that, if a chunk ends part-way through it, must not be forwarded
# to the spoken channel yet.
_OPENERS = (THINK_OPEN, TOOL_OPEN, "[POINT:", "[RECT:")

# Longest a Clicky tag can plausibly get (`[RECT:` + four coordinates + a
# label). Past this, an unterminated tag is treated as ordinary prose so a
# stray `[POINT:` can never stall the rest of the spoken reply forever.
MAX_CLICKY_TAG_LEN = 96


@dataclass
class StreamEvent:
    """One thing worth telling the UI about.

    `kind` is the wire discriminator the SSE endpoint and the Rust client both
    switch on: `thought`, `reply`, `tool_call`, `visual_target`.
    """

    kind: str
    text: str = ""
    payload: Optional[Dict[str, Any]] = None

    def to_dict(self) -> Dict[str, Any]:
        event: Dict[str, Any] = {"kind": self.kind}
        if self.text:
            event["text"] = self.text
        if self.payload is not None:
            event["payload"] = self.payload
        return event


def _held_prefix_len(buffer: str) -> int:
    """How many trailing characters of `buffer` might still become a tag.

    A chunk ending in `"<to"` could be the start of `<tool_call>` or could be
    a literal the model meant to say. Holding it costs one token of latency;
    emitting it costs a spoken `"<to"` that can never be taken back, so the
    trade is not close.
    """
    longest = 0
    for opener in _OPENERS:
        # Only proper prefixes matter: a *complete* opener is handled by the
        # caller's normal find(), not held back.
        for length in range(1, min(len(opener), len(buffer)) + 1):
            if buffer.endswith(opener[:length]):
                longest = max(longest, length)
    return longest


class HermesStreamParser:
    """Feed raw model text in, get ordered `StreamEvent`s out.

    Stateful and single-use per reply — construct one per turn.
    """

    def __init__(self) -> None:
        self._buffer = ""
        self._mode = "reply"  # one of: reply, think, tool
        self.thought = ""
        self.reply = ""
        self.tool_calls: List[Dict[str, Any]] = []
        self.visual_targets: List[Dict[str, Any]] = []

    def feed(self, chunk: str) -> Iterator[StreamEvent]:
        """Consume one model chunk, yielding whatever is now unambiguous."""
        self._buffer += chunk
        yield from self._drain(final=False)

    def finish(self) -> Iterator[StreamEvent]:
        """Flush at end of generation.

        Held-back bytes are released here even if they still look like a
        partial tag: at this point they are not a tag, they are the last thing
        the model said, and swallowing them would silently truncate the reply.
        An unclosed `<think>` is the one exception — that content was never
        meant to be spoken, so it stays in `thought`.
        """
        yield from self._drain(final=True)

    def _drain(self, final: bool) -> Iterator[StreamEvent]:
        while True:
            if self._mode == "think":
                consumed = yield from self._drain_until(THINK_CLOSE, "thought", final)
            elif self._mode == "tool":
                consumed = yield from self._drain_tool(final)
            else:
                consumed = yield from self._drain_reply(final)
            if not consumed:
                return

    def _drain_until(self, closer: str, kind: str, final: bool) -> Iterator[StreamEvent]:
        """Accumulate a delimited block, emitting deltas as they become safe."""
        end = self._buffer.find(closer)
        if end == -1:
            # Hold back a possible partial closer so `</thi` is not counted as
            # thought text and then repeated once the tag completes.
            hold = 0 if final else _partial_suffix_len(self._buffer, closer)
            safe = self._buffer[: len(self._buffer) - hold]
            self._buffer = self._buffer[len(self._buffer) - hold :]
            if safe:
                self.thought += safe
                yield StreamEvent(kind=kind, text=safe)
            return False

        safe = self._buffer[:end]
        self._buffer = self._buffer[end + len(closer) :]
        if safe:
            self.thought += safe
            yield StreamEvent(kind=kind, text=safe)
        self._mode = "reply"
        return True

    def _drain_tool(self, final: bool) -> Iterator[StreamEvent]:
        """Buffer a tool call whole — a half-parsed JSON action is not an action."""
        end = self._buffer.find(TOOL_CLOSE)
        if end == -1:
            if final and self._buffer.strip():
                # Truncated tool call: report it rather than dropping it, so a
                # token-budget cut-off is visible instead of looking like the
                # model simply chose not to act.
                yield StreamEvent(
                    kind="tool_call",
                    payload={"error": "truncated", "raw": self._buffer.strip()},
                )
                self._buffer = ""
            return False

        raw = self._buffer[:end].strip()
        self._buffer = self._buffer[end + len(TOOL_CLOSE) :]
        self._mode = "reply"
        try:
            call = json.loads(raw)
        except json.JSONDecodeError as exc:
            yield StreamEvent(kind="tool_call", payload={"error": str(exc), "raw": raw})
            return True
        self.tool_calls.append(call)
        yield StreamEvent(kind="tool_call", payload=call)
        return True

    def _drain_reply(self, final: bool) -> Iterator[StreamEvent]:
        think_at = self._buffer.find(THINK_OPEN)
        tool_at = self._buffer.find(TOOL_OPEN)
        candidates = [i for i in (think_at, tool_at) if i != -1]

        if candidates:
            cut = min(candidates)
            yield from self._emit_reply(self._buffer[:cut])
            if cut == think_at:
                self._buffer = self._buffer[cut + len(THINK_OPEN) :]
                self._mode = "think"
            else:
                self._buffer = self._buffer[cut + len(TOOL_OPEN) :]
                self._mode = "tool"
            return True

        hold = 0 if final else self._reply_hold_len(self._buffer)
        safe = self._buffer[: len(self._buffer) - hold]
        self._buffer = self._buffer[len(self._buffer) - hold :]
        yield from self._emit_reply(safe)
        return False

    @staticmethod
    def _reply_hold_len(buffer: str) -> int:
        """Trailing bytes of the spoken buffer that are not safe to emit yet.

        Two separate cases, and the second is easy to miss: a *partial opener*
        (`"<thi"`), and a *complete but unterminated* Clicky tag
        (`"[RECT:10,20,"` — the opener is whole, the `]` has not arrived). The
        second one is not a prefix of any literal, so prefix matching alone
        would let half a coordinate tag be spoken aloud.
        """
        hold = _held_prefix_len(buffer)
        open_at = max(buffer.rfind("[POINT:"), buffer.rfind("[RECT:"))
        if open_at != -1 and "]" not in buffer[open_at:]:
            pending = len(buffer) - open_at
            # A tag this long is not a tag — the model wrote a literal bracket
            # and we would otherwise hold the rest of the reply hostage
            # waiting for a `]` that never comes.
            if pending <= MAX_CLICKY_TAG_LEN:
                hold = max(hold, pending)
        return hold

    def _emit_reply(self, text: str) -> Iterator[StreamEvent]:
        """Strip Clicky visual tags out of spoken text, reporting them separately."""
        if not text:
            return
        cursor = 0
        spoken_parts: List[str] = []
        for match in _iter_clicky(text):
            spoken_parts.append(text[cursor : match["start"]])
            cursor = match["end"]
            self.visual_targets.append(match["target"])
            yield StreamEvent(kind="visual_target", payload=match["target"])
        spoken_parts.append(text[cursor:])
        spoken = "".join(spoken_parts)
        if spoken:
            self.reply += spoken
            yield StreamEvent(kind="reply", text=spoken)


def _iter_clicky(text: str) -> List[Dict[str, Any]]:
    """Every Clicky point/rect tag in `text`, in source order."""
    found: List[Dict[str, Any]] = []
    for match in CLICKY_POINT.finditer(text):
        x, y, label = match.group(1), match.group(2), match.group(3)
        found.append(
            {
                "start": match.start(),
                "end": match.end(),
                "target": {
                    "shape": "point",
                    "x": int(x),
                    "y": int(y),
                    "label": (label or "").strip() or None,
                },
            }
        )
    for match in CLICKY_RECT.finditer(text):
        x, y, w, h, label = match.groups()
        found.append(
            {
                "start": match.start(),
                "end": match.end(),
                "target": {
                    "shape": "rect",
                    "x": int(x),
                    "y": int(y),
                    "w": int(w),
                    "h": int(h),
                    "label": (label or "").strip() or None,
                },
            }
        )
    return sorted(found, key=lambda m: m["start"])


def _partial_suffix_len(buffer: str, literal: str) -> int:
    """Length of the longest suffix of `buffer` that is a proper prefix of `literal`."""
    for length in range(min(len(literal) - 1, len(buffer)), 0, -1):
        if buffer.endswith(literal[:length]):
            return length
    return 0
