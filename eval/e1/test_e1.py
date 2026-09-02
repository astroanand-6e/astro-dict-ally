#!/usr/bin/env python3
"""Tests for the E1 worksheet tooling.

    python3 -m unittest discover -s eval/e1 -t .
    python3 eval/e1/test_e1.py

Stdlib only, offline, no model, no audio. The headline test is the round trip:
`eval/fixtures/example_evalset.jsonl` -> a filled worksheet -> back to the same
JSONL, byte for byte.
"""

import json
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
EVAL = os.path.dirname(HERE)
sys.path.insert(0, HERE)

import make_worksheet  # noqa: E402
import to_evalset  # noqa: E402

FIXTURES = os.path.join(HERE, "fixtures")
WORKSHEET_FIXTURE = os.path.join(FIXTURES, "worksheet_filled_example.md")
KNOWN_IDS_FIXTURE = os.path.join(FIXTURES, "known_ids_example.txt")
EXAMPLE_EVALSET = os.path.join(EVAL, "fixtures", "example_evalset.jsonl")

FIXTURE_IDS = {"ex-001", "ex-002", "ex-003", "ex-004", "ex-005"}


def block(utt, ref, tags=""):
    return f"```\nUTT: {utt}\nREFERENCE: {ref}\nTAGS: {tags}\n```\n"


class RoundTrip(unittest.TestCase):
    def test_fixture_worksheet_reproduces_the_example_evalset(self):
        with open(WORKSHEET_FIXTURE, encoding="utf-8") as fh:
            records, skipped = to_evalset.convert(
                fh.read(), FIXTURE_IDS, allow_partial=True)
        with open(EXAMPLE_EVALSET, encoding="utf-8") as fh:
            expected = [json.loads(l) for l in fh if l.strip()]
        self.assertEqual(records, expected)
        self.assertEqual(skipped, ["ex-005"])

    def test_emitted_lines_are_byte_identical_to_the_fixture_jsonl(self):
        with open(WORKSHEET_FIXTURE, encoding="utf-8") as fh:
            records, _ = to_evalset.convert(fh.read(), FIXTURE_IDS,
                                            allow_partial=True)
        emitted = "".join(json.dumps(r, ensure_ascii=False) + "\n"
                          for r in records)
        with open(EXAMPLE_EVALSET, encoding="utf-8") as fh:
            self.assertEqual(emitted, fh.read())

    def test_false_start_markers_survive_verbatim(self):
        # ex-003 carries <fs>ja</fs>; D7 says the reference keeps it inline.
        with open(WORKSHEET_FIXTURE, encoding="utf-8") as fh:
            records, _ = to_evalset.convert(fh.read(), FIXTURE_IDS,
                                            allow_partial=True)
        ref = next(r for r in records if r["utt_id"] == "ex-003")["reference"]
        self.assertIn("<fs>ja</fs>", ref)

    def test_known_ids_file_matches_the_fixture_ids(self):
        with open(KNOWN_IDS_FIXTURE, encoding="utf-8") as fh:
            ids = {l.strip() for l in fh
                   if l.strip() and not l.startswith("#")}
        self.assertEqual(ids, FIXTURE_IDS)


class Validation(unittest.TestCase):
    def convert(self, text, **kw):
        return to_evalset.convert(text, FIXTURE_IDS, **kw)

    def test_devanagari_in_a_reference_is_refused(self):
        with self.assertRaises(to_evalset.WorksheetError) as cm:
            self.convert(block("ex-001", "main मैं ja raha hoon"))
        self.assertIn("Indic script", str(cm.exception))

    def test_gujarati_in_a_reference_is_refused(self):
        with self.assertRaises(to_evalset.WorksheetError):
            self.convert(block("ex-001", "kem કેમ cho"))

    def test_empty_reference_is_refused(self):
        with self.assertRaises(to_evalset.WorksheetError) as cm:
            self.convert(block("ex-001", "   "))
        self.assertIn("empty", str(cm.exception))

    def test_empty_reference_is_skipped_under_allow_partial(self):
        records, skipped = self.convert(block("ex-001", ""), allow_partial=True)
        self.assertEqual(records, [])
        self.assertEqual(skipped, ["ex-001"])

    def test_missing_reference_line_is_refused_even_when_partial(self):
        with self.assertRaises(to_evalset.WorksheetError) as cm:
            self.convert("```\nUTT: ex-001\n```\n", allow_partial=True)
        self.assertIn("no REFERENCE", str(cm.exception))

    def test_unknown_utt_id_is_refused(self):
        with self.assertRaises(to_evalset.WorksheetError) as cm:
            self.convert(block("U9999", "hello world"))
        self.assertIn("unknown utt_id", str(cm.exception))

    def test_duplicate_utt_id_is_refused(self):
        with self.assertRaises(to_evalset.WorksheetError) as cm:
            self.convert(block("ex-001", "a b") + block("ex-001", "c d"))
        self.assertIn("duplicate", str(cm.exception))

    def test_tag_count_must_match_token_count(self):
        with self.assertRaises(to_evalset.WorksheetError) as cm:
            self.convert(block("ex-001", "main aaj deploy karo", "hi hi en"))
        self.assertIn("3 tags for 4", str(cm.exception))

    def test_fs_markers_are_not_counted_as_tokens_for_tags(self):
        records, _ = self.convert(
            block("ex-001", "main <fs>ja</fs> aaj", "hi hi hi"))
        self.assertEqual(records[0]["tags"], ["hi", "hi", "hi"])

    def test_unknown_tag_is_refused(self):
        with self.assertRaises(to_evalset.WorksheetError) as cm:
            self.convert(block("ex-001", "hello world", "en xx"))
        self.assertIn("unknown language tag", str(cm.exception))

    def test_unbalanced_false_start_marker_is_refused(self):
        with self.assertRaises(to_evalset.WorksheetError) as cm:
            self.convert(block("ex-001", "main <fs>ja aaj"))
        self.assertIn("unbalanced", str(cm.exception))

    def test_blank_tags_line_omits_tags_rather_than_guessing(self):
        records, _ = self.convert(block("ex-001", "main aaj deploy karo"))
        self.assertNotIn("tags", records[0])

    def test_prose_outside_fenced_blocks_is_ignored(self):
        text = ("# heading\n\nsome notes with UTT: not-a-block\n\n"
                + block("ex-001", "hello world"))
        records, _ = self.convert(text)
        self.assertEqual([r["utt_id"] for r in records], ["ex-001"])

    def test_a_worksheet_with_no_blocks_is_refused(self):
        with self.assertRaises(to_evalset.WorksheetError):
            self.convert("# just prose\n")

    def test_whitespace_in_a_reference_is_collapsed(self):
        records, _ = self.convert(block("ex-001", "  main   aaj  ja  "))
        self.assertEqual(records[0]["reference"], "main aaj ja")


class Shortlist(unittest.TestCase):
    def test_derived_set_is_the_documented_27(self):
        clips, top20, extras = make_worksheet.load_shortlist()
        self.assertEqual({c["utt_id"] for c in clips},
                         make_worksheet.EXPECTED_27)
        self.assertEqual(len(clips), 27)
        self.assertEqual(len(top20), 20)
        self.assertEqual(len(extras), 7)

    def test_the_three_documented_swaps_against_creeds_4_model_set(self):
        creed = {
            "U0260", "U0677", "U0680", "U0258", "U0682", "U0239", "U0241",
            "U0642", "U0753", "U0261", "U0394", "U0749", "U0445", "U0737",
            "U0673", "U0690", "U0242", "U0238", "U0654", "U0450", "U0240",
            "U0443", "U0641", "U0745", "U0778", "U0799", "U0817",
        }
        got = make_worksheet.EXPECTED_27
        self.assertEqual(sorted(got - creed), ["U0455", "U0554", "U0761"])
        self.assertEqual(sorted(creed - got), ["U0654", "U0673", "U0749"])

    def test_generated_worksheet_has_a_blank_reference_for_every_clip(self):
        clips, top20, _ = make_worksheet.load_shortlist()
        names = make_worksheet.load_file_names()
        models = sorted(clips[0]["hypotheses"])
        md = make_worksheet.build_worksheet(clips, top20, names, models, False)
        self.assertEqual(md.count("\nREFERENCE: \n"), 27)
        # blind by default: no hypothesis text inlined in the worksheet
        for c in clips:
            for h in c["hypotheses"].values():
                if h and len(h.strip()) > 12:
                    self.assertNotIn(h.strip(), md)

    def test_generated_worksheet_parses_back_to_27_blank_blocks(self):
        clips, top20, _ = make_worksheet.load_shortlist()
        names = make_worksheet.load_file_names()
        models = sorted(clips[0]["hypotheses"])
        md = make_worksheet.build_worksheet(clips, top20, names, models, False)
        records, skipped = to_evalset.convert(
            md, make_worksheet.EXPECTED_27, allow_partial=True)
        self.assertEqual(records, [])
        self.assertEqual(sorted(skipped), sorted(make_worksheet.EXPECTED_27))

    def test_an_unfilled_worksheet_is_refused_without_allow_partial(self):
        clips, top20, _ = make_worksheet.load_shortlist()
        names = make_worksheet.load_file_names()
        models = sorted(clips[0]["hypotheses"])
        md = make_worksheet.build_worksheet(clips, top20, names, models, False)
        with self.assertRaises(to_evalset.WorksheetError):
            to_evalset.convert(md, make_worksheet.EXPECTED_27)

    def test_no_reference_is_ever_prefilled(self):
        """The one property that makes E1 worth doing."""
        clips, top20, _ = make_worksheet.load_shortlist()
        names = make_worksheet.load_file_names()
        models = sorted(clips[0]["hypotheses"])
        for show in (False, True):
            md = make_worksheet.build_worksheet(clips, top20, names, models, show)
            for line in md.splitlines():
                if line.strip().upper().startswith("REFERENCE:"):
                    self.assertEqual(line.split(":", 1)[1].strip(), "")


if __name__ == "__main__":
    unittest.main(verbosity=2)
