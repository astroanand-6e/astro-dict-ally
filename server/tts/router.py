"""Span routing: segment reply text, send each span to the adapter that
actually speaks its language, concatenate — T-085.

This is the piece `ASTRO-VOICE-TRACKS.md`'s diagram calls the orchestration
layer: no engine anywhere does mid-utterance code-switching, so this module
is where switching lives. Swapping which engine handles which language is a
one-line change to `by_language` here — never a change to whatever calls
`synthesize_reply`, which is the entire point of the seam in `base.py`.
"""

from __future__ import annotations

from dataclasses import dataclass, field

from .base import SynthesisResult, TTSAdapter, WordTiming
from .segmenter import LanguageSpan, segment


@dataclass
class ReplySynthesis:
    """The concatenated result of speaking every span of one reply."""

    success: bool
    spans: list[SynthesisResult] = field(default_factory=list)
    word_timings: list[WordTiming] = field(default_factory=list)
    audio: bytes = b""
    sample_rate: int = 24000
    # Spans that failed or had no adapter — surfaced, not swallowed. A
    # non-empty list still means success=True overall: partial speech beats
    # no speech (test requirement #4, "a synthesis failure NEVER breaks or
    # blocks the user-facing path").
    failed_spans: list[SynthesisResult] = field(default_factory=list)


class TTSRouter:
    def __init__(self, by_language: dict[str, TTSAdapter], fallback: TTSAdapter):
        """`by_language` maps a language code to the adapter that handles it.
        `fallback` handles anything not in that map (e.g. `UnimplementedSink`
        for Hindi/Gujarati today)."""
        self.by_language = by_language
        self.fallback = fallback

    def _adapter_for(self, language: str) -> TTSAdapter:
        return self.by_language.get(language, self.fallback)

    def load(self) -> None:
        """Eagerly loads all underlying adapters in the router."""
        for adapter in set(self.by_language.values()):
            if hasattr(adapter, "load") and callable(adapter.load):
                adapter.load()
        if hasattr(self.fallback, "load") and callable(self.fallback.load):
            self.fallback.load()

    def synthesize_reply(self, text: str) -> ReplySynthesis:
        spans: list[LanguageSpan] = segment(text)
        results: list[SynthesisResult] = []
        failed: list[SynthesisResult] = []
        timings: list[WordTiming] = []
        audio = bytearray()
        sample_rate = 24000
        offset_ms = 0.0

        for span in spans:
            if not span.text.strip():
                continue
            adapter = self._adapter_for(span.language)
            # No `try` here on purpose: TTSAdapter.speak's own contract
            # (base.py) is "never raise for an ordinary synthesis failure."
            # If an adapter breaks that contract, that IS a bug worth a
            # traceback, not something this router should mask — masking it
            # would hide the exact defect T-085 warns against reintroducing.
            result = adapter.speak(span.text, span.language)
            results.append(result)
            if not result.success:
                failed.append(result)
                continue
            sample_rate = result.sample_rate
            for t in result.word_timings:
                timings.append(WordTiming(word=t.word, start_ms=t.start_ms + offset_ms, end_ms=t.end_ms + offset_ms))
            if result.audio:
                audio.extend(result.audio)
                offset_ms += len(result.audio) / max(sample_rate, 1) / 2 * 1000.0  # 16-bit PCM assumption

        return ReplySynthesis(
            success=any(r.success for r in results) or not spans,
            spans=results,
            word_timings=timings,
            audio=bytes(audio),
            sample_rate=sample_rate,
            failed_spans=failed,
        )
