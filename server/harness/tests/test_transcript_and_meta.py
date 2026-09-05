"""The wire contract itself: JSONL transcript (one object per line, flushed),
meta.json header/footer, and the `run_id` format."""

import json
import re

from server.harness.engine import FinalAnswerTurn, StubEngine
from server.harness.loop import HarnessConfig, HarnessLoop
from server.harness.policy import RetryPolicy
from server.harness.transcript import make_run_id

_RUN_ID_RE = re.compile(r"^\d{8}T\d{6}\d{6}Z-[a-z0-9.\-]+-[0-9a-f]{6}$")


def test_run_id_format_is_filesystem_safe():
    run_id = make_run_id("gemma-4-12b-unified")
    assert _RUN_ID_RE.match(run_id), run_id
    assert "/" not in run_id and ":" not in run_id


def test_transcript_and_meta_shape(tmp_path):
    engine = StubEngine([FinalAnswerTurn(text="all done")])
    config = HarnessConfig(
        model="stub",
        task="noop",
        step_cap=5,
        token_budget=1000,
        retry=RetryPolicy(max_attempts=1),
        results_dir=tmp_path,
    )
    stop_reason, run_id = HarnessLoop(engine, config).run("do something")
    assert stop_reason == "ok"

    jsonl_path = tmp_path / f"{run_id}.jsonl"
    meta_path = tmp_path / f"{run_id}.meta.json"
    assert jsonl_path.exists() and meta_path.exists()

    required_keys = {
        "ts", "run_id", "step", "kind", "model", "content",
        "tokens_in", "tokens_out", "latency_ms", "error",
    }
    for line in jsonl_path.read_text().splitlines():
        doc = json.loads(line)  # one JSON object per line
        assert required_keys <= set(doc.keys())
        assert doc["run_id"] == run_id

    meta = json.loads(meta_path.read_text())
    for key in ("run_id", "model", "task", "started_at", "status", "step_cap", "token_budget"):
        assert key in meta
    for key in ("ended_at", "steps_used", "tokens_total", "stop_reason"):
        assert key in meta
    assert meta["status"] == "ok"
    assert meta["stop_reason"] == "ok"
