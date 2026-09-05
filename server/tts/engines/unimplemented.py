"""The explicit non-English sink — T-085.

`docs/TTS-BAKEOFF.md`/`docs/TTS-HINGLISH.md` both confirm Kokoro-82M has no
Gujarati voice at all, and its Hindi voices (`hf_alpha`, `hf_beta`,
`hm_omega`, `hm_psi`) exist but are unverified in quality (see
`docs/TTS-TRACK.md`'s claim that Kokoro has no Hindi at all — that's stale;
corrected in `TTS-BAKEOFF.md`). Rather than silently speaking Hindi/Gujarati
text with an English voice (wrong and easy to ship by accident), any
non-English span routes here by default: a clearly-marked stub that fails
loudly in the result, never in an exception, so the router/caller can decide
what to do (skip the span, surface an error to the UI, etc.) instead of the
whole reply's audio breaking.
"""

from __future__ import annotations

from ..base import SynthesisResult, TTSAdapter


class UnimplementedSink(TTSAdapter):
    """Accepts any language, synthesizes nothing, and says so.

    This is deliberately the *default* destination for Hindi/Gujarati spans
    (see `router.py`) until a real Indic engine is wired in (Indic
    Parler-TTS, per `ASTRO-VOICE-TRACKS.md`'s diagram, or Kokoro's Hindi
    voices behind the `allow_hindi_voices` flag once someone actually
    verifies their quality).
    """

    name = "unimplemented"
    languages: list[str] = []  # matches nothing explicitly; router uses it as the fallback

    def speak(self, text: str, language: str) -> SynthesisResult:
        return SynthesisResult(
            success=False,
            provider=self.name,
            language=language,
            error=(
                f"no on-device TTS engine wired in for language={language!r} yet "
                f"({len(text)} chars silently dropped, not mis-spoken) — see "
                "docs/TTS-BAKEOFF.md / docs/TTS-HINGLISH.md for the candidate engines"
            ),
        )
