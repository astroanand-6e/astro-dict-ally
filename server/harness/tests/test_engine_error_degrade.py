"""Essential: if a model backend is unusable, the harness degrades with a
clear `engine_error` and still produces a valid transcript — "a working loop
with a stub engine beats a broken loop with a real one" (task brief). No MLX
weights are loaded here (an unknown backend id fails inside
`server.vlm.registry.make_adapter` itself, before any weight ever loads), so
this test needs no GPU and runs under the default sandbox."""

import json

from server.harness.engine import VLMEngine
from server.harness.loop import HarnessConfig, HarnessLoop
from server.harness.policy import RetryPolicy


def test_unusable_backend_degrades_to_engine_error_with_a_valid_transcript(tmp_path):
    engine = VLMEngine("not-a-real-backend")
    config = HarnessConfig(
        model="not-a-real-backend",
        task="noop",
        step_cap=5,
        retry=RetryPolicy(max_attempts=1),
        results_dir=tmp_path,
    )
    stop_reason, run_id = HarnessLoop(engine, config).run("do something")
    assert stop_reason == "engine_error"

    meta = json.loads((tmp_path / f"{run_id}.meta.json").read_text())
    assert meta["status"] == "failed"
    assert meta["stop_reason"] == "engine_error"

    lines = [json.loads(l) for l in (tmp_path / f"{run_id}.jsonl").read_text().splitlines()]
    assert any(l["kind"] == "error" for l in lines)
