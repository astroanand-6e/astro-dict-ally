"""Essential: wall-clock timeout — terminate, never hang, independent of the
step cap."""

import json

from server.harness.engine import FinalAnswerTurn, StubEngine
from server.harness.loop import HarnessConfig, HarnessLoop
from server.harness.policy import RetryPolicy


def test_wall_clock_timeout_stops_before_the_first_step(tmp_path):
    # A negative timeout means "already expired" the instant the loop checks
    # it — deterministic without needing to sleep in the test.
    engine = StubEngine([FinalAnswerTurn(text="should never be reached")])
    config = HarnessConfig(
        model="stub",
        task="noop",
        step_cap=20,
        wall_clock_timeout_s=-1.0,
        retry=RetryPolicy(max_attempts=1),
        results_dir=tmp_path,
    )
    stop_reason, run_id = HarnessLoop(engine, config).run("do something")
    assert stop_reason == "timeout"

    meta = json.loads((tmp_path / f"{run_id}.meta.json").read_text())
    assert meta["status"] == "aborted"
    assert meta["steps_used"] == 0
