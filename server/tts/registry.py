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


def make_default_router(allow_hindi_voices: bool | None = None) -> TTSRouter:
    """`allow_hindi_voices` defaults to the `TTS_ALLOW_HINDI_VOICES` env var
    (unset/"0"/"false" -> False) rather than True, because Kokoro's Hindi
    voice quality is unverified by anyone on this team — see
    `engines/kokoro_mlx.py`'s module docstring. Flip it on deliberately, not
    by accident.
    """
    if allow_hindi_voices is None:
        allow_hindi_voices = os.environ.get("TTS_ALLOW_HINDI_VOICES", "").lower() in ("1", "true", "yes")

    # Lazy import: constructing a router (e.g. for the segmenter's own unit
    # tests) must not require `mlx_audio` to be installed.
    from .engines.kokoro_mlx import KokoroMLXAdapter

    kokoro = KokoroMLXAdapter(allow_hindi_voices=allow_hindi_voices)
    by_language = {lang: kokoro for lang in kokoro.languages}
    return TTSRouter(by_language=by_language, fallback=UnimplementedSink())
