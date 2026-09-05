from dataclasses import dataclass, field
from typing import Any, Dict, Optional


@dataclass
class GroundingResult:
    """Result of asking the model to locate a named UI element."""

    raw_text: str = ""
    provider: str = ""
    latency_ms: float = 0.0
    tokens_per_sec: float = 0.0
    ttft_ms: Optional[float] = None
    error: Optional[str] = None
    extra: Dict[str, Any] = field(default_factory=dict)


@dataclass
class ToolCallResult:
    """Result of a tool-call probe: the raw generation plus whatever we could
    parse out of it. `parsed` stays None (not `{}`) whenever parsing failed, so
    a caller can distinguish "no call found" from "empty-arg call found"."""

    raw_text: str = ""
    provider: str = ""
    latency_ms: float = 0.0
    tokens_per_sec: float = 0.0
    parsed: Optional[Dict[str, Any]] = None
    parse_error: Optional[str] = None
    error: Optional[str] = None


class VLMAdapter:
    """Sibling of `server/asr/base.py`'s `ASRAdapter`, same shape, for the
    vision-language (CUA-brain) side instead of the audio side."""

    name: str = "unknown"
    model_disk_size_mb: Optional[float] = None

    def load(self) -> None:
        """One-time model + processor load. Timed separately by the caller."""
        raise NotImplementedError

    def ground(self, image_path: str, instruction: str) -> GroundingResult:
        """Ask the model to locate a described UI element in `image_path`."""
        raise NotImplementedError

    def tool_call(self, image_path: str, instruction: str, tools: list) -> ToolCallResult:
        """Ask the model to emit a tool call for `instruction`, given `tools`
        (OpenAI-style function schemas) and an image for grounding context."""
        raise NotImplementedError

    def unload(self) -> None:
        """Best-effort cleanup. No-op by default."""
        pass
