"""Label-to-element resolution — T-062.

Turns a model's human-readable target ("click Submit") into exactly one AX
element, or an explicit AMBIGUOUS/NOT_FOUND refusal. See
`docs/ELEMENT-RESOLUTION.md` for the design write-up this module implements.
"""

from .model import (
    AXElement,
    Candidate,
    Outcome,
    ResolutionQuery,
    ResolutionResult,
)
from .resolver import resolve

__all__ = [
    "AXElement",
    "Candidate",
    "Outcome",
    "ResolutionQuery",
    "ResolutionResult",
    "resolve",
]
