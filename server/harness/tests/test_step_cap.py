"""Essential: step cap. The loop must terminate at `step_cap`, never hang,
even if the model keeps issuing valid tool calls forever — mirrors
`turn_loop.rs`'s `the_step_cap_is_enforced` test."""

from server.harness.engine import StubEngine, ToolCallRequest, ToolCallTurn
from server.harness.loop import HarnessConfig, HarnessLoop
from server.harness.policy import RetryPolicy


def _valid_stat_call():
    return ToolCallTurn(
        calls=[ToolCallRequest(call_id="c1", name="summarize_stat", arguments={"numbers": [1, 2, 3], "op": "mean"})]
    )


def test_step_cap_reached_without_ever_finishing(tmp_path):
    turns = [_valid_stat_call() for _ in range(50)]  # far more than the cap
    engine = StubEngine(turns)
    config = HarnessConfig(
        model="stub",
        task="noop",
        step_cap=3,
        max_consecutive_rejections=100,
        retry=RetryPolicy(max_attempts=1),
        results_dir=tmp_path,
    )
    stop_reason, run_id = HarnessLoop(engine, config).run("do something")
    assert stop_reason == "step_cap"

    meta = (tmp_path / f"{run_id}.meta.json").read_text()
    assert '"status": "aborted"' in meta
    assert '"steps_used": 3' in meta
