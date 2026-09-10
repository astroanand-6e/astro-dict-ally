"""Local HTTP server for streamed conversational replies — Surface B's brain.

Fourth of the model servers in this repo and deliberately the same shape as
the other three: `server/asr/serve_http.py` (8766), `server/vlm/serve_http.py`
(8767), `server/tts/serve_http.py` (8768). Same token-file auth, same
`/health` + `/config` pair, same one-model-per-process rule. If you change
auth or lifecycle here, change it in all four or in none.

The one thing that is *not* like the others: the unit of work is a **stream**,
not a request/response. `POST /reply/stream` returns Server-Sent Events, one
per parsed chunk, because the measured brain latency for a single turn is
~2.4 s (`docs/PRODUCT-SURFACES.md` §7) and a conversational surface that shows
nothing for 2.4 s reads as broken. SSE rather than a WebSocket because the
traffic is strictly one-directional once the turn starts — cancellation is a
dropped connection, which SSE handles natively and which costs no protocol.

Run it by hand from the repo root (not from `server/`):

    ./server/.venv/bin/python -m uvicorn server.s2s.serve_http:app \
        --host 127.0.0.1 --port 8769

It refuses to start without S2S_HTTP_TOKEN_FILE; see `_load_token`.
"""

from __future__ import annotations

import asyncio
import hmac
import json
import os
import pathlib
import queue
import threading
from typing import Any, Dict, Iterator, Optional

from fastapi import Depends, FastAPI, Header, HTTPException, Request
from fastapi.responses import StreamingResponse
from pydantic import BaseModel

from .pipeline import HERMES_SYSTEM_PROMPT, SpeechToSpeechPipeline

TOKEN_HEADER = "x-astro-s2s-token"

ASR_BACKEND = os.environ.get("S2S_ASR_BACKEND", "astro")
TTS_ENGINE = os.environ.get("S2S_TTS_ENGINE", "kokoro")
ALLOW_HINDI = os.environ.get("TTS_ALLOW_HINDI_VOICES", "").lower() in ("1", "true", "yes")

# The brain is loaded on the first turn, not at startup. Unlike the other three
# servers this one holds a 12B model, and `docs/MEMORY-BUDGET.md` §4 is explicit
# that on the 16 GB tier it cannot be co-resident with everything else — so the
# honest default is to pay a visible cold start on first use rather than to take
# the memory the moment the process exists.
EAGER_WARMUP = os.environ.get("S2S_EAGER_WARMUP", "").lower() in ("1", "true", "yes")


def _load_token() -> str:
    """Reads the shared secret, refusing to start without one.

    Same reasoning as its three siblings: loopback binding is not access
    control, and a 0600 file beats an env var because a process environment is
    world-readable via `ps` on macOS. This server is the most sensitive of the
    four — the request body is what the user said and the response is the
    model's reasoning about their screen.
    """
    path = os.environ.get("S2S_HTTP_TOKEN_FILE")
    if path:
        token_path = pathlib.Path(path).expanduser()
        try:
            token = token_path.read_text(encoding="utf-8").strip()
        except OSError as exc:
            raise RuntimeError(f"S2S_HTTP_TOKEN_FILE unreadable: {exc}") from exc
        mode = token_path.stat().st_mode & 0o777
        if mode & 0o077:
            raise RuntimeError(
                f"S2S_HTTP_TOKEN_FILE {token_path} is group/world readable "
                f"(mode {mode:o}); run: chmod 600 {token_path}"
            )
        if not token:
            raise RuntimeError(f"S2S_HTTP_TOKEN_FILE {token_path} is empty")
        return token

    token = os.environ.get("S2S_HTTP_TOKEN", "").strip()
    if token:
        return token

    raise RuntimeError(
        "Refusing to start without authentication. Set S2S_HTTP_TOKEN_FILE to a "
        "0600 file holding a shared secret (preferred), or S2S_HTTP_TOKEN. Astro "
        "writes that file itself and points S2S_HTTP_TOKEN_FILE at it."
    )


TOKEN = _load_token()


def require_token(**kwargs: str) -> None:
    """Rejects a request whose token header is missing or wrong.

    `hmac.compare_digest` rather than `==`, for the same timing reason the
    other three servers give.
    """
    supplied = kwargs.get("x_astro_s2s_token") or ""
    if not hmac.compare_digest(supplied, TOKEN):
        raise HTTPException(status_code=401, detail="unauthorized")


async def authorize(x_astro_s2s_token: str = Header(default="")) -> None:
    require_token(x_astro_s2s_token=x_astro_s2s_token)


app = FastAPI()

pipeline = SpeechToSpeechPipeline(
    asr_backend=ASR_BACKEND,
    tts_engine=TTS_ENGINE,
    allow_hindi_voices=ALLOW_HINDI,
)

# One turn at a time. The brain is a single MLX model with one KV cache; two
# concurrent generations would interleave into each other's state and produce
# two corrupted replies rather than two slow ones. Rejecting the second caller
# loudly beats corrupting both silently.
_turn_lock = threading.Lock()


class ReplyRequest(BaseModel):
    text: str
    """What the user said, already transcribed. ASR stays on the ASR server."""

    image_path: Optional[str] = None
    """Optional screenshot for screen-aware turns (`docs/SCREEN-CONTEXT.md`)."""

    max_tokens: int = 300


@app.on_event("startup")
def _load() -> None:
    if EAGER_WARMUP:
        pipeline.warmup()


@app.get("/health")
def health() -> dict:
    """Unauthenticated liveness only, reporting nothing else — an unauthenticated
    caller learning which model is resident is reconnaissance, not a feature."""
    return {"status": "ok"}


@app.get("/config")
def config(_: None = Depends(authorize)) -> dict:
    """What this process can do, for a client that has authenticated.

    `surface: "s2s"` is the identity key the Rust client probes on: it is the
    one field only this server's `/config` emits, so "something answered 8769"
    and "Astro's reply server answered 8769" stay distinguishable facts.
    """
    return {
        "surface": "s2s",
        "asr_backend": ASR_BACKEND,
        "tts_engine": TTS_ENGINE,
        "streaming": True,
        "brain_loaded": pipeline.llm_model is not None,
        "system_prompt_chars": len(HERMES_SYSTEM_PROMPT),
    }


def _sse(event: Dict[str, Any]) -> str:
    """One SSE frame. `json.dumps` guarantees no embedded newline breaks framing."""
    return f"data: {json.dumps(event, ensure_ascii=False)}\n\n"


def _generate_frames(request: ReplyRequest) -> Iterator[str]:
    """Runs one turn, yielding SSE frames. Blocking — call it off the event loop."""
    if not _turn_lock.acquire(blocking=False):
        yield _sse({"kind": "error", "text": "a turn is already in progress"})
        return
    try:
        # Told before the model loads, so a 16 GB cold start shows as
        # "loading" rather than as an unexplained multi-second stall —
        # `docs/PRODUCT-SURFACES.md` §4 item 3 names that explicitly.
        if pipeline.llm_model is None:
            yield _sse({"kind": "status", "text": "loading"})
        yield _sse({"kind": "status", "text": "thinking"})
        for event in pipeline.stream_reply(
            request.text,
            image_path=request.image_path,
            max_tokens=request.max_tokens,
        ):
            yield _sse(event.to_dict())
    except Exception as exc:  # noqa: BLE001 - the stream is the only error channel
        # The response status is already 200 by the time generation starts, so
        # a failure has to travel as an event. Swallowing it would leave the
        # UI spinning forever on a turn that is never coming.
        yield _sse({"kind": "error", "text": f"{type(exc).__name__}: {exc}"})
    finally:
        _turn_lock.release()


@app.post("/reply/stream")
async def reply_stream(
    request: ReplyRequest,
    http_request: Request,
    _: None = Depends(authorize),
) -> StreamingResponse:
    """Stream one conversational reply as Server-Sent Events.

    Event kinds, all carrying `kind` plus `text` and/or `payload`:
    `status`, `thought`, `reply`, `tool_call`, `visual_target`, `done`,
    `error`. `reply` deltas are the only ones safe to speak; `thought` is the
    model's private deliberation and must never reach TTS.
    """
    text = request.text.strip()
    if not text:
        raise HTTPException(status_code=400, detail="text is empty")

    frames: "queue.Queue[Optional[str]]" = queue.Queue(maxsize=64)

    def produce() -> None:
        try:
            for frame in _generate_frames(request):
                frames.put(frame)
        finally:
            frames.put(None)

    # MLX generation is synchronous and CPU/GPU-bound; running it on the event
    # loop would block every other request, including `/health`. A worker
    # thread plus a bounded queue keeps the loop free and applies backpressure
    # if the client reads slower than the model generates.
    worker = threading.Thread(target=produce, name="s2s-turn", daemon=True)
    worker.start()

    async def drain():
        loop = asyncio.get_running_loop()
        while True:
            if await http_request.is_disconnected():
                # Client hung up — barge-in, window closed, or cancel. Stop
                # forwarding; the worker finishes its current turn and exits.
                break
            frame = await loop.run_in_executor(None, frames.get)
            if frame is None:
                break
            yield frame

    return StreamingResponse(
        drain(),
        media_type="text/event-stream",
        headers={"Cache-Control": "no-store", "X-Accel-Buffering": "no"},
    )
