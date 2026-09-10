"""Local HTTP TTS server, so a non-Python frontend (Astro) can use the
Python/MLX synthesis engines as a speech sink over loopback HTTP.

Third of the three model servers in this repo, and deliberately the same shape
as the other two — `server/asr/serve_http.py` (port 8766) and
`server/vlm/serve_http.py` (port 8767). Same token-file auth, same
`/health` + `/config` pair, same "one loaded model per process" rule. If you
are changing auth or lifecycle here, change it in all three or in none.

Astro starts this itself once `server/setup.sh` has run. To run it by hand,
from the repo root (not from `server/` — the interpreter path and the module
path are both resolved against the root):

    ./server/.venv/bin/python -m uvicorn server.tts.serve_http:app \
        --host 127.0.0.1 --port 8768

It refuses to start without TTS_HTTP_TOKEN_FILE; see `_load_token`.

Unlike the ASR server, the unit of work here is a *reply*, not a span: the
router (`router.py`) segments the text and hands each language run to the
adapter that actually speaks it, because no single engine does mid-utterance
code-switching. That is the whole reason this endpoint takes prose rather
than a pre-segmented list — segmentation is a server concern, not a client
one, so the Rust side never has to learn what a language span is.
"""

from __future__ import annotations

import base64
import hmac
import os
import pathlib

from fastapi import Depends, FastAPI, Header, HTTPException
from pydantic import BaseModel

from .registry import make_default_router

TOKEN_HEADER = "x-astro-tts-token"

# Hindi voices ship in Kokoro v1.0 but nobody on this team has verified their
# quality, so the honest default is off and the router sends Hindi to the
# Unimplemented sink. Flipping this on is a deliberate act, which is why it is
# an env var read at startup rather than a request parameter: a per-request
# flag would let a caller silently opt into unverified output.
ALLOW_HINDI = os.environ.get("TTS_ALLOW_HINDI_VOICES", "").lower() in ("1", "true", "yes")


def _load_token() -> str:
    """Reads the shared secret, refusing to start without one.

    Same reasoning as `asr/serve_http.py::_load_token`: loopback binding is not
    access control, every local process can reach 127.0.0.1, and a file beats
    an env var because a process environment is world-readable via `ps` on
    macOS.

    Synthesized speech is less sensitive than the microphone audio the ASR
    server handles, but the *text* being synthesized is model output about the
    user's screen and documents, so it gets the same treatment rather than a
    weaker one.
    """
    path = os.environ.get("TTS_HTTP_TOKEN_FILE")
    if path:
        token_path = pathlib.Path(path).expanduser()
        try:
            token = token_path.read_text(encoding="utf-8").strip()
        except OSError as exc:
            raise RuntimeError(f"TTS_HTTP_TOKEN_FILE unreadable: {exc}") from exc
        mode = token_path.stat().st_mode & 0o777
        if mode & 0o077:
            raise RuntimeError(
                f"TTS_HTTP_TOKEN_FILE {token_path} is group/world readable "
                f"(mode {mode:o}); run: chmod 600 {token_path}"
            )
        if not token:
            raise RuntimeError(f"TTS_HTTP_TOKEN_FILE {token_path} is empty")
        return token

    token = os.environ.get("TTS_HTTP_TOKEN", "").strip()
    if token:
        return token

    raise RuntimeError(
        "Refusing to start without authentication. Set TTS_HTTP_TOKEN_FILE to a "
        "0600 file holding a shared secret (preferred), or TTS_HTTP_TOKEN. Astro "
        "writes that file itself and points TTS_HTTP_TOKEN_FILE at it."
    )


TOKEN = _load_token()


def require_token(**kwargs: str) -> None:
    """Rejects a request whose token header is missing or wrong.

    `hmac.compare_digest` rather than `==`: string equality short-circuits on
    the first differing byte, which leaks the secret one character at a time to
    a caller that can time responses.
    """
    supplied = kwargs.get("x_astro_tts_token") or ""
    if not hmac.compare_digest(supplied, TOKEN):
        # Deliberately no detail about which part failed.
        raise HTTPException(status_code=401, detail="unauthorized")


async def authorize(x_astro_tts_token: str = Header(default="")) -> None:
    require_token(x_astro_tts_token=x_astro_tts_token)


app = FastAPI()
router = make_default_router(allow_hindi_voices=ALLOW_HINDI)

# Which adapter actually answers for each language, resolved once at startup so
# `/config` can report the truth rather than a hardcoded string. The fallback
# is named separately because "which languages have a real engine" is exactly
# what the settings pane needs in order to avoid offering a voice that will
# silently produce nothing.
SPOKEN_LANGUAGES = sorted(router.by_language.keys())
FALLBACK_NAME = router.fallback.name


class SynthesizeRequest(BaseModel):
    text: str


@app.on_event("startup")
def _load() -> None:
    """Loads every distinct adapter once, up front.

    `by_language` maps several languages onto the *same* adapter instance, so
    dedupe by identity before calling `load()` — loading one Kokoro pipeline
    twice would double the resident weights for no benefit.
    """
    for adapter in {id(a): a for a in router.by_language.values()}.values():
        adapter.load()


@app.get("/health")
def health() -> dict:
    """Unauthenticated on purpose so a client can probe liveness before it has
    a token, but it reports nothing beyond that: engine and voice names are
    useful reconnaissance for anything scanning loopback ports."""
    return {"status": "ok"}


@app.get("/config")
def config(_: None = Depends(authorize)) -> dict:
    """What this process can actually speak, for a client that has
    authenticated.

    `languages` lists only the languages with a real engine behind them.
    Anything absent from that list routes to `fallback`, which returns a
    failed span rather than audio — the settings pane uses this to label a
    language as unavailable instead of letting the user pick silence.
    """
    engines = {}
    for language, adapter in sorted(router.by_language.items()):
        engines[language] = {
            "name": adapter.name,
            "voice": getattr(adapter, "voice", None),
            "sample_rate": getattr(adapter, "sample_rate", 24000),
            "model_disk_size_mb": adapter.model_disk_size_mb,
        }
    return {
        "languages": SPOKEN_LANGUAGES,
        "engines": engines,
        "fallback": FALLBACK_NAME,
        "allow_hindi_voices": ALLOW_HINDI,
    }


@app.post("/synthesize")
async def synthesize(
    request: SynthesizeRequest,
    _: None = Depends(authorize),
) -> dict:
    """Speak one reply, returning 16-bit PCM plus word timings.

    Audio is base64 in JSON rather than a raw body because word timings have
    to travel with it: they are a first-class synthesizer output (see
    `base.py::WordTiming`), and splitting them into a second request would let
    the two drift apart.

    A partial success is still a success — `failed_spans` is reported, not
    raised. `router.synthesize_reply` is explicit that partial speech beats no
    speech, so a Hindi span hitting the Unimplemented sink must not throw away
    the English that synthesized fine around it.
    """
    text = request.text.strip()
    if not text:
        raise HTTPException(status_code=400, detail="text is empty")

    reply = router.synthesize_reply(text)
    if not reply.success:
        detail = "; ".join(s.error for s in reply.failed_spans if s.error) or "synthesis failed"
        raise HTTPException(status_code=500, detail=detail)

    return {
        "audio_base64": base64.b64encode(reply.audio).decode("ascii"),
        "sample_rate": reply.sample_rate,
        "word_timings": [
            {"word": t.word, "start_ms": t.start_ms, "end_ms": t.end_ms}
            for t in reply.word_timings
        ],
        # Surfaced, never hidden: a client that shows karaoke highlighting needs
        # to know whether these came from the synthesizer or were divided up.
        "timings_are_estimated": any(s.timings_are_estimated for s in reply.spans if s.success),
        "failed_languages": sorted({s.language for s in reply.failed_spans if s.language}),
    }
