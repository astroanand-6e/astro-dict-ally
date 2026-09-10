"""Default wiring for the TTS seam — T-085.

Mirrors `server/asr/registry.py`'s job (backend lookup, lazy imports) but for
TTS: builds the router most callers actually want, with today's honest
default — English via Kokoro, everything else an explicit Unimplemented
sink — without every caller having to know the engine module paths.
"""

from __future__ import annotations

import os

from .engines.unimplemented import UnimplementedSink
from .router import TTSRouter


def make_default_router(
    allow_hindi_voices: bool | None = None,
    engine: str | None = None,
) -> TTSRouter:
    """Creates a TTSRouter using the selected engine ('kokoro' or 'chatterbox').
    Defaults to TTS_ENGINE env var or 'kokoro'.
    """
    if engine is None:
        engine = os.environ.get("TTS_ENGINE", "kokoro").lower().strip()

    if allow_hindi_voices is None:
        allow_hindi_voices = os.environ.get("TTS_ALLOW_HINDI_VOICES", "").lower() in ("1", "true", "yes")

    if engine == "chatterbox":
        from .engines.chatterbox import ChatterboxMultilingualAdapter

        cb = ChatterboxMultilingualAdapter()
        by_language = {lang: cb for lang in cb.languages}
        return TTSRouter(by_language=by_language, fallback=UnimplementedSink())

    # Default: Kokoro MLX
    from .engines.kokoro_mlx import KokoroMLXAdapter

    kokoro = KokoroMLXAdapter(allow_hindi_voices=allow_hindi_voices)
    by_language = {lang: kokoro for lang in kokoro.languages}
    return TTSRouter(by_language=by_language, fallback=UnimplementedSink())
