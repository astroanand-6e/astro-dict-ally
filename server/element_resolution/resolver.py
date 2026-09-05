"""The resolution algorithm — see docs/ELEMENT-RESOLUTION.md §2-3 for the
design this implements. Scored match (exact > normalized > prefix > fuzzy),
then AX-native disambiguators (window, role, enabled/visible). Anything left
tied is AMBIGUOUS, not guessed.

T-067 removed a fourth disambiguator that used to live here — a weak,
last-resort tiebreak on a VLM grounding hint point. It mirrors the Rust port
(`element_resolution.rs`), which dropped it for a measured reason: T-064
found the grounding hint 32% in-box overall and 0/14 on small targets against
real macOS screenshots (`docs/LFM-GROUNDING-REAL.md`) — precisely the regime
where AX-text disambiguators tie and this tiebreak would fire, converting a
would-be AMBIGUOUS refusal into a confident wrong click. See
`docs/ELEMENT-RESOLUTION.md` §6.
"""

from __future__ import annotations

import difflib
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


def _score_element(element: AXElement, label_raw: str, label_norm: str) -> Optional[Candidate]:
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
    return Candidate(
        element=element,
        tier=tier,
        matched_field=field_name,
        fuzzy_ratio=ratio,
        role_is_clickable=element.role in CLICKABLE_ROLES,
    )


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

    scored = [_score_element(e, label_raw, label_norm) for e in pool]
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

    # There used to be a fourth disambiguator here that broke remaining ties
    # using a VLM grounding hint point (nearest-candidate-within-radius). See
    # this module's top-of-file docstring and docs/ELEMENT-RESOLUTION.md §6
    # for why T-067 removed it from the Rust port and this reference now
    # mirrors that removal — no replacement tiebreaker, no first-match
    # fallback.
    return ResolutionResult(
        outcome=Outcome.AMBIGUOUS,
        query_label=label_raw,
        candidates=tuple(candidates),
        reason=(
            f"{len(tied)} elements tied at {best_tier.name} for {label_raw!r} "
            "after window/role/enabled disambiguators; refusing to guess."
        ),
    )
