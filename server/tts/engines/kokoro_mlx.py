"""Kokoro-82M via `mlx-audio`, for English spans — T-085.

Picked over the alternatives in `docs/TTS-TRACK.md`/`docs/TTS-BAKEOFF.md`
for exactly one reason relevant to *this* task: it is the only candidate
this repo already has a shipped, production integration to copy from
(`~/Github_project_portfolio/read-aloud/src/engines/registry.js`'s
`kokoro-82m` entry — Apache-2.0, 86MB at q8, `ttfa: "low"`, non-autoregressive
so it streams). It does NOT solve code-switching or Hindi/Gujarati by
itself — see `unimplemented.py` and `router.py` for how those stay honestly
unimplemented rather than silently mis-spoken.

KNOWN LIMITS (do not paper over — repeated from the task brief):
  * No Gujarati voice, at all, in any Kokoro release checked so far.
  * No voice cloning — fixed voice bank only.
  * Kokoro v1.0 *does* ship four Hindi voices (`hf_alpha`, `hf_beta`,
    `hm_omega`, `hm_psi` — confirmed on `hexgrad/Kokoro-82M`'s `VOICES.md`,
    per `docs/TTS-BAKEOFF.md`). `docs/TTS-TRACK.md`'s "Kokoro has no Hindi"
    is STALE. Quality is unverified by anyone on this team, so Hindi stays
    OFF by default here, gated by `allow_hindi_voices`.

VERIFICATION STATUS: `mlx-audio` is not installed in this environment and no
model weights have been downloaded (T-085's boundaries forbid downloading
weights without saying so — this file does not do that; `load()` triggers
`mlx_audio`'s own on-demand download from Hugging Face the first time it
runs, same as `mlx-vlm` already does for the ASR backends in this repo).
Nothing in this file has been executed end-to-end. The word-timing
extraction below is written against Kokoro's own duration-predictor
mechanism (StyleTTS2-style: the model predicts a phoneme/frame duration
before vocoding, which is what makes non-autoregressive, real-time-safe
synthesis possible in the first place) and against `mlx-audio`'s public
`generate_audio` API shape, but the exact attribute names on its result
object are UNVERIFIED against a running install. `_extract_word_timings`
isolates that risk: if the expected fields are absent, it degrades to
`timings_are_estimated=True` rather than crashing or fabricating silently.
"""

from __future__ import annotations

from ..base import SynthesisResult, TTSAdapter, WordTiming

# Voice IDs confirmed to exist on hexgrad/Kokoro-82M's VOICES.md per
# docs/TTS-BAKEOFF.md. English default matches read-aloud's registry.js
# choice of a natural, non-region-marked voice.
_DEFAULT_ENGLISH_VOICE = "bm_george"
_HINDI_VOICES = {"hf_alpha", "hf_beta", "hm_omega", "hm_psi"}


class KokoroMLXAdapter(TTSAdapter):
    """English (and, behind a flag, unverified-quality Hindi) via `mlx-audio`."""

    name = "kokoro-82m-mlx"
    model_disk_size_mb = 86  # q8, per read-aloud's registry.js and TTS-BAKEOFF.md

    def __init__(
        self,
        voice: str = _DEFAULT_ENGLISH_VOICE,
        sample_rate: int = 24000,
        allow_hindi_voices: bool = False,
        hindi_voice: str = "hf_alpha",
    ) -> None:
        self.voice = voice
        self.sample_rate = sample_rate
        self.allow_hindi_voices = allow_hindi_voices
        self.hindi_voice = hindi_voice
        self._pipeline = None  # lazily constructed in load()
        self.languages = ["en"] + (["hi"] if allow_hindi_voices else [])
        if allow_hindi_voices and hindi_voice not in _HINDI_VOICES:
            raise ValueError(f"{hindi_voice!r} is not one of Kokoro's known Hindi voices: {_HINDI_VOICES}")

    def load(self) -> None:
        # Deferred import: importing `mlx_audio` at module scope would make
        # every caller of this package (including the segmenter's unit
        # tests, which need no GPU and no model) pay for an MLX import and
        # its transitive deps. This mirrors server/asr/registry.py's stated
        # reason for lazy backend imports.
        from mlx_audio.tts.utils import load_model  # type: ignore[import-not-found]

        self._pipeline = load_model("prince-canuma/Kokoro-82M")

    def speak(self, text: str, language: str) -> SynthesisResult:
        if language not in self.languages:
            return SynthesisResult(
                success=False,
                provider=self.name,
                language=language,
                error=f"{self.name} does not speak language={language!r} (has: {self.languages})",
            )
        if self._pipeline is None:
            return SynthesisResult(
                success=False,
                provider=self.name,
                language=language,
                error=f"{self.name}.load() was never called",
            )

        voice = self.hindi_voice if language == "hi" else self.voice
        try:
            result = self._pipeline.generate(text=text, voice=voice)
        except Exception as exc:  # noqa: BLE001 — a synthesis failure must
            # degrade to a result, never propagate. This is the single most
            # important line in this file per T-085's test requirement #4:
            # "a synthesis failure NEVER breaks or blocks the user-facing
            # path."
            return SynthesisResult(
                success=False,
                provider=self.name,
                language=language,
                error=f"{self.name} synthesis failed: {exc}",
            )

        timings, estimated = _extract_word_timings(result, text, self.sample_rate)
        return SynthesisResult(
            success=True,
            audio=getattr(result, "audio", None),
            sample_rate=getattr(result, "sample_rate", self.sample_rate),
            provider=self.name,
            language=language,
            word_timings=timings,
            timings_are_estimated=estimated,
        )

    def unload(self) -> None:
        self._pipeline = None


def _extract_word_timings(result, text: str, sample_rate: int) -> tuple[list[WordTiming], bool]:
    """Prefer real per-word timing from the synthesizer; degrade honestly.

    UNVERIFIED (see module docstring): tries a couple of attribute shapes
    `mlx-audio`/Kokoro forks are documented to expose word- or token-level
    duration info under, in descending order of specificity. If none match,
    returns an evenly-divided estimate AND flags it as such — this function
    must never return `estimated=False` for numbers it made up.
    """
    for attr in ("word_timings", "tokens"):
        payload = getattr(result, attr, None)
        if payload:
            try:
                return (
                    [
                        WordTiming(word=t.get("word", t.get("text", "")), start_ms=t["start_ms"], end_ms=t["end_ms"])
                        for t in payload
                    ],
                    False,
                )
            except (KeyError, TypeError, AttributeError):
                pass  # shape didn't match what we hoped; fall through

    words = text.split()
    audio = getattr(result, "audio", None)
    total_ms = (len(audio) / sample_rate * 1000.0) if audio else 0.0
    if not words or total_ms == 0.0:
        return [], True
    per_word = total_ms / len(words)
    return (
        [WordTiming(word=w, start_ms=i * per_word, end_ms=(i + 1) * per_word) for i, w in enumerate(words)],
        True,
    )
