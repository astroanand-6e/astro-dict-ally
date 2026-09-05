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

VERIFICATION STATUS (T-089 — confirmed against a real `mlx-audio==0.5.1`
install on this machine, model `prince-canuma/Kokoro-82M`, see
`docs/TTS-KOKORO-MEASURED.md`):

  * The `mlx_audio.tts.utils.load_model` import path IS correct — it returns
    an `mlx.nn.Module` (`mlx_audio.tts.models.kokoro.kokoro.Model`), not a
    "pipeline" object, despite this file's `self._pipeline` name (kept
    as-is to minimize churn; it is misleadingly named, not wrong).
  * `Model.generate(...)` is a GENERATOR of `mlx_audio.tts.models.base.
    GenerationResult`, one per text chunk/segment — NOT a single result
    object. The original code (`result = self._pipeline.generate(...)`
    then `getattr(result, "audio", None)`) was calling `getattr` on a
    generator, which silently always returned `None` — the single most
    important bug T-089 fixes; every previous call would have "succeeded"
    with `audio=None`. Fixed by consuming the generator and concatenating
    each chunk's audio.
  * `GenerationResult` has no `word_timings` or `tokens` field (confirmed:
    its dataclass fields are `audio, samples, sample_rate, segment_idx,
    token_count, audio_duration, real_time_factor, prompt, audio_samples,
    processing_time_seconds, peak_memory_usage, is_streaming_chunk,
    is_final_chunk`). `_extract_word_timings`'s guess at those attribute
    names was wrong, so it ALWAYS degrades to `timings_are_estimated=True`
    today — confirmed, not hypothetical. Real per-word timing does exist
    one layer down (`KokoroPipeline.Result.pred_dur`, the StyleTTS2
    duration-predictor output, plus per-token info from `misaki`'s `MToken`)
    but is not exposed through the generic `Model.generate()` API this
    adapter uses; wiring that up is future work, not done here — this file
    keeps the honest degrade rather than reaching past the public API.
  * `generate()`'s `lang_code` defaults to `"a"` (American English) and is
    NOT inferred from `voice` — passing a British voice (`bm_george`)
    without `lang_code="b"` runs American-accent G2P against a British
    voice. Fixed: `speak()` now derives `lang_code` from the voice's first
    letter (`"b"` for `bm_george`, `"h"` for the Hindi voices), matching
    `read-aloud`'s `kokoro.js` adapter's documented `voice.at(0)` rule for
    the same model family.
  * Kokoro's English G2P (`misaki`) needs the `espeak-ng` system binary
    (via `misaki`'s `EspeakFallback`) for out-of-dictionary words (e.g.
    "Kokoro" itself is not in misaki's built-in dictionary); without it,
    OOD words silently get `phonemes=None` and synthesis crashes with a
    `TypeError` inside `misaki/en.py`. `espeak-ng` is a system library
    (installed via `brew install espeak-ng` here, not a Python package) —
    see `docs/TTS-KOKORO-MEASURED.md` for exactly what this required.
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
        # Kokoro's G2P/accent is picked by lang_code, not inferred from
        # voice (see module docstring) — "bm_george"[0] == "b" (British),
        # "hf_alpha"[0] == "h" (Hindi, espeak-only G2P, no misaki dict).
        lang_code = voice[0]
        try:
            # generate() is a generator of GenerationResult, one per text
            # chunk — must be consumed in full and concatenated, not treated
            # as a single result object (see module docstring).
            segments = list(
                self._pipeline.generate(text=text, voice=voice, speed=1.0, lang_code=lang_code)
            )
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

        if not segments:
            return SynthesisResult(
                success=False,
                provider=self.name,
                language=language,
                error=f"{self.name} produced no audio segments for {text!r}",
            )

        sample_rate = getattr(segments[0], "sample_rate", self.sample_rate)
        audio_bytes = b"".join(_segment_to_pcm16(seg) for seg in segments)

        timings, estimated = _extract_word_timings(segments, text, audio_bytes, sample_rate)
        return SynthesisResult(
            success=True,
            audio=audio_bytes,
            sample_rate=sample_rate,
            provider=self.name,
            language=language,
            word_timings=timings,
            timings_are_estimated=estimated,
        )

    def unload(self) -> None:
        self._pipeline = None


def _segment_to_pcm16(segment) -> bytes:
    """One `GenerationResult`'s float32 `mx.array` audio ([-1, 1], mono) to
    16-bit PCM bytes — the format `SynthesisResult.audio`/`router.py` assume
    (see router.py's "16-bit PCM assumption" comment)."""
    import numpy as np

    samples = np.clip(np.asarray(segment.audio, dtype=np.float32), -1.0, 1.0)
    return (samples * 32767.0).astype("<i2").tobytes()


def _extract_word_timings(segments, text: str, audio_bytes: bytes, sample_rate: int) -> tuple[list[WordTiming], bool]:
    """Prefer real per-word timing from the synthesizer; degrade honestly.

    CONFIRMED (see module docstring): `GenerationResult` — what `Model.
    generate()` actually yields — has neither a `word_timings` nor a
    `tokens` field, so this always falls through to the evenly-divided
    estimate today. Kept as a real attempt (rather than deleted) because a
    future `mlx-audio` release, or wiring this adapter to
    `KokoroPipeline.Result.pred_dur` directly, could add one — see the
    module docstring's "future work" note. Must never return
    `estimated=False` for numbers it made up.
    """
    for attr in ("word_timings", "tokens"):
        for seg in segments:
            payload = getattr(seg, attr, None)
            if payload:
                try:
                    return (
                        [
                            WordTiming(
                                word=t.get("word", t.get("text", "")), start_ms=t["start_ms"], end_ms=t["end_ms"]
                            )
                            for t in payload
                        ],
                        False,
                    )
                except (KeyError, TypeError, AttributeError):
                    pass  # shape didn't match what we hoped; fall through

    words = text.split()
    total_ms = (len(audio_bytes) / 2 / sample_rate * 1000.0) if audio_bytes else 0.0  # 16-bit PCM assumption
    if not words or total_ms == 0.0:
        return [], True
    per_word = total_ms / len(words)
    return (
        [WordTiming(word=w, start_ms=i * per_word, end_ms=(i + 1) * per_word) for i, w in enumerate(words)],
        True,
    )
