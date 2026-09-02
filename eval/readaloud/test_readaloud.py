#!/usr/bin/env python3
"""Tests for the read-aloud harness (parsing, tag derivation, manifest ->
eval-set conversion, and a real `score.py` round trip). Stdlib only, offline,
no audio, no model.

    python3 eval/readaloud/test_readaloud.py
    python3 -m unittest discover -s eval/readaloud -t .
"""

import json
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
EVAL = os.path.dirname(HERE)
sys.path.insert(0, HERE)
sys.path.insert(0, EVAL)

from elicitation_script import read_prompts  # noqa: E402
from tags import derive_tags  # noqa: E402
import to_evalset  # noqa: E402
import score  # noqa: E402

FIXTURE = os.path.join(HERE, "fixtures", "example_script.md")


class ParsePrompts(unittest.TestCase):
    def setUp(self):
        self.prompts = read_prompts(FIXTURE)

    def test_counts_and_ids(self):
        ids = [p.id for p in self.prompts]
        self.assertEqual(
            ids,
            ["ex_hi_en_001", "ex_hi_en_002", "ex_hi_en_003", "ex_hi_001", "ex_en_001"],
        )

    def test_script_target_present_for_codeswitch_only(self):
        by_id = {p.id: p for p in self.prompts}
        self.assertEqual(by_id["ex_hi_en_001"].script_target, "deva+latn / latn")
        self.assertIsNone(by_id["ex_hi_001"].script_target)
        self.assertIsNone(by_id["ex_en_001"].script_target)

    def test_english_only_row_has_no_native_column(self):
        by_id = {p.id: p for p in self.prompts}
        self.assertIsNone(by_id["ex_en_001"].native)
        self.assertEqual(by_id["ex_en_001"].reference, "The build is green so ship it.")


class DeriveTags(unittest.TestCase):
    def test_hindi_english_codeswitch(self):
        tags = derive_tags("कल meeting है।", "kal meeting hai.")
        self.assertEqual(tags, ["hi", "en", "hi"])

    def test_english_only_has_no_native_column(self):
        tags = derive_tags(None, "ship it now")
        self.assertEqual(tags, ["en", "en", "en"])

    def test_mismatched_word_count_returns_none_not_a_guess(self):
        self.assertIsNone(derive_tags("यह एक पंक्ति है।", "ye ek broken example line hai extra."))


class ToEvalset(unittest.TestCase):
    def _manifest_row(self, id_, lang_set, native, reference):
        return {"id": id_, "lang_set": lang_set, "native": native, "reference": reference}

    def test_valid_rows_convert_and_bad_rows_are_skipped_not_guessed(self):
        rows = [
            self._manifest_row("ok_1", "hi-en", "कल meeting है।", "kal meeting hai."),
            self._manifest_row("bad_mismatch", "hi-en", "यह एक पंक्ति है।",
                                "ye ek broken example line hai extra."),
            {"id": "bad_empty", "lang_set": "hi-en", "native": "x", "reference": ""},
            self._manifest_row("dup", "en", None, "ship it"),
            self._manifest_row("dup", "en", None, "ship it"),  # duplicate id
        ]
        out, problems = to_evalset.build(rows)
        out_ids = {r["utt_id"] for r in out}
        self.assertIn("ok_1", out_ids)
        self.assertIn("dup", out_ids)  # first occurrence kept
        self.assertNotIn("bad_mismatch", out_ids)
        self.assertNotIn("bad_empty", out_ids)
        self.assertEqual(len(out), 2)
        self.assertTrue(any("bad_mismatch" in p and "mismatch" in p for p in problems))
        self.assertTrue(any("bad_empty" in p for p in problems))
        self.assertTrue(any("dup" in p and "duplicate" in p for p in problems))

    def test_refuses_indic_reference(self):
        rows = [self._manifest_row("indic_ref", "hi-en", "कल है", "कल है")]
        out, problems = to_evalset.build(rows)
        self.assertEqual(out, [])
        self.assertTrue(any("Indic" in p for p in problems))


class ScoreRoundTrip(unittest.TestCase):
    """The point of this whole harness: what to_evalset.py writes must be
    directly consumable by eval/score.py, no second normaliser involved."""

    def test_perfect_hypothesis_scores_zero_wer(self):
        rows = [
            {"id": "rt_1", "lang_set": "hi-en", "native": "कल meeting है।",
             "reference": "kal meeting hai."},
            {"id": "rt_2", "lang_set": "en", "native": None, "reference": "ship it now"},
        ]
        out, problems = to_evalset.build(rows)
        self.assertEqual(problems, [])

        for rec in out:
            ref_norm = score.normalise(rec["reference"], rec["tags"], is_reference=True)
            hyp_norm = score.normalise(rec["reference"])  # identical hypothesis
            result = score.score_utterance(ref_norm, hyp_norm)
            self.assertEqual(result["wer"], 0.0)
            self.assertEqual(len(rec["tags"]), len(rec["reference"].split()))

    def test_a_real_error_is_not_silently_absorbed(self):
        out, problems = to_evalset.build([
            {"id": "rt_err", "lang_set": "hi-en", "native": "कल meeting है।",
             "reference": "kal meeting hai."},
        ])
        self.assertEqual(problems, [])
        rec = out[0]
        ref_norm = score.normalise(rec["reference"], rec["tags"], is_reference=True)
        hyp_norm = score.normalise("kal meeting nahi hai")
        result = score.score_utterance(ref_norm, hyp_norm)
        self.assertGreater(result["wer"], 0.0)


if __name__ == "__main__":
    unittest.main()
