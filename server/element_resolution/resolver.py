"""The resolution algorithm — see docs/ELEMENT-RESOLUTION.md §2-3 for the
design this implements. Scored match (exact > normalized > prefix > fuzzy),
then AX-native disambiguators (window, role, enabled/visible), then an
opportunistic, weak grounding tiebreak. Anything left tied is AMBIGUOUS, not
guessed.
"""

from __future__ import annotations

import difflib
import math
from typing import Iterable, Optional

from .model import (
    CLICKABLE_ROLES,
    AXElement,
    Candidate,
    Outcome,
    ResolutionQuery,
    ResolutionResult,
    Tier,
)
from .normalize import normalize, strip_ellipsis

# Below this ratio, difflib.SequenceMatcher similarity is not considered a
# match at all (tier FUZZY is not even attempted) — a low ratio is exactly
# the "no confident visual match" case PERCEPTION-DESIGN.md §2 trigger 1
# describes, and this resolver should refuse rather than guess in that case.
FUZZY_MIN_RATIO = 0.82

FIELDS = ("ax_title", "ax_description", "ax_value", "ax_help")


def _field_tier(label_raw: str, label_norm: str, field_value: Optional[str]) -> Optional[tuple[Tier, float]]:
    """Score one AX text field against the query label. Returns (tier, ratio)
    or None if this field doesn't match at all.
    """
    if not field_value:
        return None

    if field_value == label_raw:
        return (Tier.EXACT_RAW, 1.0)

    field_norm = normalize(field_value)
    if field_norm == label_norm:
        return (Tier.EXACT_NORMALIZED, 1.0)

    # Truncation, either direction: the AX field is a truncated display of a
    # longer real label ("Save Doc…" vs "Save Document"), or the model
    # itself truncated what it read off screen.
    field_trunc = normalize(strip_ellipsis(field_value))
    label_trunc = normalize(strip_ellipsis(label_raw))
    if field_trunc and label_trunc:
        if label_trunc.startswith(field_trunc) or field_trunc.startswith(label_trunc):
            return (Tier.PREFIX_TRUNCATION, 1.0)

    ratio = difflib.SequenceMatcher(None, field_norm, label_norm).ratio()
    if ratio >= FUZZY_MIN_RATIO:
        return (Tier.FUZZY, ratio)

    return None


def _score_element(
    element: AXElement, label_raw: str, label_norm: str, hint_point: Optional[tuple[float, float]]
) -> Optional[Candidate]:
    best: Optional[tuple[Tier, float, str]] = None
    for field_name in FIELDS:
        scored = _field_tier(label_raw, label_norm, getattr(element, field_name))
        if scored is None:
            continue
        tier, ratio = scored
        if best is None or (tier.value, -ratio) < (best[0].value, -best[1]):
            best = (tier, ratio, field_name)

    if best is None:
        return None

    tier, ratio, field_name = best
    distance = None
    if hint_point is not None:
        center = element.center()
        if center is not None:
            distance = math.dist(center, hint_point)

    return Candidate(
        element=element,
        tier=tier,
        matched_field=field_name,
        fuzzy_ratio=ratio,
        role_is_clickable=element.role in CLICKABLE_ROLES,
        distance_to_hint=distance,
    )


# Grounding is a weak tiebreaker (docs/LFM-GROUNDING.md: 3/4 in-box on
# synthetic UI) — it may only decide between candidates the AX-text match has
# already shortlisted to this tier, and only when it picks out exactly one
# within a plausible radius. It is never allowed to reach past a text
# mismatch and select an element text-matching didn't already surface.
_GROUNDING_TIEBREAK_RADIUS_PX = 60.0


def _try_grounding_tiebreak(tied: list[Candidate]) -> Optional[Candidate]:
    with_distance = [c for c in tied if c.distance_to_hint is not None]
    if len(with_distance) < len(tied):
        # Some tied candidates have no frame to measure against — can't
        # safely rule them out, so don't use position to pick a winner.
        return None
    ranked = sorted(with_distance, key=lambda c: c.distance_to_hint)  # type: ignore[arg-type]
    nearest, runner_up = ranked[0], ranked[1]
    if nearest.distance_to_hint > _GROUNDING_TIEBREAK_RADIUS_PX:  # type: ignore[operator]
        return None
    # Require a clear margin, not just "closest of two guesses".
    if runner_up.distance_to_hint - nearest.distance_to_hint < _GROUNDING_TIEBREAK_RADIUS_PX / 2:  # type: ignore[operator]
        return None
    return nearest


def resolve(elements: Iterable[AXElement], query: ResolutionQuery) -> ResolutionResult:
    """Resolve `query.label` against `elements`. Never raises on ambiguity or
    no-match — those are first-class outcomes (Outcome.AMBIGUOUS /
    Outcome.NOT_FOUND), by design: a wrong click is worse than a refusal.
    """
    label_raw = query.label
    label_norm = normalize(label_raw)

    pool = list(elements)
    if query.require_on_screen:
        pool = [e for e in pool if e.on_screen]

    scored = [_score_element(e, label_raw, label_norm, query.hint_point) for e in pool]
    candidates = sorted((c for c in scored if c is not None), key=lambda c: c.sort_key())

    if not candidates:
        return ResolutionResult(
            outcome=Outcome.NOT_FOUND,
            query_label=label_raw,
            reason=(
                "No on-screen element's AXTitle/AXDescription/AXValue/AXHelp "
                f"matched {label_raw!r} at or above the fuzzy threshold "
                f"({FUZZY_MIN_RATIO}). Refusing rather than guessing."
            ),
        )

    best_tier = candidates[0].tier
    tied = [c for c in candidates if c.tier == best_tier]

    if len(tied) == 1:
        return ResolutionResult(
            outcome=Outcome.MATCH,
            query_label=label_raw,
            best=tied[0],
            candidates=tuple(candidates),
            reason=f"Unique {best_tier.name} match on {tied[0].matched_field}.",
        )

    # Disambiguator 1: active window. If exactly one tied candidate lives in
    # the window the model was looking at, prefer it.
    if query.active_window_id is not None:
        in_window = [c for c in tied if c.element.window_id == query.active_window_id]
        if len(in_window) == 1:
            return ResolutionResult(
                outcome=Outcome.MATCH,
                query_label=label_raw,
                best=in_window[0],
                candidates=tuple(candidates),
                reason=(
                    f"{len(tied)} elements tied on {best_tier.name}; resolved by "
                    f"active window {query.active_window_id!r}."
                ),
            )
        if in_window:
            tied = in_window  # narrow the pool, may still be ambiguous

    # Disambiguator 2: role. Prefer clickable roles over decorative ones
    # (e.g. a AXStaticText caption echoing a button's label).
    clickable = [c for c in tied if c.role_is_clickable]
    if clickable and len(clickable) < len(tied):
        tied = clickable
        if len(tied) == 1:
            return ResolutionResult(
                outcome=Outcome.MATCH,
                query_label=label_raw,
                best=tied[0],
                candidates=tuple(candidates),
                reason=f"{best_tier.name} match narrowed to a single clickable-role element.",
            )

    # Disambiguator 3: enabled state, only among still-tied candidates (never
    # used to throw away the sole candidate — a disabled "Submit" is still
    # "Submit" if it's the only one).
    if query.require_enabled and len(tied) > 1:
        enabled = [c for c in tied if c.element.enabled]
        if enabled and len(enabled) < len(tied):
            tied = enabled
            if len(tied) == 1:
                return ResolutionResult(
                    outcome=Outcome.MATCH,
                    query_label=label_raw,
                    best=tied[0],
                    candidates=tuple(candidates),
                    reason=f"{best_tier.name} match narrowed to a single enabled element.",
                )

    # Disambiguator 4 (last resort, weak): grounding hint point.
    if len(tied) > 1 and query.hint_point is not None:
        winner = _try_grounding_tiebreak(tied)
        if winner is not None:
            return ResolutionResult(
                outcome=Outcome.MATCH,
                query_label=label_raw,
                best=winner,
                candidates=tuple(candidates),
                reason=(
                    f"{len(tied)} elements tied after AX disambiguators; broken by "
                    "grounding hint point (weak tiebreaker, docs/LFM-GROUNDING.md)."
                ),
            )

    return ResolutionResult(
        outcome=Outcome.AMBIGUOUS,
        query_label=label_raw,
        candidates=tuple(candidates),
        reason=(
            f"{len(tied)} elements tied at {best_tier.name} for {label_raw!r} "
            "after window/role/enabled/grounding disambiguators; refusing to guess."
        ),
    )
