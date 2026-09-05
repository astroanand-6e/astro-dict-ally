"""Local HTTP VLM server, so a non-Python frontend (Astro) can use the
Python/MLX vision-language backend for screen context — the sibling of
`server/asr/serve_http.py` for images instead of audio. See
`docs/VLM-SERVER.md` for the ratified wire contract, the coordinate
conversion this server performs, and measured latency/RSS/accuracy.

Astro's Rust side (`src-tauri/src/managers/vlm_client.rs`, T-056) is already
written and merged against the contract below — it is NOT this task's to
change. This file exists to give that client something real to talk to.

Run from the repo root (not from `server/` — same reason as the ASR server:
the interpreter path and the module path are both resolved against the
root). MLX needs a real GPU; under this harness's default bash sandbox you
get `[metal::load_device] No Metal device available` — run with the sandbox
disabled for any command that loads the model:

    ./server/.venv/bin/python -m uvicorn server.vlm.serve_http:app \
        --host 127.0.0.1 --port 8767

It refuses to start without VLM_HTTP_TOKEN_FILE (or VLM_HTTP_TOKEN); see
`_load_token`. Mirrors `server/asr/serve_http.py`'s `_load_token` exactly —
same file-over-env-var reasoning (a process's environment is world-readable
via `ps` on macOS), same 0600-permission check.

The backend loads once at startup (kept warm across requests), same
reasoning as ASR: model load is the expensive part (~seconds), one
`/describe` call is not.

## Coordinate convention — read `docs/LFM-GROUNDING.md` (T-057) before
touching any of the grounding code below

LFM2.5-VL-3B's own README documents its grounding format as a bounding box
`[xmin, ymin, xmax, ymax]`, **normalized integer coordinates in [0, 1000]**
— not raw pixel `x,y`. T-057's sweep measured naive raw-pixel prompting at
0/4 in-box across four synthetic targets; the documented normalized-1000
bbox format at 3/4 in-box, with 10-30px error on the hits. This server
always asks in the documented format (`GROUNDING_PREAMBLE` below) and always
converts the model's normalized-1000 bbox back to real pixels using the
*actual* uploaded image's dimensions (read via PIL, not assumed) before
handing anything back to the caller — getting this step wrong would
silently reproduce T-055's original 0/4 failure behind this server's own
API.
"""

import hmac
import io
import os
import pathlib
import re
import tempfile
from typing import Any, Dict, Optional, Tuple

from fastapi import Depends, FastAPI, File, Form, Header, HTTPException, UploadFile

from .registry import make_adapter

BACKEND = os.environ.get("VLM_HTTP_BACKEND", "lfm2.5-vl-3b")

TOKEN_HEADER = "x-astro-vlm-token"

# Sent ahead of every caller-supplied prompt. Conditional ("when asked to
# locate...") so it does not derail prompts that have nothing to do with
# grounding — e.g. "describe this screen" should still get a plain-English
# answer, not a bounding box nobody asked for. When the prompt *does* ask to
# locate/find/click something, this is what makes the model answer in the
# format its own README documents (normalized-1000 bbox) instead of guessing
# at raw pixels, which T-057 measured at 0/4 in-box.
GROUNDING_PREAMBLE = (
    "When asked to locate, find, or click a UI element, respond with its "
    "bounding box as a JSON-style list [xmin, ymin, xmax, ymax], using "
    "integer coordinates normalized to a 0-1000 scale where (0,0) is the "
    "top-left corner and (1000,1000) is the bottom-right corner of the "
    "image. Do not answer with raw pixel coordinates. For any other "
    "question, answer normally in plain text.\n\n"
)

# Matches a run of 4 integers/floats, comma-separated, optionally wrapped in
# `[...]`/`(...)`. Deliberately permissive (mirrors grounding_diag.py's
# `_parse_numbers`) since the model does not always wrap its answer in
# brackets even when asked to.
_BBOX_RE = re.compile(
    r"[\[\(]?\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*"
    r"(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*[\]\)]?"
)


def _load_token() -> str:
    """See `server/asr/serve_http.py`'s `_load_token` — identical reasoning,
    duplicated rather than imported so the two servers stay independently
    readable and one doesn't quietly change the other's auth behavior."""
    path = os.environ.get("VLM_HTTP_TOKEN_FILE")
    if path:
        token_path = pathlib.Path(path).expanduser()
        try:
            token = token_path.read_text(encoding="utf-8").strip()
        except OSError as exc:
            raise RuntimeError(f"VLM_HTTP_TOKEN_FILE unreadable: {exc}") from exc
        mode = token_path.stat().st_mode & 0o777
        if mode & 0o077:
            raise RuntimeError(
                f"VLM_HTTP_TOKEN_FILE {token_path} is group/world readable "
                f"(mode {mode:o}); run: chmod 600 {token_path}"
            )
        if not token:
            raise RuntimeError(f"VLM_HTTP_TOKEN_FILE {token_path} is empty")
        return token

    token = os.environ.get("VLM_HTTP_TOKEN", "").strip()
    if token:
        return token

    raise RuntimeError(
        "Refusing to start without authentication. Set VLM_HTTP_TOKEN_FILE to a "
        "0600 file holding a shared secret (preferred), or VLM_HTTP_TOKEN. "
        "Astro's Rust client writes its token to "
        "~/Library/Application Support/com.anand.astro/vlm-token — point "
        "VLM_HTTP_TOKEN_FILE at that same path so the two sides share a secret."
    )


TOKEN = _load_token()


def require_token(**kwargs: str) -> None:
    """Rejects a request whose token header is missing or wrong.
    `hmac.compare_digest` for the same timing-attack reason as ASR's."""
    supplied = kwargs.get("x_astro_vlm_token") or ""
    if not hmac.compare_digest(supplied, TOKEN):
        raise HTTPException(status_code=401, detail="unauthorized")


async def authorize(x_astro_vlm_token: str = Header(default="")) -> None:
    require_token(x_astro_vlm_token=x_astro_vlm_token)


app = FastAPI()
adapter = make_adapter(BACKEND)

MODEL_ID = getattr(adapter, "model_repo", None) or None


@app.on_event("startup")
def _load() -> None:
    adapter.load()


@app.get("/health")
def health() -> dict:
    """Unauthenticated on purpose, mirrors ASR's `/health` exactly — a
    liveness probe a client can hit before it has a token."""
    return {"status": "ok"}


@app.get("/config")
def config(_: None = Depends(authorize)) -> dict:
    """Backend/model, for a client that has already authenticated. Used by
    `HttpVlmClient::probe` to prove "this is our server", the same
    identity-vs-liveness distinction ASR's `/config` exists for."""
    return {"backend": BACKEND, "model": MODEL_ID}


def _parse_bbox_normalized_1000(text: str) -> Optional[Tuple[float, float, float, float]]:
    """Pulls the first plausible 4-number bbox out of the model's raw text
    and returns it as (xmin, ymin, xmax, ymax) IF all four values are within
    the documented [0, 1000] range and the box is non-degenerate (xmin <
    xmax, ymin < ymax). Returns None otherwise — including when the model
    answered in plain prose with no bbox at all, which is the expected,
    non-error outcome for a non-grounding prompt."""
    m = _BBOX_RE.search(text)
    if not m:
        return None
    xmin, ymin, xmax, ymax = (float(g) for g in m.groups())
    if not all(0 <= v <= 1000 for v in (xmin, ymin, xmax, ymax)):
        return None
    if xmin >= xmax or ymin >= ymax:
        return None
    return xmin, ymin, xmax, ymax


def _bbox_to_tool_call(
    bbox_1000: Tuple[float, float, float, float], image_w: int, image_h: int
) -> Dict[str, Any]:
    """Converts a normalized-1000 bbox to real pixel coordinates using the
    *actual* uploaded image's dimensions — not a hardcoded canvas size, since
    a live screenshot's resolution varies by display and this server has no
    control over what the caller sends.

    The `note` field is deliberate, not decoration: T-057 measured this
    convention at 3/4 in-box with 10-30px error on the hits (2-6% of an
    800x500 test canvas's height) and one full miss. A caller silently
    trusting `center_px` as exact would be trusting a number this project has
    already shown can be tens of pixels off, or simply wrong."""
    xmin, ymin, xmax, ymax = bbox_1000
    px0, py0 = xmin / 1000 * image_w, ymin / 1000 * image_h
    px1, py1 = xmax / 1000 * image_w, ymax / 1000 * image_h
    cx, cy = (px0 + px1) / 2, (py0 + py1) / 2
    return {
        "type": "bbox",
        "bbox_normalized_1000": [xmin, ymin, xmax, ymax],
        "bbox_px": [round(px0, 1), round(py0, 1), round(px1, 1), round(py1, 1)],
        "center_px": [round(cx, 1), round(cy, 1)],
        "image_size_px": [image_w, image_h],
        "note": (
            "Grounding coordinates are the model's best guess, not a "
            "certainty. Measured (docs/LFM-GROUNDING.md, T-057): 3/4 targets "
            "landed in-box with 10-30px error; one target missed entirely. "
            "A caller acting on center_px should expect single-digit-to-30px "
            "error on a hit, and a nonzero chance of a clean miss."
        ),
    }


@app.post("/describe")
async def describe(
    image: UploadFile = File(...),
    prompt: str = Form(...),
    _: None = Depends(authorize),
) -> dict:
    data = await image.read()

    try:
        from PIL import Image

        with Image.open(io.BytesIO(data)) as im:
            image_w, image_h = im.size
    except Exception as exc:  # noqa: BLE001 — a bad/corrupt upload is a client error
        raise HTTPException(status_code=400, detail=f"unreadable image: {exc}") from None

    full_prompt = GROUNDING_PREAMBLE + prompt

    with tempfile.NamedTemporaryFile(suffix=".png") as f:
        f.write(data)
        f.flush()
        result = adapter.ground(f.name, full_prompt)

    if result.error:
        raise HTTPException(status_code=500, detail=result.error)

    text = result.raw_text
    bbox = _parse_bbox_normalized_1000(text)
    tool_call = _bbox_to_tool_call(bbox, image_w, image_h) if bbox else None

    return {"text": text, "tool_call": tool_call, "raw": text}
