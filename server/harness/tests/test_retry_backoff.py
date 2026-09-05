"""Essential: retries with exponential backoff + jitter, capped; retryable
vs. terminal failures are distinguished — a terminal failure must not be
retried at all."""

import random

import pytest

from server.harness.engine import EngineError
from server.harness.policy import RetryPolicy, call_with_retry


def test_backoff_delay_grows_exponentially_and_is_capped():
    policy = RetryPolicy(max_attempts=5, base_delay_s=0.1, max_delay_s=1.0, jitter_s=0.0)
    rand = random.Random(0)
    delays = [policy.delay_for(a, rand) for a in range(5)]
    assert delays == [0.1, 0.2, 0.4, 0.8, 1.0]  # last one capped, not 1.6


def test_transient_failure_is_retried_until_it_succeeds():
    calls = {"n": 0}

    def flaky():
        calls["n"] += 1
        if calls["n"] < 3:
            raise EngineError("transient", retryable=True)
        return "ok"

    sleeps = []
    result = call_with_retry(
        flaky,
        RetryPolicy(max_attempts=5, base_delay_s=0.01, max_delay_s=0.05, jitter_s=0.0),
        is_retryable=lambda e: getattr(e, "retryable", False),
        sleep=sleeps.append,
        rand=random.Random(0),
    )
    assert result == "ok"
    assert calls["n"] == 3
    assert len(sleeps) == 2  # two retries before the third, successful attempt


def test_terminal_failure_is_never_retried():
    calls = {"n": 0}

    def always_terminal():
        calls["n"] += 1
        raise EngineError("bad output", retryable=False)

    sleeps = []
    with pytest.raises(EngineError):
        call_with_retry(
            always_terminal,
            RetryPolicy(max_attempts=5, base_delay_s=0.01, max_delay_s=0.05, jitter_s=0.0),
            is_retryable=lambda e: getattr(e, "retryable", False),
            sleep=sleeps.append,
            rand=random.Random(0),
        )
    assert calls["n"] == 1  # no retry at all
    assert sleeps == []


def test_retries_are_capped_at_max_attempts():
    calls = {"n": 0}

    def always_retryable():
        calls["n"] += 1
        raise EngineError("transient", retryable=True)

    sleeps = []
    with pytest.raises(EngineError):
        call_with_retry(
            always_retryable,
            RetryPolicy(max_attempts=3, base_delay_s=0.01, max_delay_s=0.05, jitter_s=0.0),
            is_retryable=lambda e: getattr(e, "retryable", False),
            sleep=sleeps.append,
            rand=random.Random(0),
        )
    assert calls["n"] == 3
    assert len(sleeps) == 2
