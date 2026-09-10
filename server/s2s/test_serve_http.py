"""Tests for `server/s2s/serve_http.py` — no GPU, no 12B weights, no network.

Same trick as `server/vlm/test_serve_http.py`: the pipeline object is
constructed at import time but loads nothing until `warmup()`, so every test
here monkeypatches `serve_http.pipeline.stream_reply` and never lets MLX be
touched. `TestClient(app)` is used *without* the `with` form on purpose —
that is what skips the `@app.on_event("startup")` hook.

Run:

    ./server/.venv/bin/python -m unittest server.s2s.test_serve_http -v
"""

import importlib
import json
import os
import stat
import tempfile
import unittest
from pathlib import Path

from server.s2s.stream_parser import StreamEvent


def _forget_module():
    """Drops both the cached module *and* the parent package attribute.

    Popping `sys.modules` alone is not enough: `from server.s2s import
    serve_http` would find the stale attribute still bound on the package and
    never re-execute the module — so the import-time token check under test
    would silently not run.
    """
    import sys

    import server.s2s

    sys.modules.pop("server.s2s.serve_http", None)
    if hasattr(server.s2s, "serve_http"):
        delattr(server.s2s, "serve_http")


def _make_app(token: str):
    """0600 token file first, then a fresh import — `_load_token()` runs at
    import time, so the env var has to be set before the module exists."""
    tmpdir = tempfile.mkdtemp()
    token_path = Path(tmpdir) / "s2s-token"
    token_path.write_text(token, encoding="utf-8")
    os.chmod(token_path, stat.S_IRUSR | stat.S_IWUSR)  # 0600
    os.environ["S2S_HTTP_TOKEN_FILE"] = str(token_path)

    _forget_module()
    return importlib.import_module("server.s2s.serve_http")


def _parse_sse(body: str):
    """SSE frames back into dicts, so assertions read in terms of events."""
    return [
        json.loads(line[len("data: ") :])
        for line in body.splitlines()
        if line.startswith("data: ")
    ]


class ReplyStreamTests(unittest.TestCase):
    def setUp(self):
        self.serve_http = _make_app("test-token-123")
        from fastapi.testclient import TestClient

        self.client = TestClient(self.serve_http.app)
        # Pretend the brain is already resident so the "loading" status is not
        # emitted in tests that are not about it.
        self.serve_http.pipeline.llm_model = object()

    def _stub_stream(self, events):
        self.serve_http.pipeline.stream_reply = lambda *a, **k: iter(events)

    def test_health_is_unauthenticated(self):
        response = self.client.get("/health")
        self.assertEqual(response.status_code, 200)
        self.assertEqual(response.json()["status"], "ok")

    def test_config_requires_a_token(self):
        self.assertEqual(self.client.get("/config").status_code, 401)

    def test_config_reports_the_surface_identity_key(self):
        # The Rust client probes on this field to tell Astro's own server
        # apart from anything else that happens to answer port 8769.
        response = self.client.get("/config", headers={"x-astro-s2s-token": "test-token-123"})
        self.assertEqual(response.status_code, 200)
        self.assertEqual(response.json()["surface"], "s2s")
        self.assertTrue(response.json()["streaming"])

    def test_reply_stream_requires_a_token(self):
        response = self.client.post("/reply/stream", json={"text": "hello"})
        self.assertEqual(response.status_code, 401)

    def test_reply_stream_rejects_empty_text(self):
        response = self.client.post(
            "/reply/stream",
            json={"text": "   "},
            headers={"x-astro-s2s-token": "test-token-123"},
        )
        self.assertEqual(response.status_code, 400)

    def test_reply_stream_emits_one_sse_frame_per_event(self):
        self._stub_stream(
            [
                StreamEvent(kind="reply", text="Namaste"),
                StreamEvent(kind="reply", text="! "),
                StreamEvent(kind="done", payload={"reply": "Namaste!"}),
            ]
        )
        response = self.client.post(
            "/reply/stream",
            json={"text": "hi"},
            headers={"x-astro-s2s-token": "test-token-123"},
        )
        self.assertEqual(response.status_code, 200)
        self.assertTrue(response.headers["content-type"].startswith("text/event-stream"))

        events = _parse_sse(response.text)
        kinds = [e["kind"] for e in events]
        self.assertEqual(kinds, ["status", "reply", "reply", "done"])
        self.assertEqual(events[0]["text"], "thinking")
        self.assertEqual(events[-1]["payload"]["reply"], "Namaste!")

    def test_cold_start_is_announced_before_the_brain_loads(self):
        # A 16 GB machine pays a multi-second load on first turn
        # (docs/MEMORY-BUDGET.md §4). It must show as "loading", not as a stall.
        self.serve_http.pipeline.llm_model = None
        self._stub_stream([StreamEvent(kind="done", payload={"reply": ""})])
        response = self.client.post(
            "/reply/stream",
            json={"text": "hi"},
            headers={"x-astro-s2s-token": "test-token-123"},
        )
        statuses = [e["text"] for e in _parse_sse(response.text) if e["kind"] == "status"]
        self.assertEqual(statuses, ["loading", "thinking"])

    def test_generation_failure_arrives_as_an_error_event_not_a_500(self):
        # The response is already 200 by the time generation starts, so a
        # raised exception has to travel as an event or the UI spins forever.
        def boom(*_a, **_k):
            raise RuntimeError("metal out of memory")
            yield  # pragma: no cover - makes this a generator

        self.serve_http.pipeline.stream_reply = boom

        response = self.client.post(
            "/reply/stream",
            json={"text": "hi"},
            headers={"x-astro-s2s-token": "test-token-123"},
        )
        self.assertEqual(response.status_code, 200)
        errors = [e for e in _parse_sse(response.text) if e["kind"] == "error"]
        self.assertEqual(len(errors), 1)
        self.assertIn("metal out of memory", errors[0]["text"])

    def test_thought_and_reply_stay_on_separate_channels(self):
        # The whole point of the split: private deliberation must never be
        # indistinguishable from what gets spoken aloud.
        self._stub_stream(
            [
                StreamEvent(kind="thought", text="user wants Safari"),
                StreamEvent(kind="reply", text="Opening Safari"),
            ]
        )
        response = self.client.post(
            "/reply/stream",
            json={"text": "open safari"},
            headers={"x-astro-s2s-token": "test-token-123"},
        )
        events = _parse_sse(response.text)
        spoken = [e["text"] for e in events if e["kind"] == "reply"]
        self.assertEqual(spoken, ["Opening Safari"])
        self.assertNotIn("user wants Safari", "".join(spoken))


class TokenLoadingTests(unittest.TestCase):
    def test_refuses_to_start_without_a_token(self):
        import sys

        os.environ.pop("S2S_HTTP_TOKEN_FILE", None)
        os.environ.pop("S2S_HTTP_TOKEN", None)
        _forget_module()
        with self.assertRaises(RuntimeError):
            importlib.import_module("server.s2s.serve_http")

    def test_refuses_a_world_readable_token_file(self):
        import sys

        tmpdir = tempfile.mkdtemp()
        token_path = Path(tmpdir) / "s2s-token"
        token_path.write_text("leaky", encoding="utf-8")
        os.chmod(token_path, 0o644)
        os.environ["S2S_HTTP_TOKEN_FILE"] = str(token_path)
        _forget_module()
        with self.assertRaises(RuntimeError):
            importlib.import_module("server.s2s.serve_http")


if __name__ == "__main__":
    unittest.main()
