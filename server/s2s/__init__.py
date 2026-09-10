"""Speech-to-Speech (S2S) Module for Astro.
Integrates on-device Gemma 12B Code-Switching ASR, Hermes Agent Brain,
and Local TTS (Kokoro MLX & Chatterbox).
"""

from .pipeline import SpeechToSpeechPipeline, S2STurnResult

__all__ = ["SpeechToSpeechPipeline", "S2STurnResult"]
