"""Unified Hermes Audio Bridge Server.

Exposes OpenAI-compatible endpoints on port 8765:
- POST /v1/audio/transcriptions (Gemma 12B AEON-7 Code-Switching ASR)
- POST /v1/audio/speech (Kokoro MLX & Chatterbox Multilingual TTS)
- GET /v1/models
- GET /health

Automatically logs each turn, audio file, and token distribution to
`server/data/dataset_collector/manifest.jsonl` for fine-tuning & mech interp.

Usage:
    ./server/.venv/bin/python -m server.hermes_bridge
"""

from __future__ import annotations

import os
import sys
import tempfile
import time
from typing import Optional

from fastapi import FastAPI, File, Form, HTTPException, Response, UploadFile
from fastapi.middleware.cors import CORSMiddleware
from pydantic import BaseModel

if hasattr(sys.stdout, "reconfigure"):
    sys.stdout.reconfigure(line_buffering=True)

from server.asr.registry import make_adapter
from server.dataset.collector import DatasetCollector
from server.tts.registry import make_default_router

PORT = int(os.environ.get("HERMES_BRIDGE_PORT", "8765"))
HOST = os.environ.get("HERMES_BRIDGE_HOST", "127.0.0.1")
ASR_BACKEND = os.environ.get("ASR_BACKEND", "astro")
TTS_ENGINE = os.environ.get("TTS_ENGINE", "kokoro")

app = FastAPI(title="Astro Hermes Audio Bridge", version="0.3.0")

app.add_middleware(
    CORSMiddleware,
    allow_origins=["*"],
    allow_credentials=True,
    allow_methods=["*"],
    allow_headers=["*"],
)

# Global singleton states
asr_adapter = None
tts_router = None
collector = DatasetCollector()


@app.on_event("startup")
def startup():
    global asr_adapter, tts_router
    print(f"[HermesBridge] Loading ASR adapter '{ASR_BACKEND}' (Gemma 12B AEON-7)...")
    asr_adapter = make_adapter(ASR_BACKEND, capture_logprobs=True)
    asr_adapter.load()

    print(f"[HermesBridge] Loading TTS router '{TTS_ENGINE}' (with Hindi voices)...")
    tts_router = make_default_router(allow_hindi_voices=True, engine=TTS_ENGINE)
    tts_router.load()

    print(f"[HermesBridge] Server ready on http://{HOST}:{PORT}")
    print(f"[HermesBridge] OpenAI audio endpoints active: /v1/audio/transcriptions & /v1/audio/speech")


@app.get("/health")
def health():
    return {
        "status": "ok",
        "asr": ASR_BACKEND,
        "tts": TTS_ENGINE,
        "model": getattr(asr_adapter, "model_repo", "gemma-12b-aeon"),
    }


@app.get("/v1/models")
def list_models():
    return {
        "object": "list",
        "data": [
            {
                "id": "astro-12b",
                "object": "model",
                "owned_by": "astro",
                "permission": [],
            },
            {
                "id": "gemma-12b-aeon",
                "object": "model",
                "owned_by": "aeon",
                "permission": [],
            },
            {
                "id": "kokoro",
                "object": "model",
                "owned_by": "hexgrad",
                "permission": [],
            },
            {
                "id": "chatterbox",
                "object": "model",
                "owned_by": "resembleai",
                "permission": [],
            },
        ],
    }


# ---------------------------------------------------------------------------
# OpenAI-Compatible ASR: POST /v1/audio/transcriptions
# ---------------------------------------------------------------------------
@app.post("/v1/audio/transcriptions")
@app.post("/transcribe")
async def transcribe_audio(
    file: UploadFile = File(...),
    model: str = Form("astro"),
    language: Optional[str] = Form(None),
    prompt: Optional[str] = Form(None),
    response_format: str = Form("json"),
):
    if asr_adapter is None:
        raise HTTPException(status_code=503, detail="ASR adapter initializing")

    content = await file.read()
    with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as tmp:
        tmp.write(content)
        tmp.flush()
        tmp_path = tmp.name

    try:
        t0 = time.monotonic()
        res = asr_adapter.transcribe(tmp_path)
        latency_ms = (time.monotonic() - t0) * 1000.0

        if not res.success:
            raise HTTPException(status_code=500, detail=res.error or "Transcription failed")

        tokens = res.extra.get("tokens", []) if res.extra else []

        # Automatically collect turn into dataset
        collector.record_turn(
            wav_path=tmp_path,
            transcript=res.transcript,
            tokens=tokens,
            duration_ms=res.audio_duration_ms,
            latency_ms=latency_ms,
            rtfx=res.rtfx,
            model=getattr(asr_adapter, "name", "gemma-12b-aeon"),
        )

        if response_format == "text":
            return Response(content=res.transcript, media_type="text/plain")

        return {"text": res.transcript}
    finally:
        if os.path.exists(tmp_path):
            os.remove(tmp_path)


# ---------------------------------------------------------------------------
# OpenAI-Compatible TTS: POST /v1/audio/speech
# ---------------------------------------------------------------------------
class SpeechRequest(BaseModel):
    input: str
    model: str = "kokoro"
    voice: str = "alloy"
    response_format: str = "wav"
    speed: float = 1.0


@app.post("/v1/audio/speech")
@app.post("/synthesize")
async def synthesize_speech(req: SpeechRequest):
    if tts_router is None:
        raise HTTPException(status_code=503, detail="TTS router initializing")

    if not req.input.strip():
        return Response(content=b"", media_type="audio/wav")

    res = tts_router.synthesize_reply(req.input)
    if not res.success and not res.audio:
        raise HTTPException(status_code=500, detail="Speech synthesis failed")

    return Response(
        content=res.audio,
        media_type="audio/wav",
        headers={"x-audio-sample-rate": str(res.sample_rate)},
    )


if __name__ == "__main__":
    import uvicorn

    print("=" * 60)
    print(" 🚀 ASTRO HERMES AUDIO BRIDGE (OpenAI-Compatible Audio Server)")
    print("=" * 60)
    uvicorn.run(app, host=HOST, port=PORT, log_level="info")
