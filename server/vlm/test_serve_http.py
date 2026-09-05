"""Tests for `serve_http.py`, run without a GPU, without downloading/loading
LFM2.5-VL-3B, and without a real network round trip.

Plain `unittest` rather than `pytest` — this venv (see `docs/LFM-GROUNDING.md`
on which venv to use) has `fastapi`/`starlette`'s `TestClient` but not
`pytest`, and stdlib `unittest` needs nothing extra.

The trick that keeps this GPU-free: `Lfm25VL3BAdapter()` (constructed by
`make_adapter` at module import time) only loads the model inside its
`.load()` method — construction itself just sets attributes. Every test here
monkeypatches `serve_http.adapter.ground` directly, so `.load()` (and MLX/
Metal) is never touched, and `TestClient(app)` is used *without* the `with`
context-manager form specifically because that is what skips FastAPI's
`@app.on_event("startup")` hook (verified: plain `TestClient(app).get(...)`
does not run lifespan/startup handlers in this Starlette version) — so
`adapter.load()` never runs even by accident.

Run:

    ./server/.venv/bin/python -m server.vlm.test_serve_http
"""

import io
import os
import stat
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace


def _make_app(token: str):
    """Sets up a 0600 token file and imports `serve_http` fresh against it.
    `_load_token()` runs at import time, so the env var must be set first,
    and each test needing a distinct token gets its own fresh import."""
    import sys

    tmpdir = tempfile.mkdtemp()
    token_path = Path(tmpdir) / "vlm-token"
    token_path.write_text(token, encoding="utf-8")
    os.chmod(token_path, stat.S_IRUSR | stat.S_IWUSR)  # 0600
    os.environ["VLM_HTTP_TOKEN_FILE"] = str(token_path)

    sys.modules.pop("server.vlm.serve_http", None)
    from server.vlm import serve_http

    return serve_http


class DescribeEndpointTests(unittest.TestCase):
    def setUp(self):
        self.serve_http = _make_app("test-token-123")
        from fastapi.testclient import TestClient

        # No `with` block: see module docstring — this is what keeps
        # `adapter.load()` (and MLX/Metal) out of every test.
        self.client = TestClient(self.serve_http.app)

    def _tiny_png(self, size=(800, 500)) -> bytes:
        from PIL import Image

        buf = io.BytesIO()
        Image.new("RGB", size, color=(200, 200, 200)).save(buf, format="PNG")
        return buf.getvalue()

    def test_health_is_unauthenticated(self):
        r = self.client.get("/health")
        self.assertEqual(r.status_code, 200)
        self.assertEqual(r.json(), {"status": "ok"})

    def test_config_requires_token(self):
        r = self.client.get("/config")
        self.assertEqual(r.status_code, 401)

    def test_config_with_valid_token(self):
        r = self.client.get("/config", headers={"x-astro-vlm-token": "test-token-123"})
        self.assertEqual(r.status_code, 200)
        body = r.json()
        self.assertEqual(body["backend"], "lfm2.5-vl-3b")
        self.assertIn("model", body)

    def test_describe_requires_token(self):
        r = self.client.post(
            "/describe",
            files={"image": ("s.png", self._tiny_png(), "image/png")},
            data={"prompt": "describe this"},
        )
        self.assertEqual(r.status_code, 401)

    def test_describe_plain_text_has_null_tool_call(self):
        """A non-grounding prompt: the model answers in prose, no bbox in
        sight, so tool_call must stay null (not an error, not a guess)."""
        self.serve_http.adapter.ground = lambda image_path, instruction, **kw: SimpleNamespace(
            raw_text="There are four blue buttons: Save, Cancel, Delete, Submit.",
            error=None,
        )
        r = self.client.post(
            "/describe",
            files={"image": ("s.png", self._tiny_png(), "image/png")},
            data={"prompt": "Describe this screenshot."},
            headers={"x-astro-vlm-token": "test-token-123"},
        )
        self.assertEqual(r.status_code, 200)
        body = r.json()
        self.assertIn("Save", body["text"])
        self.assertIsNone(body["tool_call"])
        self.assertEqual(body["raw"], body["text"])

    def test_describe_converts_normalized_bbox_to_pixels(self):
        """The documented format (T-057): [xmin,ymin,xmax,ymax] normalized to
        0-1000. On an 800x500 image, [500, 400, 650, 500] must become the
        pixel box (400, 200, 520, 250) — exactly Meredith's Delete-button
        conversion in docs/LFM-GROUNDING.md, reused here as a fixed vector."""
        self.serve_http.adapter.ground = lambda image_path, instruction, **kw: SimpleNamespace(
            raw_text="[500, 400, 650, 500]", error=None
        )
        r = self.client.post(
            "/describe",
            files={"image": ("s.png", self._tiny_png(size=(800, 500)), "image/png")},
            data={"prompt": "Find the Delete button."},
            headers={"x-astro-vlm-token": "test-token-123"},
        )
        self.assertEqual(r.status_code, 200)
        tool_call = r.json()["tool_call"]
        self.assertEqual(tool_call["type"], "bbox")
        self.assertEqual(tool_call["bbox_px"], [400.0, 200.0, 520.0, 250.0])
        self.assertEqual(tool_call["center_px"], [460.0, 225.0])
        self.assertEqual(tool_call["image_size_px"], [800, 500])
        self.assertIn("note", tool_call)

    def test_describe_uses_actual_uploaded_image_size_not_a_fixed_canvas(self):
        """Same normalized bbox, a *different* image size, must convert to a
        different pixel box — proves the conversion reads real dimensions
        off the uploaded PNG rather than assuming the 800x500 test canvas."""
        self.serve_http.adapter.ground = lambda image_path, instruction, **kw: SimpleNamespace(
            raw_text="[500, 400, 650, 500]", error=None
        )
        r = self.client.post(
            "/describe",
            files={"image": ("s.png", self._tiny_png(size=(1600, 1000)), "image/png")},
            data={"prompt": "Find the Delete button."},
            headers={"x-astro-vlm-token": "test-token-123"},
        )
        tool_call = r.json()["tool_call"]
        self.assertEqual(tool_call["bbox_px"], [800.0, 400.0, 1040.0, 500.0])

    def test_describe_rejects_degenerate_bbox_as_no_grounding(self):
        """A malformed/degenerate 4-number answer (xmin >= xmax) must not be
        reported as a confident bbox — better to say "no tool_call" than to
        hand a caller nonsense coordinates."""
        self.serve_http.adapter.ground = lambda image_path, instruction, **kw: SimpleNamespace(
            raw_text="[900, 400, 650, 500]", error=None
        )
        r = self.client.post(
            "/describe",
            files={"image": ("s.png", self._tiny_png(), "image/png")},
            data={"prompt": "Find the Delete button."},
            headers={"x-astro-vlm-token": "test-token-123"},
        )
        self.assertIsNone(r.json()["tool_call"])

    def test_describe_surfaces_adapter_error_as_500(self):
        self.serve_http.adapter.ground = lambda image_path, instruction, **kw: SimpleNamespace(
            raw_text="", error="generation failed: out of memory"
        )
        r = self.client.post(
            "/describe",
            files={"image": ("s.png", self._tiny_png(), "image/png")},
            data={"prompt": "Find the Delete button."},
            headers={"x-astro-vlm-token": "test-token-123"},
        )
        self.assertEqual(r.status_code, 500)
        self.assertIn("out of memory", r.json()["detail"])

    def test_describe_rejects_unreadable_image(self):
        r = self.client.post(
            "/describe",
            files={"image": ("s.png", b"not a png", "image/png")},
            data={"prompt": "Find the Delete button."},
            headers={"x-astro-vlm-token": "test-token-123"},
        )
        self.assertEqual(r.status_code, 400)


class TokenLoadingTests(unittest.TestCase):
    def test_refuses_to_start_without_a_token(self):
        import importlib
        import sys

        os.environ.pop("VLM_HTTP_TOKEN_FILE", None)
        os.environ.pop("VLM_HTTP_TOKEN", None)
        sys.modules.pop("server.vlm.serve_http", None)
        with self.assertRaises(RuntimeError):
            importlib.import_module("server.vlm.serve_http")

    def test_refuses_a_group_readable_token_file(self):
        import sys

        tmpdir = tempfile.mkdtemp()
        token_path = Path(tmpdir) / "vlm-token"
        token_path.write_text("secret", encoding="utf-8")
        os.chmod(token_path, 0o644)  # deliberately too permissive
        os.environ["VLM_HTTP_TOKEN_FILE"] = str(token_path)
        sys.modules.pop("server.vlm.serve_http", None)
        with self.assertRaises(RuntimeError):
            import importlib

            importlib.import_module("server.vlm.serve_http")


if __name__ == "__main__":
    unittest.main()
