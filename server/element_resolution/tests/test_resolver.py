"""Fixture-driven tests for the label-to-element resolver — T-062.

Each JSON file under fixtures/ embodies one named failure mode from
docs/ELEMENT-RESOLUTION.md §1. Run with:

    python -m unittest discover -s server/element_resolution/tests -v

No live AX query, no screen capture, no cua-driver — every fixture is a
hand-authored AX-tree snapshot.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

from server.element_resolution.model import AXElement, Outcome, ResolutionQuery
from server.element_resolution.resolver import resolve

FIXTURES_DIR = Path(__file__).parent / "fixtures"


def _load_fixture(name: str) -> dict:
    with open(FIXTURES_DIR / name, encoding="utf-8") as f:
        return json.load(f)


def _build_elements(raw: list[dict]) -> list[AXElement]:
    elements = []
    for item in raw:
        item = dict(item)
        if "frame" in item and item["frame"] is not None:
            item["frame"] = tuple(item["frame"])
        elements.append(AXElement(**item))
    return elements


def _build_query(raw: dict) -> ResolutionQuery:
    return ResolutionQuery(**raw)


def _run_fixture(case: unittest.TestCase, filename: str) -> None:
    fixture = _load_fixture(filename)
    elements = _build_elements(fixture["elements"])
    query = _build_query(fixture["query"])
    result = resolve(elements, query)

    expected = fixture["expected"]
    case.assertEqual(
        result.outcome,
        Outcome(expected["outcome"]),
        msg=f"{filename}: {fixture.get('description')}\nreason={result.reason}",
    )
    if "element_index" in expected:
        case.assertIsNotNone(result.best, msg=f"{filename}: expected a match but got none")
        case.assertEqual(result.best.element.element_index, expected["element_index"])


class ResolverFixtureTests(unittest.TestCase):
    """One test per failure-mode fixture. Kept 1:1 so a failing fixture
    points straight at the scenario it represents, rather than one big
    parametrized blob.
    """

    def test_three_identical_labels_no_context_is_ambiguous(self):
        _run_fixture(self, "three_open_buttons_ambiguous.json")

    def test_three_identical_labels_resolved_by_active_window(self):
        _run_fixture(self, "three_open_buttons_resolved_by_window.json")

    def test_icon_only_button_matches_on_description(self):
        _run_fixture(self, "icon_only_button.json")

    def test_title_vs_description_conflict_prefers_clickable_role(self):
        _run_fixture(self, "title_vs_description_conflict.json")

    def test_truncated_label_matches_by_prefix(self):
        _run_fixture(self, "truncated_label.json")

    def test_localized_label_with_no_english_fallback_not_found(self):
        _run_fixture(self, "localized_no_match.json")

    def test_whitespace_and_case_are_ignored(self):
        _run_fixture(self, "whitespace_and_case.json")

    def test_offscreen_duplicate_is_excluded_by_default(self):
        _run_fixture(self, "offscreen_excluded.json")

    def test_enabled_state_breaks_a_tie(self):
        _run_fixture(self, "disabled_tiebreak.json")

    def test_sole_disabled_element_still_matches(self):
        _run_fixture(self, "sole_disabled_still_matches.json")

    def test_grounding_hint_no_longer_breaks_a_tie(self):
        # T-067 removed the grounding-hint disambiguator from the Rust port;
        # this fixture used to assert a resolved MATCH via that tiebreak and
        # now asserts the honest AMBIGUOUS outcome instead (see
        # docs/ELEMENT-RESOLUTION.md §6).
        _run_fixture(self, "grounding_tiebreak_resolves.json")

    def test_near_tie_is_ambiguous(self):
        _run_fixture(self, "grounding_tiebreak_still_ambiguous.json")

    def test_typo_resolves_via_fuzzy_tier(self):
        _run_fixture(self, "fuzzy_typo_match.json")

    def test_unrelated_label_is_not_found(self):
        _run_fixture(self, "dissimilar_label_not_found.json")


class NormalizeUnitTests(unittest.TestCase):
    def test_mnemonic_marker_stripped(self):
        from server.element_resolution.normalize import normalize

        self.assertEqual(normalize("&Submit"), normalize("Submit"))
        self.assertEqual(normalize("_Submit"), normalize("Submit"))

    def test_ampersand_mid_label_preserved(self):
        from server.element_resolution.normalize import normalize

        # Not a mnemonic marker -- must not be silently dropped.
        self.assertEqual(normalize("Save & Close"), "save & close")

    def test_ellipsis_variants_both_stripped(self):
        from server.element_resolution.normalize import strip_ellipsis

        self.assertEqual(strip_ellipsis("Save Doc…"), "Save Doc")
        self.assertEqual(strip_ellipsis("Save Doc..."), "Save Doc")


if __name__ == "__main__":
    unittest.main()
