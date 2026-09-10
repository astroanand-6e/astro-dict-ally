"""Tests for the incremental Hermes demultiplexer.

Every test here feeds the *same* reply in different chunk shapes, because the
whole reason this module exists is that chunk boundaries fall in arbitrary
places. A parser that passes on whole-reply input and fails on
one-character-at-a-time input is exactly the bug this suite is for.
"""

from __future__ import annotations

from server.s2s.stream_parser import HermesStreamParser, StreamEvent


def run(chunks) -> tuple[list[StreamEvent], HermesStreamParser]:
    parser = HermesStreamParser()
    events: list[StreamEvent] = []
    for chunk in chunks:
        events.extend(parser.feed(chunk))
    events.extend(parser.finish())
    return events, parser


def by_char(text: str):
    return list(text)


def spoken(events) -> str:
    return "".join(e.text for e in events if e.kind == "reply")


def thought(events) -> str:
    return "".join(e.text for e in events if e.kind == "thought")


REPLY = (
    "<think>User wants Safari. Plan: launch it.</think>"
    '<tool_call>{"name": "launch_app", "arguments": {"app_name": "Safari"}}</tool_call>'
    "Done! Safari open kar diya hai."
)


def test_splits_thought_reply_and_tool_call_from_one_whole_chunk():
    # Arrange / Act
    events, parser = run([REPLY])

    # Assert
    assert thought(events) == "User wants Safari. Plan: launch it."
    assert spoken(events) == "Done! Safari open kar diya hai."
    assert parser.tool_calls == [
        {"name": "launch_app", "arguments": {"app_name": "Safari"}}
    ]


def test_produces_identical_output_when_fed_one_character_at_a_time():
    whole, _ = run([REPLY])
    streamed, parser = run(by_char(REPLY))

    assert spoken(streamed) == spoken(whole)
    assert thought(streamed) == thought(whole)
    assert parser.tool_calls == [
        {"name": "launch_app", "arguments": {"app_name": "Safari"}}
    ]


def test_never_leaks_a_partial_tag_into_the_spoken_channel():
    # The failure this whole module exists to prevent: speaking "<thi".
    events, _ = run(by_char(REPLY))
    for event in events:
        if event.kind == "reply":
            assert "<" not in event.text, f"partial tag leaked: {event.text!r}"


def test_emits_reply_text_before_generation_finishes():
    # Streaming is pointless if nothing arrives until finish(); assert that a
    # reply delta shows up from feed(), not only from the final flush.
    parser = HermesStreamParser()
    early = list(parser.feed("Namaste! Main "))
    assert [e.text for e in early if e.kind == "reply"] == ["Namaste! Main "]


def test_holds_back_a_trailing_partial_tag_until_it_resolves():
    parser = HermesStreamParser()
    held = list(parser.feed("Okay <thi"))
    assert spoken(held) == "Okay "

    rest = list(parser.feed("nk>secret</think> done"))
    assert thought(rest) == "secret"
    assert spoken(rest) == " done"


def test_releases_held_text_at_finish_when_it_was_not_a_tag_after_all():
    # "3 < 4" must not be swallowed just because it starts like "<think>".
    events, _ = run(["The value is 3 <"])
    assert spoken(events) == "The value is 3 <"


def test_reports_malformed_tool_call_json_instead_of_dropping_it():
    events, parser = run(['<tool_call>{"name": broken}</tool_call>ok'])
    errors = [e for e in events if e.kind == "tool_call" and e.payload.get("error")]
    assert len(errors) == 1
    assert parser.tool_calls == []
    assert spoken(events) == "ok"


def test_reports_a_tool_call_truncated_by_the_token_budget():
    events, _ = run(['<tool_call>{"name": "launch_app"'])
    truncated = [e for e in events if e.kind == "tool_call"]
    assert len(truncated) == 1
    assert truncated[0].payload["error"] == "truncated"


def test_extracts_clicky_point_tags_as_visual_targets_not_speech():
    events, parser = run(["Look [POINT:400,250:Save button] right there"])

    assert spoken(events) == "Look  right there"
    assert parser.visual_targets == [
        {"shape": "point", "x": 400, "y": 250, "label": "Save button"}
    ]


def test_extracts_clicky_rect_tags_across_a_chunk_boundary():
    events, parser = run(["Check [RECT:10,20,", "30,40:toolbar] now"])

    assert spoken(events) == "Check  now"
    assert parser.visual_targets == [
        {"shape": "rect", "x": 10, "y": 20, "w": 30, "h": 40, "label": "toolbar"}
    ]


def test_unclosed_think_block_never_becomes_speech():
    events, parser = run(["<think>still deliberating when the budget ran out"])
    assert spoken(events) == ""
    assert parser.thought.startswith("still deliberating")
