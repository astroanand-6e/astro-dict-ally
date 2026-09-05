"""Essential: context management — measure prompt tokens against the model's
window and compact (summarise/evict oldest turns) when approaching it,
always preserving the system prompt and the most recent turn. Emits a
`compaction` transcript line when it fires."""

import json

from server.harness.engine import StubEngine, ToolCallRequest, ToolCallTurn
from server.harness.loop import HarnessConfig, HarnessLoop
from server.harness.policy import Message, RetryPolicy, maybe_compact


def test_compaction_keeps_system_prompt_and_most_recent_turn():
    messages = [
        Message("system", "SYS"),
        Message("user", "x" * 200),
        Message("assistant", "y" * 200),
        Message("tool", "z" * 200),
        Message("user", "MOST RECENT"),
    ]
    new_messages, compacted = maybe_compact(messages, context_window=50, threshold_ratio=0.5)
    assert compacted is True
    assert new_messages[0].role == "system" and new_messages[0].text == "SYS"
    assert new_messages[-1].text == "MOST RECENT"
    assert len(new_messages) < len(messages)


def test_compaction_is_a_noop_when_well_under_the_window():
    messages = [Message("system", "SYS"), Message("user", "short")]
    new_messages, compacted = maybe_compact(messages, context_window=16384, threshold_ratio=0.8)
    assert compacted is False
    assert new_messages == messages


def test_compaction_fires_mid_run_and_is_logged(tmp_path):
    big_call = ToolCallTurn(
        calls=[
            ToolCallRequest(
                call_id="c1",
                name="read_eval_file",
                arguments={"filename": "codeswitch_bench.md"},
            )
        ]
    )
    turns = [big_call] * 6
    engine = StubEngine(turns)
    config = HarnessConfig(
        model="stub",
        task="noop",
        step_cap=6,
        max_consecutive_rejections=100,
        context_window=80,  # tiny, forces compaction as the transcript grows
        compaction_threshold_ratio=0.5,
        retry=RetryPolicy(max_attempts=1),
        results_dir=tmp_path,
    )
    stop_reason, run_id = HarnessLoop(engine, config).run("do something")

    lines = (tmp_path / f"{run_id}.jsonl").read_text().splitlines()
    kinds = [json.loads(l)["kind"] for l in lines]
    assert "compaction" in kinds
