"""`HarnessLoop` — the Python port of `turn_loop.rs`'s discipline, plus the
loop-engineering essentials that module didn't need (see `policy.py`'s
docstring for why). One run per task, constructed fresh each time so no
state leaks between runs — same reasoning `turn_loop.rs`'s own module
docstring gives for constructing a fresh `TurnLoop` per goal.

Failure taxonomy (`stop_reason`, footer field): `ok` / `step_cap` / `timeout`
/ `budget_exceeded` / `parse_failure` / `policy_rejection` / `engine_error` —
fixed set, ratified by god, do not invent a new value here.
"""

from __future__ import annotations

import json
import random
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import List, Optional

from .engine import EngineError, FinalAnswerTurn, InferenceEngine, ParseFailureTurn, ToolCallTurn
from .policy import Message, RetryPolicy, TokenBudget, call_with_retry, maybe_compact
from .tokens import context_window_for, count_tokens
from .tools import TOOL_SCHEMAS, ToolValidationError, execute, validate_before_call
from .transcript import MetaWriter, RESULTS_DIR, StepEvent, TranscriptWriter, make_run_id

SYSTEM_PROMPT = (
    "You are a tool-calling assistant. Use read_eval_file and summarize_stat "
    "as needed, then call finish with your answer. Every reply must be a "
    "single tool call."
)

_CONTENT_LIMIT = 4000

# Maps each `stop_reason` to the footer's `status` field. `ok` and
# `budget_exceeded` are self-describing; everything else the loop stopped
# itself on (a guardrail firing as designed) is "aborted", and everything
# that broke (couldn't get a clean turn at all) is "failed".
_STATUS_FOR_STOP_REASON = {
    "ok": "ok",
    "budget_exceeded": "budget_exceeded",
    "step_cap": "aborted",
    "timeout": "aborted",
    "policy_rejection": "aborted",
    "parse_failure": "failed",
    "engine_error": "failed",
}


@dataclass
class HarnessConfig:
    model: str
    task: str
    step_cap: int = 20
    max_consecutive_rejections: int = 2
    token_budget: Optional[int] = None
    wall_clock_timeout_s: float = 120.0
    context_window: Optional[int] = None
    compaction_threshold_ratio: float = 0.8
    retry: RetryPolicy = field(default_factory=RetryPolicy)
    # Recorded verbatim into the meta footer/header so a run can be re-run
    # identically — "deterministic replay" per the task brief. This harness's
    # own control flow (retry jitter, which messages get folded on
    # compaction) is fully determined by `seed` + the config above; the
    # underlying model call itself is only as deterministic as the backend's
    # own sampling (documented, not asserted, here — see `docs/CUA-BRAIN.md`
    # for the backends' known non-determinism/drift issues).
    seed: int = 0
    results_dir: Path = RESULTS_DIR

    def context_window_or_default(self) -> int:
        return self.context_window or context_window_for(self.model)


class HarnessLoop:
    def __init__(self, engine: InferenceEngine, config: HarnessConfig):
        self.engine = engine
        self.config = config
        self.rand = random.Random(config.seed)

    def run(self, goal: str) -> str:
        cfg = self.config
        run_id = make_run_id(cfg.model)
        transcript = TranscriptWriter(run_id, cfg.results_dir)
        meta = MetaWriter(
            run_id,
            cfg.model,
            cfg.task,
            cfg.step_cap,
            cfg.token_budget,
            cfg.results_dir,
            extra={
                "seed": cfg.seed,
                "wall_clock_timeout_s": cfg.wall_clock_timeout_s,
                "context_window": cfg.context_window_or_default(),
                "retry_max_attempts": cfg.retry.max_attempts,
            },
        )

        messages: List[Message] = [Message("system", SYSTEM_PROMPT), Message("user", goal)]
        budget = TokenBudget(cfg.token_budget)
        consecutive_rejections = 0
        stop_reason = "step_cap"  # default if the for-loop runs out naturally
        start_time = time.monotonic()
        step = -1
        completed_steps = 0

        try:
            for step in range(cfg.step_cap):
                if time.monotonic() - start_time > cfg.wall_clock_timeout_s:
                    stop_reason = "timeout"
                    break
                if budget.exceeded():
                    stop_reason = "budget_exceeded"
                    break

                completed_steps = step + 1

                messages, compacted = maybe_compact(
                    messages, cfg.context_window_or_default(), cfg.compaction_threshold_ratio
                )
                if compacted:
                    transcript.log(
                        StepEvent(
                            run_id=run_id,
                            step=step,
                            kind="compaction",
                            model=cfg.model,
                            content=f"compacted to {len(messages)} message(s)",
                        )
                    )

                prompt_text = "\n".join(f"[{m.role}] {m.text}" for m in messages)
                tokens_in = count_tokens(prompt_text)
                transcript.log(
                    StepEvent(
                        run_id=run_id,
                        step=step,
                        kind="prompt",
                        model=cfg.model,
                        content=prompt_text[:_CONTENT_LIMIT],
                        tokens_in=tokens_in,
                    )
                )

                gen_start = time.monotonic()
                try:
                    turn = call_with_retry(
                        lambda: self.engine.generate(
                            [m.to_dict() for m in messages], TOOL_SCHEMAS
                        ),
                        cfg.retry,
                        is_retryable=lambda e: bool(getattr(e, "retryable", False)),
                        on_retry=lambda attempt, delay, e: transcript.log(
                            StepEvent(
                                run_id=run_id,
                                step=step,
                                kind="retry",
                                model=cfg.model,
                                content=f"attempt {attempt + 1} failed, retrying in {delay:.2f}s",
                                error=str(e),
                            )
                        ),
                        rand=self.rand,
                    )
                except EngineError as e:
                    stop_reason = "engine_error"
                    transcript.log(
                        StepEvent(
                            run_id=run_id,
                            step=step,
                            kind="error",
                            model=cfg.model,
                            content="engine failed",
                            error=str(e),
                        )
                    )
                    break

                latency_ms = int((time.monotonic() - gen_start) * 1000)

                if isinstance(turn, ParseFailureTurn):
                    # Fail closed: never fabricate a tool call from
                    # unparseable text.
                    tokens_out = count_tokens(turn.raw_text)
                    budget.add(tokens_in, tokens_out)
                    transcript.log(
                        StepEvent(
                            run_id=run_id,
                            step=step,
                            kind="error",
                            model=cfg.model,
                            content=turn.raw_text[:_CONTENT_LIMIT],
                            tokens_out=tokens_out,
                            latency_ms=latency_ms,
                            error=turn.detail,
                        )
                    )
                    stop_reason = "parse_failure"
                    break

                if isinstance(turn, FinalAnswerTurn):
                    tokens_out = count_tokens(turn.text)
                    budget.add(tokens_in, tokens_out)
                    transcript.log(
                        StepEvent(
                            run_id=run_id,
                            step=step,
                            kind="response",
                            model=cfg.model,
                            content=turn.text[:_CONTENT_LIMIT],
                            tokens_out=tokens_out,
                            latency_ms=latency_ms,
                        )
                    )
                    stop_reason = "ok"
                    break

                assert isinstance(turn, ToolCallTurn)
                calls_repr = json.dumps(
                    [{"name": c.name, "arguments": c.arguments} for c in turn.calls]
                )
                tokens_out = count_tokens(calls_repr)
                budget.add(tokens_in, tokens_out)
                transcript.log(
                    StepEvent(
                        run_id=run_id,
                        step=step,
                        kind="response",
                        model=cfg.model,
                        content=calls_repr[:_CONTENT_LIMIT],
                        tokens_out=tokens_out,
                        latency_ms=latency_ms,
                    )
                )
                messages.append(Message("assistant", calls_repr))

                rejected_this_step = False
                for call in turn.calls:
                    transcript.log(
                        StepEvent(
                            run_id=run_id,
                            step=step,
                            kind="tool_call",
                            model=cfg.model,
                            content=json.dumps({"name": call.name, "arguments": call.arguments}),
                        )
                    )
                    try:
                        validate_before_call(call.name, call.arguments)
                    except ToolValidationError as e:
                        consecutive_rejections += 1
                        transcript.log(
                            StepEvent(
                                run_id=run_id,
                                step=step,
                                kind="tool_result",
                                model=cfg.model,
                                content="rejected",
                                error=str(e),
                            )
                        )
                        messages.append(Message("tool", f"rejected: {e}"))
                        if consecutive_rejections >= cfg.max_consecutive_rejections:
                            stop_reason = "policy_rejection"
                            rejected_this_step = True
                            break
                        continue

                    consecutive_rejections = 0
                    result_text = execute(call.name, call.arguments)
                    transcript.log(
                        StepEvent(
                            run_id=run_id,
                            step=step,
                            kind="tool_result",
                            model=cfg.model,
                            content=result_text[:_CONTENT_LIMIT],
                        )
                    )
                    messages.append(Message("tool", result_text))

                if rejected_this_step:
                    break
            else:
                stop_reason = "step_cap"
        finally:
            steps_used = completed_steps
            status = _STATUS_FOR_STOP_REASON.get(stop_reason, "failed")
            meta.finish(status, steps_used, budget.total, stop_reason)
            transcript.close()

        return stop_reason, run_id
