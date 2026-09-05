"""CLI entry point.

    python -m server.harness.run --model <backend> --task <name> \\
        [--step-cap N] [--token-budget N] [--timeout-s N] [--seed N]

`--model` accepts any backend `server/vlm/registry.py` knows about
(`lfm2.5-vl-3b`, `gemma-4-12b-unified`), or `stub` for the no-inference
`StubEngine` fallback (useful for a dry run with no model loaded at all).
Fully on-device: this file makes no network call and never will — see the
package docstring in `server/harness/__init__.py`.
"""

from __future__ import annotations

import argparse
import sys

from .engine import EngineError, FinalAnswerTurn, StubEngine, VLMEngine
from .loop import HarnessConfig, HarnessLoop
from .policy import RetryPolicy
from .tasks import DEFAULT_TASK, goal_for


def build_engine(model: str, max_tokens: int):
    if model == "stub":
        # A minimal, always-succeeding scripted run — no model load at all.
        return StubEngine([FinalAnswerTurn(text="stub run complete")])
    return VLMEngine(model, max_tokens=max_tokens)


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(prog="python -m server.harness.run")
    parser.add_argument("--model", required=True, help="backend id, or 'stub'")
    parser.add_argument("--task", default=DEFAULT_TASK)
    parser.add_argument("--step-cap", type=int, default=20)
    parser.add_argument("--token-budget", type=int, default=None)
    parser.add_argument("--timeout-s", type=float, default=120.0)
    parser.add_argument("--max-tokens", type=int, default=256, help="per-generate max_tokens")
    parser.add_argument("--seed", type=int, default=0)
    args = parser.parse_args(argv)

    goal = goal_for(args.task)
    engine = build_engine(args.model, args.max_tokens)
    config = HarnessConfig(
        model=args.model,
        task=args.task,
        step_cap=args.step_cap,
        token_budget=args.token_budget,
        wall_clock_timeout_s=args.timeout_s,
        seed=args.seed,
        retry=RetryPolicy(),
    )
    loop = HarnessLoop(engine, config)
    stop_reason, run_id = loop.run(goal)
    print(f"run_id={run_id} stop_reason={stop_reason}")
    return 0 if stop_reason == "ok" else 1


if __name__ == "__main__":
    sys.exit(main())
