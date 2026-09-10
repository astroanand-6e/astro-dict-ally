#!/usr/bin/env python3
"""Astro MVP Speech-to-Speech Runner.

Demonstrates the complete end-to-end loop:
- Gemma 12B AEON-7 Code-Switching ASR
- Hermes Agent Deliberation (<think>) & Action (<tool_call>)
- Local Speech Synthesis (Kokoro MLX / Chatterbox)
- Audio Playback on macOS

Usage:
    # Single text turn test:
    ./server/.venv/bin/python -m server.s2s.run_mvp --prompt "Bhai Safari open karo aur YouTube search karo"

    # Audio input turn test:
    ./server/.venv/bin/python -m server.s2s.run_mvp --audio path/to/sample.wav

    # Interactive mode:
    ./server/.venv/bin/python -m server.s2s.run_mvp --interactive
"""

import argparse
import os
import subprocess
import sys
import tempfile
import wave

if hasattr(sys.stdout, "reconfigure"):
    sys.stdout.reconfigure(line_buffering=True)

from server.s2s.pipeline import SpeechToSpeechPipeline


def play_audio(audio_bytes: bytes, sample_rate: int = 24000) -> None:
    """Plays 16-bit PCM audio via macOS afplay."""
    if not audio_bytes:
        return
    with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as f:
        wav_path = f.name
        with wave.open(wav_path, "wb") as wf:
            wf.setnchannels(1)
            wf.setsampwidth(2)
            wf.setframerate(sample_rate)
            wf.writeframes(audio_bytes)

    try:
        if sys.platform == "darwin":
            subprocess.run(["afplay", wav_path], check=True)
    except Exception as e:
        print(f"[Audio Playback Error]: {e}")
    finally:
        if os.path.exists(wav_path):
            os.remove(wav_path)


def main():
    parser = argparse.ArgumentParser(description="Astro MVP Speech-to-Speech Loop")
    parser.add_argument("--prompt", type=str, help="Text input for quick testing (e.g. Hinglish query)")
    parser.add_argument("--audio", type=str, help="Path to input .wav audio for ASR transcription")
    parser.add_argument("--image", type=str, help="Optional screenshot image for visual grounding")
    parser.add_argument("--interactive", action="store_true", help="Run interactive console loop")
    parser.add_argument("--no-play", action="store_true", help="Skip audio playback")
    parser.add_argument("--tts-engine", type=str, default="kokoro", choices=["kokoro", "chatterbox"])
    parser.add_argument("--no-hindi-voice", action="store_true", help="Disable experimental Hindi voice")
    args = parser.parse_args()

    print("=" * 60)
    print(" 🚀 ASTRO MVP SPEECH-TO-SPEECH HARNESS (Gemma 12B + Kokoro/Chatterbox)")
    print("=" * 60)

    pipeline = SpeechToSpeechPipeline(
        asr_backend="astro",
        tts_engine=args.tts_engine,
        allow_hindi_voices=not args.no_hindi_voice,
    )
    pipeline.warmup()

    def run_one(prompt_text=None, audio_file=None):
        print("\n" + "-" * 50)
        res = pipeline.process_turn(
            audio_wav_path=audio_file,
            text_prompt=prompt_text,
            image_path=args.image,
        )

        print(f"🎤 [User Input]:     {res.input_text}")
        if res.thought:
            print(f"🧠 [Hermes <think>]: {res.thought}")
        if res.tool_calls:
            print(f"🛠️  [Tool Calls]:     {res.tool_calls}")
        if res.visual_targets:
            print(f"🎯 [Visual Targets]: {res.visual_targets}")
        print(f"🗣️  [Spoken Output]:  {res.spoken_reply}")
        print(
            f"⚡ [Latencies]:       ASR: {res.asr_latency_ms:.0f}ms | "
            f"LLM: {res.llm_latency_ms:.0f}ms | TTS: {res.tts_latency_ms:.0f}ms | "
            f"Total: {res.total_latency_ms:.0f}ms"
        )

        if res.audio_bytes and not args.no_play:
            print(f"🔊 Playing {len(res.audio_bytes)} bytes audio at {res.sample_rate}Hz...")
            play_audio(res.audio_bytes, res.sample_rate)

    if args.prompt:
        run_one(prompt_text=args.prompt)
    elif args.audio:
        run_one(audio_file=args.audio)
    elif args.interactive:
        print("\nEntering interactive mode. Type your query (or 'exit' to quit):")
        while True:
            try:
                line = input("\n[Astro User] > ").strip()
                if not line:
                    continue
                if line.lower() in ("exit", "quit", "q"):
                    break
                run_one(prompt_text=line)
            except (KeyboardInterrupt, EOFError):
                break
    else:
        # Default demo turn in Hinglish
        demo = "Bhai Safari open karke YouTube search karo"
        print(f"\nNo arguments provided. Running default Hinglish code-switching demo:\n\"{demo}\"")
        run_one(prompt_text=demo)


if __name__ == "__main__":
    main()
