"""Essential: fail closed on malformed model output — never fabricate a tool
call from unparseable text. A `ParseFailureTurn` must stop the run with
`stop_reason == "parse_failure"` and must never reach `tools.execute`."""

import json

from server.harness.engine import ParseFailureTurn, StubEngine
from server.harness.loop import HarnessConfig, HarnessLoop
from server.harness.policy import RetryPolicy


def test_malformed_output_fails_closed(tmp_path):
    engine = StubEngine([ParseFailureTurn(raw_text="not a tool call at all", detail="no parse")])
    config = HarnessConfig(
        model="stub",
        task="noop",
        step_cap=5,
        retry=RetryPolicy(max_attempts=1),
        results_dir=tmp_path,
    )
    stop_reason, run_id = HarnessLoop(engine, config).run("do something")
    assert stop_reason == "parse_failure"

    lines = (tmp_path / f"{run_id}.jsonl").read_text().splitlines()
    kinds = [json.loads(l)["kind"] for l in lines]
    assert "tool_call" not in kinds  # never fabricated a call
    assert "error" in kinds

    meta = json.loads((tmp_path / f"{run_id}.meta.json").read_text())
    assert meta["status"] == "failed"
    assert meta["stop_reason"] == "parse_failure"
