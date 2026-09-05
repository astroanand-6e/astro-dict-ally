"""The swappable TTS seam — T-085.

Mirrors `docs/TTS-TRACK.md`'s `CompanionTTSClient` protocol shape (there:
Swift, `speakText`/`isPlaying`/`stopPlayback`) but in Python, for this repo's
headless server, and mirrors `server/asr/base.py`'s adapter pattern (there:
`ASRAdapter.load`/`.transcribe`/`.unload`) so the two engine seams in this
codebase look like the same idea.

Nothing that calls `TTSAdapter` may reach into a concrete engine class —
that's the whole point of the seam (see `docs/TTS-TRACK.md` "The problem":
`CompanionManager` used to hold a concrete `ElevenLabsTTSClient` and every
new engine meant editing call sites). `router.py` is the only thing that
picks a concrete adapter; everything else talks to this interface.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, Dict, List, Optional


@dataclass
class WordTiming:
    """One word's on/off time within its span's audio, in milliseconds.

    Word timings are a first-class synthesizer output, never a forced-aligner
    afterthought — see `ASTRO-VOICE-TRACKS.md` §"word timings as a first-class
    output" and T-085's own instructions. Highlighting, auto-scroll, and
    future barge-in all key off this, so an adapter that cannot produce real
    timings must say so (`SynthesisResult.timings_are_estimated=True`), never
    fabricate evenly-spaced numbers silently.
    """

    word: str
    start_ms: float
    end_ms: float


@dataclass
class SynthesisResult:
    success: bool
    # PCM bytes (or None on failure). Format/sample_rate below describe it.
    audio: Optional[bytes] = None
    sample_rate: int = 24000
    provider: str = ""
    language: str = ""
    word_timings: List[WordTiming] = field(default_factory=list)
    # True if word_timings were estimated (e.g. evenly divided) rather than
    # read from the synthesizer itself. Must be surfaced, never hidden.
    timings_are_estimated: bool = False
    error: Optional[str] = None
    extra: Dict[str, Any] = field(default_factory=dict)


class TTSAdapter:
    """One synthesis engine for one language (or language family).

    Cancellation-safe by contract (per `CompanionTTSClient`'s doc comment):
    `stop()` must halt playback/synthesis immediately and be safe to call at
    any time, including before `load()` or after a prior `stop()`.
    """

    name: str = "unknown"
    # BCP-47-ish language codes this adapter can actually speak, e.g. ["en"].
    # The router uses this, not vibes, to decide who gets a given span.
    languages: List[str] = []
    model_disk_size_mb: Optional[float] = None

    def load(self) -> None:
        """One-time model load + warmup. No-op by default (e.g. the
        Unimplemented sink needs nothing loaded)."""
        pass

    def speak(self, text: str, language: str) -> SynthesisResult:
        """Synthesize `text` (already segmented to a single language/script
        run) and return audio + word timings. Must never raise for an
        ordinary synthesis failure — callers (the router) treat a raised
        exception as a bug, not a degraded-but-handled outcome; return
        `SynthesisResult(success=False, error=...)` instead.
        """
        raise NotImplementedError

    def is_playing(self) -> bool:
        """Whether audio is currently playing. Servers that only render to
        bytes (no local playback) may always return False — that's a valid
        answer, not a stub."""
        return False

    def stop(self) -> None:
        """Stop any in-progress playback/synthesis immediately. No-op by
        default; must be safe to call unconditionally."""
        pass

    def unload(self) -> None:
        """Best-effort cleanup. No-op by default."""
        pass
