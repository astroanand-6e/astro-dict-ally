"""T-085 test requirements #2 and #4: the seam swaps engines without
touching call sites, and a synthesis failure never breaks the user-facing
path. Uses fake adapters throughout — no `mlx_audio` import, no GPU."""

from __future__ import annotations

import unittest

from server.tts.base import SynthesisResult, TTSAdapter, WordTiming
from server.tts.engines.unimplemented import UnimplementedSink
from server.tts.router import TTSRouter


class _FakeAdapter(TTSAdapter):
    """Speaks any language handed to it, one word per 100ms, real-shaped
    word timings — stands in for whichever engine the router is wired to."""

    def __init__(self, name: str, languages: list[str]):
        self.name = name
        self.languages = languages
        self.calls: list[tuple[str, str]] = []

    def speak(self, text: str, language: str) -> SynthesisResult:
        self.calls.append((text, language))
        words = text.split()
        timings = [WordTiming(word=w, start_ms=i * 100.0, end_ms=(i + 1) * 100.0) for i, w in enumerate(words)]
        return SynthesisResult(
            success=True,
            audio=b"\x00\x01" * len(words) * 100,  # arbitrary non-empty PCM
            sample_rate=24000,
            provider=self.name,
            language=language,
            word_timings=timings,
        )


class _BrokenAdapter(TTSAdapter):
    """Never raises (per the base contract) — always reports failure."""

    def __init__(self):
        self.languages = ["en"]

    def speak(self, text: str, language: str) -> SynthesisResult:
        return SynthesisResult(success=False, provider="broken", language=language, error="synth backend down")


def _make_router(english_adapter: TTSAdapter) -> TTSRouter:
    return TTSRouter(by_language={"en": english_adapter}, fallback=UnimplementedSink())


class TestSeamSwap(unittest.TestCase):
    """Same call site (`synthesize_reply`), two different engines behind it."""

    def _run_pure_english(self, adapter: TTSAdapter) -> None:
        router = _make_router(adapter)
        result = router.synthesize_reply("hello there")
        self.assertTrue(result.success)
        self.assertEqual(len(result.word_timings), 2)

    def test_engine_a(self):
        self._run_pure_english(_FakeAdapter("engine-a", ["en"]))

    def test_engine_b_same_call_site(self):
        # A structurally different adapter (different internal name/state) —
        # the call site above (`router.synthesize_reply(...)`) is byte-for-byte
        # identical, proving the seam, not just the fake's behavior.
        self._run_pure_english(_FakeAdapter("engine-b-totally-different-impl", ["en"]))


class TestNonEnglishRoutesToUnimplemented(unittest.TestCase):
    def test_hindi_span_does_not_reach_the_english_adapter(self):
        english = _FakeAdapter("english-only", ["en"])
        router = _make_router(english)
        result = router.synthesize_reply("नमस्ते")
        self.assertEqual(len(english.calls), 0, "Hindi text must never reach an English-only adapter")
        self.assertEqual(len(result.failed_spans), 1)
        self.assertEqual(result.failed_spans[0].provider, "unimplemented")
        self.assertFalse(result.success)  # nothing spoke, nothing to play


class TestSynthesisFailureNeverBlocks(unittest.TestCase):
    def test_one_broken_span_does_not_raise_and_others_still_speak(self):
        router = TTSRouter(
            by_language={"en": _BrokenAdapter()},
            fallback=UnimplementedSink(),
        )
        # Must not raise, regardless of how badly the underlying engine failed.
        result = router.synthesize_reply("this will not synthesize")
        self.assertFalse(result.success)
        self.assertEqual(len(result.failed_spans), 1)
        self.assertIn("synth backend down", result.failed_spans[0].error)

    def test_mixed_reply_partial_success_still_reports_success(self):
        # English span succeeds, Hindi span has no engine — overall
        # success=True (some audio to play) with the Hindi gap surfaced,
        # not swallowed and not blocking the English half.
        router = _make_router(_FakeAdapter("english", ["en"]))
        result = router.synthesize_reply("hello नमस्ते")
        self.assertTrue(result.success)
        self.assertEqual(len(result.failed_spans), 1)
        self.assertGreater(len(result.word_timings), 0)

    def test_empty_text_is_a_success_not_an_error(self):
        router = _make_router(_FakeAdapter("english", ["en"]))
        result = router.synthesize_reply("")
        self.assertTrue(result.success)
        self.assertEqual(result.audio, b"")


if __name__ == "__main__":
    unittest.main()
