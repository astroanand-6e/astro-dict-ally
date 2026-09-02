"""Local HTTP ASR server, so a non-Python frontend (Astro) can use the
Python/MLX backends as a transcription engine over loopback HTTP.

Astro starts this itself once `server/setup.sh` has run. To run it by hand,
from the repo root (not from `server/` — the interpreter path and the module
path are both resolved against the root):

    ./server/.venv/bin/python -m uvicorn server.asr.serve_http:app \
        --host 127.0.0.1 --port 8766

It refuses to start without WISPR_HTTP_TOKEN_FILE; see `_load_token`.

The backend loads once at startup (kept warm across requests) rather than
per-request, since model load is the expensive part (~seconds) and per-utterance
transcription is sub-second.

Backend/mode are read from environment variables rather than request params,
since a single server process holds one loaded model — switching backends means
restarting the server, same as switching the `wispr` CLI's `--backend` flag.
"""

import hmac
import os
import pathlib
import tempfile

from fastapi import Depends, FastAPI, File, Header, HTTPException, UploadFile

from .script_normalizer import ScriptNormalizer
from .registry import make_adapter

BACKEND = os.environ.get("WISPR_HTTP_BACKEND", "gemma-e4b-4bit")
MODE = os.environ.get("WISPR_HTTP_MODE", "off")  # off | native | roman | auto

TOKEN_HEADER = "x-wispr-token"


def _load_token() -> str:
    """Reads the shared secret, refusing to start without one.

    Loopback binding is not an access control: every process on the machine can
    reach 127.0.0.1, and this endpoint carries microphone audio and its
    transcripts — the most sensitive data this project touches. So an
    unauthenticated server is not a supported configuration, and there is no
    insecure default to fall into by forgetting to set something.

    A file is preferred over `WISPR_HTTP_TOKEN` because a process environment is
    world-readable via `ps` on macOS, which would hand the secret to exactly the
    local processes the token exists to keep out.
    """
    path = os.environ.get("WISPR_HTTP_TOKEN_FILE")
    if path:
        token_path = pathlib.Path(path).expanduser()
        try:
            token = token_path.read_text(encoding="utf-8").strip()
        except OSError as exc:
            raise RuntimeError(f"WISPR_HTTP_TOKEN_FILE unreadable: {exc}") from exc
        mode = token_path.stat().st_mode & 0o777
        if mode & 0o077:
            raise RuntimeError(
                f"WISPR_HTTP_TOKEN_FILE {token_path} is group/world readable "
                f"(mode {mode:o}); run: chmod 600 {token_path}"
            )
        if not token:
            raise RuntimeError(f"WISPR_HTTP_TOKEN_FILE {token_path} is empty")
        return token

    token = os.environ.get("WISPR_HTTP_TOKEN", "").strip()
    if token:
        return token

    raise RuntimeError(
        "Refusing to start without authentication. Set WISPR_HTTP_TOKEN_FILE to a "
        "0600 file holding a shared secret (preferred), or WISPR_HTTP_TOKEN."
    )


TOKEN = _load_token()


def require_token(**kwargs: str) -> None:
    """Rejects a request whose token header is missing or wrong.

    `hmac.compare_digest` rather than `==`: string equality short-circuits on the
    first differing byte, which leaks the secret one character at a time to a
    caller that can time responses.
    """
    supplied = kwargs.get("x_wispr_token") or ""
    if not hmac.compare_digest(supplied, TOKEN):
        # Deliberately no detail about which part failed.
        raise HTTPException(status_code=401, detail="unauthorized")


async def authorize(x_wispr_token: str = Header(default="")) -> None:
    require_token(x_wispr_token=x_wispr_token)


app = FastAPI()
adapter = make_adapter(BACKEND)
normalizer = ScriptNormalizer(mode=MODE) if MODE != "off" else None

# The concrete model this process will decode with, read *before* `load()`:
# afterwards `model_repo` is rewritten to a local snapshot path, which
# identifies a cache directory rather than a model. Captured here so
# `/config` can report a model id the client stores against every
# transcription — provenance has to come from the process that actually holds
# the weights, not from a string hardcoded in the Rust client.
MODEL_ID = getattr(adapter, "model_repo", None) or None


@app.on_event("startup")
def _load() -> None:
    adapter.load()


@app.get("/health")
def health() -> dict:
    """Unauthenticated on purpose so a client can probe liveness before it has a
    token, but it reports nothing beyond that: backend and mode are useful
    reconnaissance for anything scanning loopback ports."""
    return {"status": "ok"}


@app.get("/config")
def config(_: None = Depends(authorize)) -> dict:
    """Backend/mode/model, for a client that has already authenticated.

    `model` is what Astro records as the provenance of each transcription. It
    is `null` rather than a guess when the adapter does not name a model, and
    older servers omit the key entirely — the client treats both as "unknown".
    """
    return {"backend": BACKEND, "mode": MODE, "model": MODEL_ID}


@app.post("/transcribe")
async def transcribe(
    audio: UploadFile = File(...),
    _: None = Depends(authorize),
) -> dict:
    data = await audio.read()
    with tempfile.NamedTemporaryFile(suffix=".wav") as f:
        f.write(data)
        f.flush()
        result = adapter.transcribe(f.name)

    if not result.success:
        raise HTTPException(status_code=500, detail=result.error or "transcription failed")

    text = result.transcript
    if normalizer is not None:
        text = normalizer.normalize(text).text
    return {"text": text}
