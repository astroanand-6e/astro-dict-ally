#!/usr/bin/env python3
"""Fixture tests for the scorer. Stdlib unittest — `python3 -m unittest
discover -s eval`.

Every case asserts an error count that was worked out BY HAND from the two
strings, not read off the implementation. That is the only way a scorer test is
worth anything: a test that asserts whatever the code currently prints will
happily lock in a wrong number.
"""

from __future__ import annotations

import contextlib
import io
import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import score  # noqa: E402

FIXTURES = os.path.join(os.path.dirname(os.path.abspath(__file__)), "fixtures")


def one(reference, hypothesis, tags, **kw):
    """Score a single utterance pair, returning the corpus summary."""
    return score.score_dataset(
        [{"utt_id": "u1", "reference": reference, "tags": tags}],
        {"u1": hypothesis},
        model_id="test",
        **kw,
    )["summary"]


class TestNormalisation(unittest.TestCase):
    def test_case_and_punctuation_folded_but_reported(self):
        """D3/D4: `Hello, World!` vs `hello world` is zero word errors — and the
        case/punct difference is still visible in the report."""
        s = one("Hello, World!", "hello world", ["en", "en"])
        self.assertEqual(s["wer"], 0.0)
        self.assertEqual(s["counts"]["sub"], 0)
        self.assertEqual(s["case_error_rate"], 1.0)  # both tokens differ in case
        self.assertEqual(s["punct_error_rate"], 1.0)  # both differ in punctuation

    def test_normalisation_changes_the_answer(self):
        """D9: four romanisation variants. Unfolded this is 4 substitutions out
        of 6 (WER 0.667); the policy says they are the same words."""
        ref = "Mumbai mein aaj weather kaisa hai"
        hyp = "mumbai me aj weather kesa he"  # me/aj/kesa/he are variants
        tags = ["neutral", "hi", "hi", "en", "hi", "hi"]
        self.assertEqual(one(ref, hyp, tags)["wer"], 0.0)

        raw_ref = [t.text for t in score.normalise(ref, tags).tokens]
        raw_hyp = hyp.lower().split()
        unfolded = score.align(raw_ref, raw_hyp)
        self.assertEqual(sum(1 for o in unfolded if o[0] == "sub"), 4)

    def test_numbers_fold_to_digits_across_languages(self):
        """D5: `three`, `teen` and `3` are one token. English and Hindi
        renderings of the same number must not be an error either way."""
        tags = ["en", "neutral", "hi", "hi"]
        for hyp in ("Meeting 3 baje hai", "Meeting teen baje hai"):
            with self.subTest(hyp=hyp):
                self.assertEqual(one("Meeting three baje hai", hyp, tags)["wer"], 0.0)

    def test_ambiguous_numerals_are_not_folded(self):
        """D5's stated limitation: `do` is Hindi for `give`, so it is NOT in the
        number table. Folding it would corrupt a real word."""
        self.assertNotIn("do", score.NUMBER_WORDS)
        self.assertNotIn("saath", score.NUMBER_WORDS)
        self.assertNotIn("haan", score.FILLERS)  # D6: "yes", not a hesitation
        self.assertNotIn("arre", score.FILLERS)

    def test_reference_with_devanagari_is_rejected(self):
        """D1: references are romanised. Indic script in a reference is a
        broken reference, not something to quietly fold."""
        with self.assertRaises(ValueError) as ctx:
            score.normalise("kam se kam हिंदी", ["hi"] * 4, is_reference=True)
        self.assertIn("romanised", str(ctx.exception))

    def test_indic_hypothesis_fails_loudly_without_the_optional_dep(self):
        """D2: never score unfolded Devanagari against a Roman reference — that
        reports ~100% WER and reads as a model failure, not a missing install.
        Either the fold works, or it raises. Never silence."""
        try:
            out = score.normalise("कम से कम", None)
        except RuntimeError as exc:
            self.assertIn("Indic script", str(exc))
        else:
            self.assertEqual([t.text for t in out.tokens], ["kam", "se", "kam"])
            self.assertEqual(out.indic_source_tokens, 3)
            self.assertFalse(score.has_indic(" ".join(t.text for t in out.tokens)))

    def test_hyphen_splits_and_apostrophe_survives(self):
        """D4: `re-run` is two tokens; `don't` is one."""
        toks = [t.text for t in score.normalise("Re-run don't", ["en", "en"]).tokens]
        self.assertEqual(toks, ["re", "run", "don't"])

    def test_tag_count_must_match_token_count(self):
        with self.assertRaises(ValueError):
            score.normalise("a b c", ["en", "en"])


class TestErrorCounting(unittest.TestCase):
    def test_perfect_match(self):
        s = one("the build is green", "the build is green", ["en"] * 4)
        self.assertEqual((s["wer"], s["cer"]), (0.0, 0.0))
        self.assertEqual(s["counts"]["sub"] + s["counts"]["del"] + s["counts"]["ins"], 0)

    def test_one_of_each_operation(self):
        """ref: the quick brown fox jumps      (5 tokens)
        hyp: the slow brown fox now jumps
             the=eq  quick->slow=SUB  brown=eq  fox=eq  +now=INS  jumps=eq
        1 sub + 1 ins + 0 del over 5 reference tokens = 0.4"""
        s = one(
            "the quick brown fox jumps",
            "the slow brown fox now jumps",
            ["en"] * 5,
        )
        self.assertEqual(s["counts"]["sub"], 1)
        self.assertEqual(s["counts"]["ins"], 1)
        self.assertEqual(s["counts"]["del"], 0)
        self.assertEqual(s["wer"], round(2 / 5, 6))

    def test_deletion(self):
        s = one("ship it now", "ship now", ["en"] * 3)
        self.assertEqual(s["counts"]["del"], 1)
        self.assertEqual(s["wer"], round(1 / 3, 6))

    def test_cer_counts_characters(self):
        """`cat` vs `cot` — one character substitution in 3 characters, while
        the word error rate is a full 1.0. CER is what distinguishes a near
        miss from a wrong word."""
        s = one("cat", "cot", ["en"])
        self.assertEqual(s["wer"], 1.0)
        self.assertEqual(s["counts"]["char_errors"], 1)
        self.assertEqual(s["cer"], round(1 / 3, 6))

    def test_pooled_not_averaged(self):
        """Corpus WER pools errors over tokens. A 1-error 2-token utterance and
        a clean 8-token one give 1/10, not the mean of 0.5 and 0.0."""
        report = score.score_dataset(
            [
                {"utt_id": "a", "reference": "ship it", "tags": ["en", "en"]},
                {
                    "utt_id": "b",
                    "reference": "the build is green so we can ship",
                    "tags": ["en"] * 8,
                },
            ],
            {"a": "ship that", "b": "the build is green so we can ship"},
            model_id="test",
        )
        self.assertEqual(report["summary"]["wer"], round(1 / 10, 6))

    def test_missing_hypothesis_is_an_error_not_a_skip(self):
        """A partial run is a different measurement, not a smaller one."""
        with self.assertRaises(ValueError):
            score.score_dataset(
                [
                    {"utt_id": "a", "reference": "ship it", "tags": ["en", "en"]},
                    {"utt_id": "b", "reference": "ship it", "tags": ["en", "en"]},
                ],
                {"a": "ship it"},
                model_id="test",
            )


class TestCodeSwitch(unittest.TestCase):
    # Mumbai mein aaj weather kaisa hai
    #   0      1    2      3     4    5
    # neutral  hi   hi     en    hi   hi
    # non-neutral run: 1,2,3,4,5 -> switches at (2->3) and (3->4): 2 points.
    # switch-adjacent reference tokens: {2,3} u {3,4} = {2,3,4}
    REF = "Mumbai mein aaj weather kaisa hai"
    TAGS = ["neutral", "hi", "hi", "en", "hi", "hi"]

    def test_switch_point_detection_skips_neutral(self):
        toks = score.normalise(self.REF, self.TAGS).tokens
        self.assertEqual(score._switch_points(toks), [2, 3])

    def test_error_at_the_switch(self):
        """The single English token in a Hindi frame is misheard. Both switch
        points are destroyed by that one error — which is the whole point of
        measuring them separately from WER."""
        s = one(self.REF, "Mumbai mein aaj wether kaisa hai", self.TAGS)
        self.assertEqual(s["wer"], round(1 / 6, 6))
        self.assertEqual(s["switch_point_accuracy"], 0.0)
        self.assertEqual(s["switch_adjacent_wer"], round(1 / 3, 6))
        self.assertEqual(s["non_switch_wer"], 0.0)
        self.assertEqual(s["per_language"]["en"]["error_rate"], 1.0)
        self.assertEqual(s["per_language"]["hi"]["error_rate"], 0.0)

    def test_error_away_from_the_switch(self):
        """Same 1/6 WER, opposite diagnosis: switch handling is perfect and the
        failure is general. A single WER number cannot tell these two runs
        apart; that is why the harness exists."""
        s = one(self.REF, "Mumbai mein aaj weather kaisa hain", self.TAGS)
        self.assertEqual(s["wer"], round(1 / 6, 6))
        self.assertEqual(s["switch_point_accuracy"], 1.0)
        self.assertEqual(s["switch_adjacent_wer"], 0.0)
        self.assertEqual(s["non_switch_wer"], round(1 / 3, 6))

    def test_hallucination_at_the_seam_breaks_only_that_switch(self):
        """Every reference token is recognised, but a token is inserted between
        `aaj` and `weather`. The seam is still wrong — the §3 repeat-loop
        failure mode looks exactly like this."""
        s = one(self.REF, "Mumbai mein aaj to weather kaisa hai", self.TAGS)
        self.assertEqual(s["counts"]["sub"], 0)
        self.assertEqual(s["counts"]["del"], 0)
        self.assertEqual(s["counts"]["ins"], 1)
        self.assertEqual(s["switch_point_accuracy"], 0.5)  # 1 of 2 survives
        self.assertEqual(s["switch_adjacent_wer"], round(1 / 3, 6))

    def test_perfect_switch_handling(self):
        s = one(self.REF, "mumbai mein aaj weather kaisa hai", self.TAGS)
        self.assertEqual(s["switch_point_accuracy"], 1.0)
        self.assertEqual(s["counts"]["switch_points"], 2)

    def test_neutral_token_does_not_manufacture_switches(self):
        """A proper noun between two Hindi words is one continuous frame, not
        two switches (D11)."""
        s = one(
            "kal Mumbai jana hai",
            "kal Mumbai jana hai",
            ["hi", "neutral", "hi", "hi"],
        )
        self.assertEqual(s["counts"]["switch_points"], 0)
        self.assertIsNone(s["switch_point_accuracy"])


class TestDisfluencies(unittest.TestCase):
    def test_fillers_removed_from_both_sides_by_default(self):
        """D6: the model dropped `umm`, which is correct product behaviour and
        must not score as a deletion — but it IS reported."""
        s = one("umm ship it now", "ship it now", ["neutral", "en", "en", "en"])
        self.assertEqual(s["wer"], 0.0)
        self.assertEqual(s["fillers"]["reference"], 1)
        self.assertEqual(s["fillers"]["hypothesis"], 0)
        self.assertEqual(s["fillers"]["deleted_by_model"], 1)

    def test_keep_fillers_scores_them(self):
        s = one(
            "umm ship it now",
            "ship it now",
            ["neutral", "en", "en", "en"],
            keep_fillers=True,
        )
        self.assertEqual(s["counts"]["del"], 1)
        self.assertEqual(s["wer"], round(1 / 4, 6))

    def test_false_starts_are_verbatim_by_default(self):
        """D7: `<fs>ja</fs>` was said, so transcribing it is correct."""
        ref = "main kal <fs>ja</fs> main aaj jaunga"
        tags = ["hi"] * 6
        self.assertEqual(one(ref, "main kal ja main aaj jaunga", tags)["wer"], 0.0)
        # Dropping it is a deletion against the verbatim reference: 1 of 6.
        self.assertEqual(
            one(ref, "main kal main aaj jaunga", tags)["wer"], round(1 / 6, 6)
        )

    def test_drop_false_starts_scores_clean_intent(self):
        ref = "main kal <fs>ja</fs> main aaj jaunga"
        tags = ["hi"] * 6
        s = one(ref, "main kal main aaj jaunga", tags, drop_false_starts=True)
        self.assertEqual(s["wer"], 0.0)
        self.assertEqual(s["counts"]["ref_tokens"], 5)


class TestResultsDiscipline(unittest.TestCase):
    RECORDS = [{"utt_id": "a", "reference": "ship it", "tags": ["en", "en"]}]

    def _report(self, hyp="ship it", model_id="m1"):
        return score.score_dataset(self.RECORDS, {"a": hyp}, model_id=model_id)

    def test_hash_is_stable_and_policy_sensitive(self):
        h = score.evalset_hash(self.RECORDS)
        self.assertEqual(h, score.evalset_hash(list(self.RECORDS)))
        original = score.NORMALISATION_POLICY_VERSION
        try:
            score.NORMALISATION_POLICY_VERSION = "999"
            self.assertNotEqual(h, score.evalset_hash(self.RECORDS))
        finally:
            score.NORMALISATION_POLICY_VERSION = original

    def test_hash_ignores_record_order(self):
        recs = [
            {"utt_id": "b", "reference": "ship it", "tags": ["en", "en"]},
            {"utt_id": "a", "reference": "hold on", "tags": ["en", "en"]},
        ]
        self.assertEqual(score.evalset_hash(recs), score.evalset_hash(recs[::-1]))

    def test_results_are_keyed_and_never_overwritten(self):
        with tempfile.TemporaryDirectory() as tmp:
            r1 = self._report()
            p1 = score.write_result(tmp, r1)
            # Identical re-run: byte-identical, same path, no error.
            self.assertEqual(score.write_result(tmp, r1), p1)

            # Different hypotheses for the same (eval set, model) land
            # elsewhere rather than clobbering the first number.
            p2 = score.write_result(tmp, self._report(hyp="ship that"))
            self.assertNotEqual(p1, p2)
            self.assertEqual(os.path.dirname(p1), os.path.dirname(p2))

            # A different model gets its own directory under the same eval set.
            p3 = score.write_result(tmp, self._report(model_id="m2"))
            self.assertEqual(
                os.path.dirname(os.path.dirname(p1)),
                os.path.dirname(os.path.dirname(p3)),
            )

            # Tampering with a stored result is refused, not silently fixed.
            with open(p1, "w", encoding="utf-8") as fh:
                fh.write("{}\n")
            with self.assertRaises(RuntimeError):
                score.write_result(tmp, r1)

            # runs.jsonl is append-only provenance, so it has one line per
            # write_result call INCLUDING the idempotent re-run -- four, not
            # three. The result files are what must not change; the log is what
            # records that a run happened, and re-running is a fact worth
            # keeping (result files carry no timestamp precisely so that they
            # can stay byte-identical).
            eh = r1["eval_set"]["content_hash"][:16]
            with open(os.path.join(tmp, eh, "runs.jsonl"), encoding="utf-8") as fh:
                self.assertEqual(len(fh.read().splitlines()), 4)
            with open(os.path.join(tmp, eh, "EVALSET.json"), encoding="utf-8") as fh:
                self.assertEqual(json.load(fh)["utt_ids"], ["a"])

    def test_options_change_the_hypothesis_key(self):
        """Scoring the same output with --keep-fillers is a different number and
        must not land on top of the default one."""
        a = score.score_dataset(self.RECORDS, {"a": "ship it"}, model_id="m")
        b = score.score_dataset(
            self.RECORDS, {"a": "ship it"}, model_id="m", keep_fillers=True
        )
        self.assertNotEqual(
            a["hypotheses"]["content_hash"], b["hypotheses"]["content_hash"]
        )


class TestCli(unittest.TestCase):
    @staticmethod
    @contextlib.contextmanager
    def quiet():
        """score.main prints the summary; the test cares about the exit path."""
        with contextlib.redirect_stdout(io.StringIO()), \
                contextlib.redirect_stderr(io.StringIO()):
            yield

    def test_fixtures_score_end_to_end(self):
        with self.quiet():
            rc = score.main(
            [
                    "--eval-set", os.path.join(FIXTURES, "example_evalset.jsonl"),
                    "--hyp", os.path.join(FIXTURES, "example_hyp.jsonl"),
                    "--model-id", "fixture-demo",
                ]
            )
        self.assertEqual(rc, 0)

    def test_publish_refuses_guessed_tags(self):
        with tempfile.TemporaryDirectory() as tmp:
            setpath = os.path.join(tmp, "s.jsonl")
            hyppath = os.path.join(tmp, "h.jsonl")
            with open(setpath, "w", encoding="utf-8") as fh:
                fh.write(json.dumps({"utt_id": "a", "reference": "ship it"}) + "\n")
            with open(hyppath, "w", encoding="utf-8") as fh:
                fh.write(json.dumps({"utt_id": "a", "hypothesis": "ship it"}) + "\n")
            args = ["--eval-set", setpath, "--hyp", hyppath, "--model-id", "m"]
            with self.quiet():
                # Untagged and not asking for guesses: refuse.
                with self.assertRaises(SystemExit):
                    score.main(args)
                # Guessing is fine for a smoke test...
                self.assertEqual(score.main(args + ["--guess-tags"]), 0)
                # ...but never publishable (D11).
                with self.assertRaises(SystemExit):
                    score.main(args + ["--guess-tags", "--publish"])


if __name__ == "__main__":
    unittest.main(verbosity=2)
