"""T-085: the segmenter is the load-bearing piece — test it thoroughly even
though only the English path has an engine behind it today."""

from __future__ import annotations

import unittest

from server.tts.segmenter import segment


class TestSegmenter(unittest.TestCase):
    def test_pure_english(self):
        spans = segment("Hello, how are you?")
        self.assertEqual(len(spans), 1)
        self.assertEqual(spans[0].language, "en")
        self.assertEqual(spans[0].text, "Hello, how are you?")

    def test_pure_devanagari(self):
        spans = segment("नमस्ते आप कैसे हैं")
        self.assertEqual(len(spans), 1)
        self.assertEqual(spans[0].language, "hi")

    def test_pure_gujarati(self):
        spans = segment("નમસ્તે તમે કેમ છો")
        self.assertEqual(len(spans), 1)
        self.assertEqual(spans[0].language, "gu")

    def test_devanagari_then_english(self):
        # T-085's own example shape (docs/TTS-HINGLISH.md): a Devanagari run
        # followed by an English loanword/phrase.
        spans = segment("आज हम Machine Learning के बारे में बात करेंगे")
        languages = [s.language for s in spans]
        self.assertEqual(languages, ["hi", "en", "hi"])
        self.assertIn("Machine Learning", spans[1].text)

    def test_devanagari_roman_gujarati_mixed(self):
        # Mixed Devanagari / Roman(English) / Gujarati in one utterance —
        # the exact three-script case T-085 asks to cover.
        spans = segment("कम से कम hello નમસ્તે")
        languages = [s.language for s in spans]
        self.assertEqual(languages, ["hi", "en", "gu"])

    def test_mixed_script_word_resolves_by_dominant_script(self):
        # "Kम" (server/asr/script_normalizer.py's own benchmark case): a
        # stray Latin letter fused onto a Devanagari word by a transcription
        # error. Word-level segmentation must keep it with the Hindi run,
        # not carve out a one-letter English span for the lone "K".
        spans = segment("Kम से कम, transcribe karo.")
        languages = [s.language for s in spans]
        self.assertEqual(languages, ["hi", "en"])
        self.assertIn("Kम", spans[0].text)
        self.assertIn("कम,", spans[0].text)
        self.assertTrue(spans[1].text.rstrip().endswith("."))

    def test_leading_whitespace_adopts_first_runs_language(self):
        spans = segment("   hello there")
        self.assertEqual(len(spans), 1)
        self.assertEqual(spans[0].language, "en")
        self.assertEqual(spans[0].text, "   hello there")

    def test_empty_string(self):
        self.assertEqual(segment(""), [])

    def test_purely_neutral_input_has_no_routable_language(self):
        # No script content at all (digits/punctuation only): still returns
        # one span so callers see it, but it's honestly "unknown," never
        # silently assigned a script it never contained.
        spans = segment("123 !!!")
        self.assertEqual(len(spans), 1)
        self.assertEqual(spans[0].language, "unknown")


if __name__ == "__main__":
    unittest.main()
