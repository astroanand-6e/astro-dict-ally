"""Gemma 4 12B (unified) backend — T-069.

Sibling of `lfm_backend.py`, same shape, replacing LFM2.5-VL-3B as the
grounding model behind the CUA brain (see `docs/CUA-BRAIN.md` §1 for why:
LFM scored 32% in-box / 0-of-14 on small targets on the real-screenshot
corpus, see `docs/LFM-GROUNDING-REAL.md`). `server/asr/gemma_backend.py`
is a DIFFERENT model (ASR, not this VLM) and a different pipeline — this
file does not reuse any of its logic, only its name for symmetry.

Wire format facts, established by reading this repo's cached weights
directly, not assumed (see `docs/GEMMA-VLM-EVAL.md` for the full writeup):

  * Tool calls: `mlx-community/gemma-4-12B-it-4bit`'s own
    `chat_template.jinja` (grep'd directly) emits
    `<|tool_call>call:<name>{<args>}<tool_call|>` — this is
    `mlx_vlm.tool_parsers.gemma4`'s format (confirmed via
    `mlx_vlm.tool_parsers.__init__._TEMPLATE_MARKERS`, which maps the
    `<|tool_call>` marker to that exact parser module), NOT the Pythonic
    `<|tool_call_start|>[...]<|tool_call_end|>` format LFM used.
  * Grounding/bbox: unlike PaliGemma/Gemma-3, this checkpoint's tokenizer
    has **zero** `<loc####>` special tokens (grep'd `tokenizer.json` —
    0 matches). There is no dedicated location-token vocabulary to key
    off of, so bounding boxes must come back as plain-text numbers in
    whatever order/normalization the model chooses when prompted — see
    `docs/GEMMA-VLM-EVAL.md` for the empirical probe that pinned this down
    before any scoring was attempted (per T-069's own instructions: assume
    nothing, probe first).
"""

import os
import resource
import time
from typing import Any, Dict, List, Optional

from .base import GroundingResult, ToolCallResult, VLMAdapter

# Offline by default: never let a broken cache path silently fall through to
# a network download. Set before mlx_vlm/huggingface_hub is imported by load().
os.environ.setdefault("HF_HUB_OFFLINE", "1")


def _peak_rss_mb() -> float:
    """`ru_maxrss` is bytes on macOS, KB on Linux — this project only runs on
    macOS (see AGENTS.md platform notes), so bytes is the correct divisor here."""
    return resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / (1024 * 1024)


class Gemma4_12BUnifiedAdapter(VLMAdapter):
    """Gemma 4 12B (unified, encoder-free), 4-bit MLX weights, loaded from
    the local HF cache (already resident — no download, see task T-069)."""

    name = "gemma-4-12b-unified-mlx-4bit"
    model_disk_size_mb = 6300.0  # measured, mlx-community/gemma-4-12B-it-4bit

    def __init__(self, model_repo: str = "mlx-community/gemma-4-12B-it-4bit"):
        self.model_repo = model_repo
        self._model = None
        self._processor = None
        self._generate = None
        self._stream_generate = None
        self.load_time_s: Optional[float] = None
        self.load_peak_rss_mb: Optional[float] = None

    def load(self) -> None:
        from mlx_vlm import generate, stream_generate
        from mlx_vlm import load as mlx_vlm_load

        self._generate = generate
        self._stream_generate = stream_generate

        start = time.monotonic()
        self._model, self._processor = mlx_vlm_load(self.model_repo)
        self.load_time_s = time.monotonic() - start
        self.load_peak_rss_mb = _peak_rss_mb()

    def _apply_template(
        self, image_path: str, instruction: str, tools: Optional[List[Dict[str, Any]]] = None
    ) -> str:
        """Same reasoning as `Lfm25VL3BAdapter._apply_template`: call the
        tokenizer's own `apply_chat_template` directly (with `tools=`
        passthrough) rather than `mlx_vlm.prompt_utils`'s wrapper, so the
        exact template this checkpoint ships (confirmed via
        `chat_template.jinja` in the cached snapshot) is what actually
        renders."""
        messages = [
            {
                "role": "user",
                "content": [
                    {"type": "image"},
                    {"type": "text", "text": instruction},
                ],
            }
        ]
        kwargs: Dict[str, Any] = {"add_generation_prompt": True, "tokenize": False}
        if tools:
            kwargs["tools"] = tools
        # Defensive: `mlx_vlm.load()` now returns the tokenizer itself as the
        # processor in the drifted venv, not a processor object with a nested
        # `.tokenizer`. Use the nested `.tokenizer` if present, else the
        # processor itself (e.g., GemmaTokenizer).
        tok = getattr(self._processor, "tokenizer", self._processor)
        return tok.apply_chat_template(messages, **kwargs, images=[image_path])

    def _generate_with_metrics(self, prompt: str, image_path: str, max_tokens: int):
        start = time.monotonic()
        ttft_ms = None
        text_parts = []
        last = None
        for resp in self._stream_generate(
            self._model, self._processor, prompt, image=[image_path],
            max_tokens=max_tokens, verbose=False,
        ):
            if ttft_ms is None and resp.token is not None:
                ttft_ms = (time.monotonic() - start) * 1000
            if resp.text:
                text_parts.append(resp.text)
            last = resp
        latency_ms = (time.monotonic() - start) * 1000
        text = "".join(text_parts)
        tps = last.generation_tps if last else 0.0
        return text, latency_ms, ttft_ms, tps

    def ground(self, image_path: str, instruction: str, max_tokens: int = 128) -> GroundingResult:
        if self._model is None:
            self.load()
        try:
            prompt = self._apply_template(image_path, instruction)
            text, latency_ms, ttft_ms, tps = self._generate_with_metrics(
                prompt, image_path, max_tokens
            )
            # T-074: detect when model claims no image was provided, fail loudly
            # rather than silently scoring as miss.
            if "no image provided" in text.lower():
                raise RuntimeError(
                    f"Model refused to process image (returned: {text[:100]!r}). "
                    f"Image may not have been attached to the message in this venv's mlx_vlm version."
                )
            return GroundingResult(
                raw_text=text,
                provider=self.name,
                latency_ms=latency_ms,
                tokens_per_sec=tps,
                ttft_ms=ttft_ms,
            )
        except Exception as e:  # noqa: BLE001 — smoke test: report, don't hide
            return GroundingResult(provider=self.name, error=str(e))

    def tool_call(
        self, image_path: str, instruction: str, tools: List[Dict[str, Any]], max_tokens: int = 128
    ) -> ToolCallResult:
        from mlx_vlm.tool_parsers.gemma4 import parse_tool_call

        if self._model is None:
            self.load()
        try:
            prompt = self._apply_template(image_path, instruction, tools=tools)
            text, latency_ms, _ttft_ms, tps = self._generate_with_metrics(
                prompt, image_path, max_tokens
            )
        except Exception as e:  # noqa: BLE001
            return ToolCallResult(provider=self.name, error=str(e))

        result = ToolCallResult(
            raw_text=text, provider=self.name, latency_ms=latency_ms, tokens_per_sec=tps
        )
        try:
            result.parsed = parse_tool_call(text)
        except Exception as e:  # noqa: BLE001 — malformed/missing call is a valid finding
            result.parse_error = str(e)
        return result

    def unload(self) -> None:
        self._model = None
        self._processor = None
