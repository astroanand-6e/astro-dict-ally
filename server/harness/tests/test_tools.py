"""The tool surface itself: validate-before-call rejects unknown tools/bad
arguments/unsafe filenames without executing anything; `execute` only ever
reads from `eval/results/` and never writes or shells out."""

import json

import pytest

from server.harness.tools import ToolValidationError, execute, validate_before_call


def test_unknown_tool_is_rejected():
    with pytest.raises(ToolValidationError):
        validate_before_call("shell_exec", {"cmd": "rm -rf /"})


def test_path_traversal_filename_is_rejected():
    with pytest.raises(ToolValidationError):
        validate_before_call("read_eval_file", {"filename": "../../etc/passwd"})


def test_missing_required_argument_is_rejected():
    with pytest.raises(ToolValidationError):
        validate_before_call("summarize_stat", {"numbers": [1, 2, 3]})  # no 'op'


def test_valid_calls_pass_validation_and_execute_correctly():
    validate_before_call("summarize_stat", {"numbers": [1, 2, 3], "op": "mean"})
    result = json.loads(execute("summarize_stat", {"numbers": [1, 2, 3], "op": "mean"}))
    assert result == {"op": "mean", "value": 2.0}


def test_read_eval_file_reads_a_real_published_file():
    validate_before_call("read_eval_file", {"filename": "codeswitch_bench.md"})
    content = execute("read_eval_file", {"filename": "codeswitch_bench.md"})
    assert not content.startswith("error:")
    assert len(content) > 0


def test_read_eval_file_reports_missing_file_without_raising():
    validate_before_call("read_eval_file", {"filename": "does-not-exist.json"})
    result = execute("read_eval_file", {"filename": "does-not-exist.json"})
    assert result.startswith("error:")
