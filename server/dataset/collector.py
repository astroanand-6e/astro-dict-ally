"""Dataset Collector & Mechanistic Interpretability Logger.

Records code-switched audio turns, transcriptions, token logprobs (for distillation),
and script-transition entropy for mechanistic interpretability analysis.
"""

from __future__ import annotations

import json
import os
import shutil
import time
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Any, Dict, List, Optional


@dataclass
class TurnRecord:
    timestamp: float
    utterance_id: str
    audio_path: str
    transcript: str
    tokens: List[Dict[str, Any]]
    duration_ms: float
    latency_ms: float
    rtfx: float
    model: str
    script_stats: Dict[str, Any]


def analyze_script_distribution(text: str) -> Dict[str, Any]:
    """Measures character and word script distribution (Latin vs Devanagari)."""
    devanagari_count = 0
    latin_count = 0
    other_count = 0

    for ch in text:
        code = ord(ch)
        if 0x0900 <= code <= 0x097F:
            devanagari_count += 1
        elif (0x0041 <= code <= 0x005A) or (0x0061 <= code <= 0x007A):
            latin_count += 1
        elif not ch.isspace():
            other_count += 1

    total = devanagari_count + latin_count + other_count
    return {
        "latin_ratio": round(latin_count / total, 4) if total else 1.0,
        "devanagari_ratio": round(devanagari_count / total, 4) if total else 0.0,
        "pure_latin": devanagari_count == 0,
        "total_chars": total,
    }


class DatasetCollector:
    def __init__(self, data_dir: str = "server/data/dataset_collector"):
        self.data_dir = Path(data_dir)
        self.audio_dir = self.data_dir / "audio"
        self.manifest_path = self.data_dir / "manifest.jsonl"
        self.audio_dir.mkdir(parents=True, exist_ok=True)

    def record_turn(
        self,
        wav_path: str,
        transcript: str,
        tokens: Optional[List[Dict[str, Any]]] = None,
        duration_ms: float = 0.0,
        latency_ms: float = 0.0,
        rtfx: float = 0.0,
        model: str = "gemma-12b-aeon",
    ) -> TurnRecord:
        utt_id = f"utt_{int(time.time() * 1000)}"
        dest_audio = self.audio_dir / f"{utt_id}.wav"

        # Copy audio into dataset storage
        if os.path.isfile(wav_path):
            shutil.copyfile(wav_path, dest_audio)
        else:
            dest_audio = Path(wav_path)

        script_stats = analyze_script_distribution(transcript)

        record = TurnRecord(
            timestamp=time.time(),
            utterance_id=utt_id,
            audio_path=str(dest_audio),
            transcript=transcript,
            tokens=tokens or [],
            duration_ms=duration_ms,
            latency_ms=latency_ms,
            rtfx=rtfx,
            model=model,
            script_stats=script_stats,
        )

        with self.manifest_path.open("a", encoding="utf-8") as f:
            f.write(json.dumps(asdict(record), ensure_ascii=False) + "\n")

        return record
