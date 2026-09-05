"""Data shapes for label-to-element resolution.

`AXElement` is deliberately a plain, serializable shape so fixtures can be
authored as JSON (see `tests/fixtures/*.json`) and loaded without a live AX
query — this module never talks to a real accessibility tree.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from enum import Enum
from typing import Optional


# Roles a model plausibly means when it says "click <label>". Used to
# deprioritize decorative matches (e.g. a AXStaticText caption that happens
# to repeat a button's label) without discarding them outright — see
# docs/ELEMENT-RESOLUTION.md §2 "role disambiguator".
CLICKABLE_ROLES = frozenset(
    {
        "AXButton",
        "AXMenuItem",
        "AXMenuButton",
        "AXCheckBox",
        "AXRadioButton",
        "AXLink",
        "AXPopUpButton",
        "AXTab",
        "AXCell",  # table/list rows are often click targets by their text
    }
)


@dataclass(frozen=True)
class AXElement:
    """One node from an AX-tree snapshot, as `cua-driver`/Peekaboo would
    surface it. Fields mirror the AX attributes that disagree in practice
    (AXTitle vs AXDescription vs AXValue vs AXHelp) rather than collapsing
    them into one "label" string, because which one carries the human-visible
    text varies by role and app (see docs/ELEMENT-RESOLUTION.md §1).
    """

    element_index: int
    role: str
    window_id: str
    pid: int = 0
    ax_title: Optional[str] = None
    ax_description: Optional[str] = None
    ax_value: Optional[str] = None
    ax_help: Optional[str] = None
    enabled: bool = True
    on_screen: bool = True
    # (x, y, w, h) in the same coordinate space as any hint_point passed in
    # ResolutionQuery. Optional because not every AX node reports a frame.
    frame: Optional[tuple[float, float, float, float]] = None

    def text_fields(self) -> dict[str, Optional[str]]:
        return {
            "ax_title": self.ax_title,
            "ax_description": self.ax_description,
            "ax_value": self.ax_value,
            "ax_help": self.ax_help,
        }

    def center(self) -> Optional[tuple[float, float]]:
        if self.frame is None:
            return None
        x, y, w, h = self.frame
        return (x + w / 2, y + h / 2)


class Outcome(str, Enum):
    MATCH = "match"
    AMBIGUOUS = "ambiguous"
    NOT_FOUND = "not_found"


class Tier(int, Enum):
    """Match quality, best (lowest) to worst. Ordering is the scored-match
    priority from docs/ELEMENT-RESOLUTION.md §2: exact > normalized > prefix
    (truncation) > fuzzy.
    """

    EXACT_RAW = 0
    EXACT_NORMALIZED = 1
    PREFIX_TRUNCATION = 2
    FUZZY = 3


@dataclass(frozen=True)
class Candidate:
    """One AX element scored against the query label."""

    element: AXElement
    tier: Tier
    matched_field: str  # which of ax_title/ax_description/ax_value/ax_help hit
    fuzzy_ratio: float = 1.0  # 1.0 for exact/prefix tiers; <1.0 only for FUZZY
    role_is_clickable: bool = False
    distance_to_hint: Optional[float] = None

    def sort_key(self) -> tuple:
        # Lower is better on every axis here.
        return (
            self.tier.value,
            0 if self.role_is_clickable else 1,
            -self.fuzzy_ratio,
            self.distance_to_hint if self.distance_to_hint is not None else float("inf"),
        )


@dataclass(frozen=True)
class ResolutionQuery:
    """What the model asked for, plus whatever disambiguating context Astro
    already has for free (no extra model round-trip needed to supply these).
    """

    label: str
    active_window_id: Optional[str] = None
    require_enabled: bool = True
    # Weak tiebreaker only — see docs/ELEMENT-RESOLUTION.md §3. Populated
    # from a grounding pass (docs/LFM-GROUNDING.md: 3/4 accuracy on synthetic
    # UI), never trusted to pick an element the AX-text match didn't already
    # shortlist.
    hint_point: Optional[tuple[float, float]] = None
    # Elements filtered to on_screen only, by default. Set False for tools
    # that explicitly need to act on offscreen/background elements.
    require_on_screen: bool = True


@dataclass(frozen=True)
class ResolutionResult:
    outcome: Outcome
    query_label: str
    best: Optional[Candidate] = None
    # All candidates considered, sorted best-first. Populated for MATCH (just
    # the winner plus runners-up, for audit) and always populated for
    # AMBIGUOUS (this list *is* the re-prompt payload — see
    # docs/ELEMENT-RESOLUTION.md §3).
    candidates: tuple[Candidate, ...] = field(default_factory=tuple)
    reason: str = ""
