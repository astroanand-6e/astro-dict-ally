"""Loop-engineering essentials that `turn_loop.rs` didn't need (it drives a
single trusted MCP transport, not a local model process that can time out,
overrun a context window, or hallucinate malformed output): retry with
backoff, a token budget, and context compaction. `tools.py`'s
`validate_before_call`/consecutive-rejection counting is the one essential
that *does* map straight across from `policy.rs`/`turn_loop.rs` and lives
with the loop itself (`loop.py`), not here.
"""

from __future__ import annotations

import random
import time
from dataclasses import dataclass, field
from typing import Any, Callable, Dict, List, Optional, Tuple

from .tokens import count_tokens


@dataclass
class RetryPolicy:
    """Exponential backoff with jitter, capped. Only `EngineError(retryable=True)`
    is retried; a terminal error propagates on the first attempt — the
    retryable/terminal split is the caller's (`EngineError.retryable`), not
    this class's, so `RetryPolicy` stays agnostic to what it's retrying."""

    max_attempts: int = 3
    base_delay_s: float = 0.25
    max_delay_s: float = 4.0
    jitter_s: float = 0.1

    def delay_for(self, attempt: int, rand: random.Random) -> float:
        """`attempt` is 0-indexed (the delay *before* retry number `attempt+1`).
        Exponential: base * 2**attempt, capped at max_delay_s, plus uniform
        jitter in [0, jitter_s) so concurrent retries don't lock-step."""
        backoff = min(self.base_delay_s * (2**attempt), self.max_delay_s)
        return backoff + rand.uniform(0, self.jitter_s)


def call_with_retry(
    fn: Callable[[], Any],
    policy: RetryPolicy,
    is_retryable: Callable[[Exception], bool],
    on_retry: Optional[Callable[[int, float, Exception], None]] = None,
    sleep: Callable[[float], None] = time.sleep,
    rand: Optional[random.Random] = None,
) -> Any:
    """Calls `fn()`, retrying up to `policy.max_attempts` total attempts if
    `is_retryable(exc)` is true. Re-raises immediately (no retry, no sleep)
    the moment `is_retryable` says no — a terminal failure must fail fast,
    per the task brief's "distinguish retryable from terminal"."""
    rand = rand or random.Random()
    last_exc: Optional[Exception] = None
    for attempt in range(policy.max_attempts):
        try:
            return fn()
        except Exception as e:  # noqa: BLE001 — reraised below if not retryable
            last_exc = e
            if not is_retryable(e) or attempt == policy.max_attempts - 1:
                raise
            delay = policy.delay_for(attempt, rand)
            if on_retry:
                on_retry(attempt, delay, e)
            sleep(delay)
    raise last_exc  # pragma: no cover — unreachable, loop always returns or raises


@dataclass
class TokenBudget:
    """Per-run token accounting. `budget` of `None` means unmetered (the CLI
    default is metered; tests exercise both)."""

    budget: Optional[int]
    tokens_in: int = 0
    tokens_out: int = 0

    @property
    def total(self) -> int:
        return self.tokens_in + self.tokens_out

    def add(self, tokens_in: int, tokens_out: int) -> None:
        self.tokens_in += tokens_in
        self.tokens_out += tokens_out

    def exceeded(self) -> bool:
        return self.budget is not None and self.total > self.budget


@dataclass
class Message:
    role: str  # "system" | "user" | "assistant" | "tool"
    text: str

    def to_dict(self) -> Dict[str, str]:
        return {"role": self.role, "text": self.text}


def maybe_compact(
    messages: List[Message],
    context_window: int,
    threshold_ratio: float = 0.8,
) -> Tuple[List[Message], bool]:
    """If the approximate prompt-token count is at or above
    `threshold_ratio * context_window`, compact: keep the system prompt
    (index 0, if role == "system") and the single most recent message
    verbatim, and fold everything in between into one summary message —
    "evict oldest turns" per the task brief, always preserving the system
    prompt and the most recent turn.

    Returns `(possibly-new-messages, compacted)` — `compacted` is what the
    caller uses to decide whether to emit a `compaction` transcript line.
    Repeatedly safe: if there's nothing left to fold (<=2 messages already,
    or already-compacted), returns the input unchanged and `compacted=False`
    so the loop never emits a spurious/empty compaction event.
    """
    total = sum(count_tokens(m.text) for m in messages)
    if total < context_window * threshold_ratio:
        return messages, False

    has_system = bool(messages) and messages[0].role == "system"
    head = [messages[0]] if has_system else []
    tail_start = 1 if has_system else 0
    if len(messages) - tail_start <= 1:
        # Nothing to fold — only the system prompt (or nothing) plus the
        # single most recent turn already.
        return messages, False

    most_recent = messages[-1]
    middle = messages[tail_start:-1]
    if not middle:
        return messages, False

    folded_text = " / ".join(m.text for m in middle if m.text)
    summary = Message(
        role="system",
        text=f"[compacted {len(middle)} earlier turn(s)]: {folded_text[:2000]}",
    )
    new_messages = head + [summary, most_recent]
    return new_messages, True
