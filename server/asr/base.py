from dataclasses import dataclass, field
from typing import Any, Dict, Optional


@dataclass
class TranscriptionResult:
    success: bool
    transcript: str = ""
    provider: str = ""
    latency_ms: float = 0.0
    audio_duration_ms: float = 0.0
    rtfx: float = 0.0
    peak_rss_mb: Optional[float] = None
    error: Optional[str] = None
    extra: Dict[str, Any] = field(default_factory=dict)


class ASRAdapter:
    name: str = "unknown"
    model_disk_size_mb: Optional[float] = None

    def load(self) -> None:
        """One-time model load + warmup. Timed separately from per-item latency."""
        raise NotImplementedError

    def transcribe(self, wav_path: str) -> TranscriptionResult:
        """Transcribe a single 16kHz mono WAV file."""
        raise NotImplementedError

    def unload(self) -> None:
        """Best-effort cleanup. No-op by default."""
        pass
