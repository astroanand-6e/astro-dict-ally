"""Speech-to-Speech (S2S) Pipeline.

Connects:
1. Audio Perception: On-device Gemma 12B AEON-7 Code-Switching ASR
2. Deliberative Brain: Hermes Agent Reasoning (<think>) & Structured Actions (<tool_call>)
3. Audio Synthesis: Local TTS Router (Kokoro MLX & Chatterbox Multilingual)
"""

from __future__ import annotations

import json
import os
import re
import tempfile
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Dict, Iterator, List, Optional

from server.asr.registry import make_adapter
from server.s2s.stream_parser import HermesStreamParser, StreamEvent
from server.tts.registry import make_default_router
from server.tts.router import TTSRouter

THINK_REGEX = re.compile(r"<think>(.*?)</think>|<\|channel\>thought\s*(.*?)\<channel\|\>", re.DOTALL)
TOOL_CALL_REGEX = re.compile(r"<tool_call\s*>?\s*(\{.*?\})\s*>?\s*</tool_call>", re.DOTALL)
CHANNEL_CLEAN_REGEX = re.compile(r"<\|channel\>.*?\<channel\|\>", re.DOTALL)
CLICKY_POINT_REGEX = re.compile(r"\[POINT:(?:none|(\d+)\s*,\s*(\d+)(?::([^\]:\s][^\]:]*?))?(?::screen(\d+))?)\]")
CLICKY_RECT_REGEX = re.compile(r"\[RECT:(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)(?::([^\]:\s][^\]:]*?))?\]")

HERMES_SYSTEM_PROMPT = (
    "You are Astro, a helpful, natural on-device macOS companion who speaks colloquial "
    "Hinglish and English. You understand code-switched audio and instructions seamlessly.\n\n"
    "Guidelines:\n"
    "1. Deliberate internally first inside <think>...</think> tags. Plan what the user wants, "
    "analyze screen context if present, and decide if an action is needed.\n"
    "2. If you need to point at or highlight an item on screen, or execute an action, call tools "
    "inside <tool_call>{\"name\": \"...\", \"arguments\": {...}}</tool_call>.\n"
    "Available tools:\n"
    "- point_element(x, y, label): Move the floating avatar to point at coordinate (x, y)\n"
    "- highlight_region(x, y, w, h, label): Draw a bounding box over a region\n"
    "- launch_app(app_name): Open a macOS application (e.g. 'Safari', 'VLC')\n"
    "- click_element(element_id): Click an accessibility element\n"
    "3. Keep your spoken user-facing reply outside of <think> and <tool_call>. "
    "Speak naturally, warmly, and concisely (1-2 sentences). Never read out coordinates or tool json."
)


@dataclass
class S2STurnResult:
    input_text: str
    thought: Optional[str] = None
    spoken_reply: str = ""
    tool_calls: List[Dict[str, Any]] = field(default_factory=list)
    visual_targets: List[Dict[str, Any]] = field(default_factory=list)
    audio_bytes: bytes = b""
    sample_rate: int = 24000
    asr_latency_ms: float = 0.0
    llm_latency_ms: float = 0.0
    tts_latency_ms: float = 0.0
    total_latency_ms: float = 0.0


class SpeechToSpeechPipeline:
    def __init__(
        self,
        asr_backend: str = "astro",
        tts_engine: str = "kokoro",
        allow_hindi_voices: bool = True,
    ):
        self.asr_backend_name = asr_backend
        self.tts_engine_name = tts_engine
        self.allow_hindi = allow_hindi_voices

        self.asr_adapter = None
        self.tts_router: Optional[TTSRouter] = None
        self.llm_model = None
        self.llm_processor = None

    def warmup(self) -> None:
        """Eagerly loads ASR, LLM, and TTS components."""
        print(f"[S2S] Initializing ASR adapter '{self.asr_backend_name}'...")
        self.asr_adapter = make_adapter(self.asr_backend_name)
        self.asr_adapter.load()

        # Share the loaded Gemma 12B model/processor from ASR adapter for LLM turns
        self.llm_model = getattr(self.asr_adapter, "_model", None)
        self.llm_processor = getattr(self.asr_adapter, "_processor", None)

        print(f"[S2S] Initializing TTS router (engine={self.tts_engine_name}, hindi={self.allow_hindi})...")
        self.tts_router = make_default_router(
            allow_hindi_voices=self.allow_hindi,
            engine=self.tts_engine_name,
        )
        self.tts_router.load()
        print("[S2S] All pipeline components ready!")

    def transcribe_audio(self, wav_path: str) -> str:
        if self.asr_adapter is None:
            self.warmup()
        res = self.asr_adapter.transcribe(wav_path)
        if not res.success:
            raise RuntimeError(f"ASR transcription failed: {res.error}")
        return res.transcript

    def _format_prompt(self, prompt: str) -> str:
        """Applies the model's chat template to one user turn.

        Shared by `generate_reply` and `stream_reply` so the streaming and
        batch paths cannot drift into prompting the same model two different
        ways — which would make a streamed reply and a batch reply
        incomparable in the harness.
        """
        chat_messages = [
            {"role": "system", "content": HERMES_SYSTEM_PROMPT},
            {"role": "user", "content": prompt},
        ]
        tokenizer = getattr(self.llm_processor, "tokenizer", self.llm_processor)
        if hasattr(tokenizer, "apply_chat_template"):
            return tokenizer.apply_chat_template(
                chat_messages,
                tokenize=False,
                add_generation_prompt=True,
            )
        return f"{HERMES_SYSTEM_PROMPT}\n\nUser: {prompt}\nAstro:"

    def generate_reply(self, prompt: str, image_path: Optional[str] = None) -> str:
        if self.llm_model is None or self.llm_processor is None:
            self.warmup()

        from mlx_vlm import generate

        formatted = self._format_prompt(prompt)

        img = image_path if image_path and os.path.isfile(image_path) else None
        res = generate(
            self.llm_model,
            self.llm_processor,
            formatted,
            image=img,
            max_tokens=300,
            verbose=False,
        )
        return res.text.strip()

    def stream_reply(
        self,
        prompt: str,
        image_path: Optional[str] = None,
        max_tokens: int = 300,
    ) -> Iterator[StreamEvent]:
        """Same generation as `generate_reply`, surfaced token by token.

        The non-streaming path exists for batch/eval callers and stays; this
        one exists because a conversational surface that shows nothing for the
        2.4 s the brain takes to think (measured in `docs/PRODUCT-SURFACES.md`
        §7's S2S run) reads as broken even though it is working. Splitting the
        interleaved stream into thought / reply / tool channels is
        `stream_parser.HermesStreamParser`'s job, not this method's.

        Yields, in order: zero or more `thought`/`reply`/`tool_call`/
        `visual_target` events, then one `done` event carrying the assembled
        reply and latency, so a caller never has to re-concatenate deltas to
        know what was finally said.
        """
        if self.llm_model is None or self.llm_processor is None:
            self.warmup()

        from mlx_vlm import stream_generate

        formatted = self._format_prompt(prompt)
        img = image_path if image_path and os.path.isfile(image_path) else None

        parser = HermesStreamParser()
        t_start = time.monotonic()
        first_token_ms: Optional[float] = None

        for step in stream_generate(
            self.llm_model,
            self.llm_processor,
            formatted,
            image=img,
            max_tokens=max_tokens,
        ):
            piece = getattr(step, "text", None)
            if piece is None:
                piece = str(step)
            if not piece:
                continue
            if first_token_ms is None:
                first_token_ms = (time.monotonic() - t_start) * 1000.0
            yield from parser.feed(piece)

        yield from parser.finish()

        yield StreamEvent(
            kind="done",
            payload={
                "reply": " ".join(parser.reply.split()).strip(),
                "thought": parser.thought.strip() or None,
                "tool_calls": parser.tool_calls,
                "visual_targets": parser.visual_targets,
                "first_token_ms": first_token_ms,
                "total_ms": (time.monotonic() - t_start) * 1000.0,
            },
        )

    def parse_hermes_output(self, raw: str) -> tuple[Optional[str], str, List[Dict[str, Any]], List[Dict[str, Any]]]:
        """Extracts thought, spoken text, tool calls, and visual targets."""
        # 1. Extract <think> or <|channel>thought
        thought_match = THINK_REGEX.search(raw)
        thought = None
        if thought_match:
            thought = (thought_match.group(1) or thought_match.group(2) or "").strip()
        clean_text = THINK_REGEX.sub("", raw)
        clean_text = CHANNEL_CLEAN_REGEX.sub("", clean_text)

        # 2. Extract <tool_call>
        tool_calls = []
        for tc_match in TOOL_CALL_REGEX.finditer(clean_text):
            tc_str = tc_match.group(1).strip()
            try:
                call_dict = json.loads(tc_str)
                tool_calls.append(call_dict)
            except Exception:
                pass
        clean_text = TOOL_CALL_REGEX.sub("", clean_text)

        # 3. Extract Clicky [POINT:] and [RECT:] tags
        visual_targets = []
        for pm in CLICKY_POINT_REGEX.finditer(clean_text):
            if pm.group(0).endswith(":none]"):
                visual_targets.append({"type": "none"})
            elif pm.group(1) and pm.group(2):
                visual_targets.append({
                    "type": "point",
                    "x": int(pm.group(1)),
                    "y": int(pm.group(2)),
                    "label": pm.group(3) or "",
                    "screen": int(pm.group(4)) if pm.group(4) else None,
                })
        clean_text = CLICKY_POINT_REGEX.sub("", clean_text)

        for rm in CLICKY_RECT_REGEX.finditer(clean_text):
            visual_targets.append({
                "type": "rect",
                "x": int(rm.group(1)),
                "y": int(rm.group(2)),
                "w": int(rm.group(3)),
                "h": int(rm.group(4)),
                "label": rm.group(5) or "",
            })
        clean_text = CLICKY_RECT_REGEX.sub("", clean_text)

        # Also map tool_calls to visual targets if appropriate
        for call in tool_calls:
            name = call.get("name")
            args = call.get("arguments", {})
            if name == "point_element" and "x" in args and "y" in args:
                visual_targets.append({
                    "type": "point",
                    "x": int(args["x"]),
                    "y": int(args["y"]),
                    "label": args.get("label", ""),
                })
            elif name == "highlight_region" and "x" in args and "w" in args:
                visual_targets.append({
                    "type": "rect",
                    "x": int(args["x"]),
                    "y": int(args["y"]),
                    "w": int(args["w"]),
                    "h": int(args["h"]),
                    "label": args.get("label", ""),
                })

        # Clean whitespace for spoken speech
        spoken = " ".join(clean_text.split()).strip()
        return thought, spoken, tool_calls, visual_targets

    def synthesize_speech(self, text: str) -> tuple[bytes, int]:
        if self.tts_router is None:
            self.warmup()
        reply_synth = self.tts_router.synthesize_reply(text)
        return reply_synth.audio, reply_synth.sample_rate

    def process_turn(
        self,
        audio_wav_path: Optional[str] = None,
        text_prompt: Optional[str] = None,
        image_path: Optional[str] = None,
    ) -> S2STurnResult:
        """Executes a full Speech-to-Speech turn."""
        t0 = time.monotonic()

        # Step 1: ASR Perception
        t_asr_start = time.monotonic()
        if audio_wav_path:
            input_text = self.transcribe_audio(audio_wav_path)
        elif text_prompt:
            input_text = text_prompt.strip()
        else:
            raise ValueError("Either audio_wav_path or text_prompt must be provided")
        t_asr_end = time.monotonic()
        asr_latency_ms = (t_asr_end - t_asr_start) * 1000.0

        # Step 2: Hermes Deliberation & Generation
        t_llm_start = time.monotonic()
        raw_output = self.generate_reply(input_text, image_path=image_path)
        thought, spoken_reply, tool_calls, visual_targets = self.parse_hermes_output(raw_output)
        t_llm_end = time.monotonic()
        llm_latency_ms = (t_llm_end - t_llm_start) * 1000.0

        # Step 3: Audio Synthesis
        t_tts_start = time.monotonic()
        audio_bytes, sample_rate = (b"", 24000)
        if spoken_reply:
            audio_bytes, sample_rate = self.synthesize_speech(spoken_reply)
        t_tts_end = time.monotonic()
        tts_latency_ms = (t_tts_end - t_tts_start) * 1000.0

        total_latency_ms = (time.monotonic() - t0) * 1000.0

        return S2STurnResult(
            input_text=input_text,
            thought=thought,
            spoken_reply=spoken_reply,
            tool_calls=tool_calls,
            visual_targets=visual_targets,
            audio_bytes=audio_bytes,
            sample_rate=sample_rate,
            asr_latency_ms=asr_latency_ms,
            llm_latency_ms=llm_latency_ms,
            tts_latency_ms=tts_latency_ms,
            total_latency_ms=total_latency_ms,
        )
