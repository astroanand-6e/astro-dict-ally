"""LFM2.5-VL-3B backend — T-055 smoke test.

Sibling of `server/asr/gemma_backend.py`, same shape, for the vision side of
the CUA brain instead of the audio side. Unlike the ASR backends this is not
wired into a registry/HTTP server yet — T-055 only asks for a real load +
probe path, not a service. `smoke_test.py` in this package is the runnable
entry point; see its module docstring for how to run it.

Wire format (confirmed by reading the model's own `chat_template.jinja` in
the cached snapshot, not assumed): tools are rendered into the system prompt
as `List of tools: [<json schema>, ...]`, and the assistant's tool call comes
back as Pythonic-call-list-between-special-tokens:

    <|tool_call_start|>[click(element_id="submit_btn")]<|tool_call_end|>

This is `mlx_vlm.tool_parsers.pythonic`'s format — confirmed by grep, not
guessed — so we reuse that vendored parser rather than writing a fresh regex.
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


class Lfm25VL3BAdapter(VLMAdapter):
    """LFM2.5-VL-3B, 4-bit MLX weights, loaded from the local HF cache."""

    name = "lfm2.5-vl-3b-mlx-4bit"
    model_disk_size_mb = 2200.0  # measured, see docs/LFM-VLM-EVAL.md

    def __init__(self, model_repo: str = "LiquidAI/LFM2.5-VL-3B-MLX-4bit"):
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
        """Builds the chat-templated prompt directly via the processor's own
        Jinja template, bypassing mlx_vlm.prompt_utils.apply_chat_template's
        wrapper — that wrapper's signature has no `tools` passthrough for
        every model family, but the underlying HF-style
        `processor.apply_chat_template(..., tools=...)` call does, and the
        template we read (chat_template.jinja) explicitly branches on a
        `tools` variable. Calling it directly is the most faithful way to
        reach the format this model actually expects.

        Measured fact, not assumption: `Lfm2VlProcessor.chat_template` is
        `None` — the chat template only lives on `processor.tokenizer`
        (confirmed by inspecting both at runtime), so this calls the
        tokenizer's `apply_chat_template`, not the processor's."""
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
        return self._processor.tokenizer.apply_chat_template(messages, **kwargs)

    def _generate_with_metrics(self, prompt: str, image_path: str, max_tokens: int):
        """Runs stream_generate so we can time-to-first-token, but still
        returns the same aggregate fields (text, tps) the final GenerationResult
        reports, so callers don't need two code paths."""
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
        from mlx_vlm.tool_parsers.pythonic import parse_tool_call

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
