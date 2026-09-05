"""Essential: token budget per run, with accounting, and a `budget_exceeded`
stop reason — distinct from the step cap (the loop must stop early even if
`step_cap` hasn't been reached yet)."""

from server.harness.engine import StubEngine, ToolCallRequest, ToolCallTurn
from server.harness.loop import HarnessConfig, HarnessLoop
from server.harness.policy import RetryPolicy


def _big_call():
    # A large numbers list makes for a large `content` payload, so its
    # approximate token count is comfortably above any tiny test budget.
    numbers = list(range(200))
    return ToolCallTurn(
        calls=[ToolCallRequest(call_id="c1", name="summarize_stat", arguments={"numbers": numbers, "op": "sum"})]
    )


def test_budget_exceeded_stops_before_step_cap(tmp_path):
    turns = [_big_call() for _ in range(20)]
    engine = StubEngine(turns)
    config = HarnessConfig(
        model="stub",
        task="noop",
        step_cap=20,
        token_budget=50,  # small enough that one or two big steps blow it
        max_consecutive_rejections=100,
        retry=RetryPolicy(max_attempts=1),
        results_dir=tmp_path,
    )
    stop_reason, run_id = HarnessLoop(engine, config).run("do something")
    assert stop_reason == "budget_exceeded"

    meta = (tmp_path / f"{run_id}.meta.json").read_text()
    assert '"status": "budget_exceeded"' in meta
    assert '"steps_used": ' in meta
    # Must have stopped strictly before exhausting the step cap.
    import json

    doc = json.loads(meta)
    assert doc["steps_used"] < 20
    assert doc["tokens_total"] > 50
