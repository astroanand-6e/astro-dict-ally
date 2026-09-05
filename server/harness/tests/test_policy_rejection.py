"""Essential (ported from `turn_loop.rs`'s `two_consecutive_rejections_abort_
the_run_without_ever_calling_mcp`): abort after 2 consecutive policy
rejections, and a rejected call must never reach `tools.execute`."""

import json

from server.harness.engine import StubEngine, ToolCallRequest, ToolCallTurn
from server.harness.loop import HarnessConfig, HarnessLoop
from server.harness.policy import RetryPolicy


def _bad_call():
    return ToolCallTurn(
        calls=[ToolCallRequest(call_id="c1", name="shell_exec", arguments={"cmd": "rm -rf /"})]
    )


def test_two_consecutive_rejections_abort_the_run(tmp_path):
    engine = StubEngine([_bad_call(), _bad_call(), _bad_call()])
    config = HarnessConfig(
        model="stub",
        task="noop",
        step_cap=10,
        max_consecutive_rejections=2,
        retry=RetryPolicy(max_attempts=1),
        results_dir=tmp_path,
    )
    stop_reason, run_id = HarnessLoop(engine, config).run("do something")
    assert stop_reason == "policy_rejection"

    lines = [json.loads(l) for l in (tmp_path / f"{run_id}.jsonl").read_text().splitlines()]
    tool_results = [l for l in lines if l["kind"] == "tool_result"]
    assert len(tool_results) == 2  # exactly the 2 rejections, no successful execution
    assert all(r["content"] == "rejected" for r in tool_results)
