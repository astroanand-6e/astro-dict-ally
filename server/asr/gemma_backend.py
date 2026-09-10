import os
import time
import wave

from .base import ASRAdapter, TranscriptionResult

PROMPT = (
    "You are a dictation transcription engine. Transcribe ONLY the words actually spoken in the "
    "audio, exactly as spoken. Do NOT translate. Do NOT add, continue, complete, or guess words "
    "beyond what is heard. ALWAYS write in the Roman (English) alphabet only -- never Devanagari, "
    "Gujarati, or any other script. Keep English words as English; write Hindi/Gujarati words "
    "phonetically in Roman letters the way people casually text (Hinglish/Gujlish), keeping common "
    "English loanwords in English. Preserve each word's original language and meaning; only the "
    "script is Roman. Maintain normal English punctuation and capitalization. Output only the "
    "transcription, nothing else."
)


def _wav_duration_ms(wav_path: str) -> float:
    with wave.open(wav_path, "rb") as wf:
        return wf.getnframes() / wf.getframerate() * 1000


def _top_k_logprobs(mx, logprobs, k: int):
    """Top-k of a full-vocab log-probability vector -> [[token_id, logprob], ...]
    sorted by logprob descending. Keeps the soft label compact (the full ~262k
    vocab is mostly near-zero mass)."""
    lp = logprobs.reshape(-1)  # squeeze any leading batch dim
    k = min(k, lp.shape[0])
    idx = mx.argpartition(-lp, k - 1)[:k]
    vals = lp[idx]
    order = mx.argsort(-vals)
    idx = idx[order].tolist()
    vals = vals[order].tolist()
    return [[int(i), round(float(v), 4)] for i, v in zip(idx, vals)]


class GemmaUnifiedAdapter(ASRAdapter):
    """Full Gemma 4 unified model (encoder+decoder), bf16 full precision.

    Shared by the E2B/E4B submodels — same architecture family (mlx-vlm) already
    proven working for Gemma 4 12B in wispr_gemma.py. Distinct from the
    decoder-less audio-encoder-only extraction explored in Track B research.
    """

    name = "gemma-4-unified"

    def __init__(self, model_repo: str, capture_logprobs: bool = False, top_k: int = 20,
                 max_tokens: int = 0):
        self.model_repo = model_repo
        self._model = None
        self._processor = None
        self._formatted_prompt = None
        # Phase 0: when on, transcribe() collects per-token top-k logprobs into
        # result.extra["tokens"] for the distillation-seed dataset.
        self.capture_logprobs = capture_logprobs
        self.top_k = top_k
        # Cap generation length. 0 = mlx-vlm default (2048). A small cap bounds
        # runaway repetition loops from a broken/over-quantized decoder — a short
        # dictation clip is well under ~200 tokens, so this never truncates a
        # legitimate transcript.
        self.max_tokens = max_tokens

    def _gen_kwargs(self) -> dict:
        return {"max_tokens": self.max_tokens} if self.max_tokens else {}

    def load(self) -> None:
        from mlx_vlm import generate, load, stream_generate
        from mlx_vlm.prompt_utils import apply_chat_template

        self._generate = generate
        self._stream_generate = stream_generate
        self._model, self._processor = load(self.model_repo)
        self._formatted_prompt = apply_chat_template(
            self._processor, self._model.config, PROMPT, num_images=0, num_audios=1
        )

        # Warm up so the first real call isn't slow.
        import tempfile

        import numpy as np

        with tempfile.NamedTemporaryFile(suffix=".wav") as f:
            with wave.open(f.name, "w") as wf:
                wf.setnchannels(1)
                wf.setsampwidth(2)
                wf.setframerate(16000)
                wf.writeframes(np.zeros(16000, dtype=np.int16).tobytes())
            self._generate(self._model, self._processor, self._formatted_prompt, audio=[f.name], verbose=False)

    def transcribe(self, wav_path: str) -> TranscriptionResult:
        if self._model is None:
            self.load()
        if self.capture_logprobs:
            return self._transcribe_capturing(wav_path)
        start = time.monotonic()
        try:
            result = self._generate(
                self._model, self._processor, self._formatted_prompt, audio=[wav_path], verbose=False,
                **self._gen_kwargs(),
            )
            latency_ms = (time.monotonic() - start) * 1000
            duration_ms = _wav_duration_ms(wav_path)
            return TranscriptionResult(
                success=True,
                transcript=result.text.strip(),
                provider=self.name,
                latency_ms=latency_ms,
                audio_duration_ms=duration_ms,
                rtfx=duration_ms / latency_ms if latency_ms else 0.0,
            )
        except Exception as e:
            return TranscriptionResult(success=False, provider=self.name, error=str(e))

    def _transcribe_capturing(self, wav_path: str) -> TranscriptionResult:
        """Same transcription, but via stream_generate so we can record each
        generated token's top-k logprobs (Phase 0 soft-label seed). Slower than
        the plain generate() path — only used when capture is enabled."""
        import mlx.core as mx

        tokenizer = getattr(self._processor, "tokenizer", self._processor)
        start = time.monotonic()
        try:
            text_parts = []
            tokens = []
            for gr in self._stream_generate(
                self._model, self._processor, self._formatted_prompt, audio=[wav_path], verbose=False,
                **self._gen_kwargs(),
            ):
                if gr.text:
                    text_parts.append(gr.text)
                if gr.token is None or gr.logprobs is None:
                    continue
                topk = _top_k_logprobs(mx, gr.logprobs, self.top_k)
                tokens.append(
                    {
                        "id": int(gr.token),
                        "piece": tokenizer.decode([gr.token]),
                        "topk": topk,
                    }
                )
            latency_ms = (time.monotonic() - start) * 1000
            duration_ms = _wav_duration_ms(wav_path)
            return TranscriptionResult(
                success=True,
                transcript="".join(text_parts).strip(),
                provider=self.name,
                latency_ms=latency_ms,
                audio_duration_ms=duration_ms,
                rtfx=duration_ms / latency_ms if latency_ms else 0.0,
                extra={"tokens": tokens, "top_k": self.top_k},
            )
        except Exception as e:
            return TranscriptionResult(success=False, provider=self.name, error=str(e))


class GemmaE2BAdapter(GemmaUnifiedAdapter):
    name = "gemma-4-e2b-it-bf16"

    def __init__(self, model_repo: str = "mlx-community/gemma-4-e2b-it-bf16", **kwargs):
        super().__init__(model_repo, **kwargs)


class GemmaE4BAdapter(GemmaUnifiedAdapter):
    name = "gemma-4-e4b-it-bf16"

    def __init__(self, model_repo: str = "mlx-community/gemma-4-e4b-it-bf16", **kwargs):
        super().__init__(model_repo, **kwargs)


def _local_quant_path(rel: str) -> str:
    """Absolute path to a locally-produced model dir, resolved from this
    package's location so it works regardless of cwd (repo root is three levels
    up from wispr/asr/gemma_backend.py)."""
    import os

    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    return os.path.join(root, rel)


class GemmaE4B4bitAdapter(GemmaUnifiedAdapter):
    """E4B with the decoder quantized to 4-bit (audio encoder kept bf16), from
    research/decoder-quant. ~4.8GB, ~2x faster than bf16 at par WER (3.76% vs
    3.59% on LibriSpeech) — the default for personal dictation. See
    research/decoder-quant/RESULTS.md."""

    name = "gemma-4-e4b-dec4bit"

    #: Published copy of this exact quantization. Used when the model has not
    #: been built locally, so a fresh machine needs no quantization step — it
    #: just downloads. Override with WISPR_CODESWITCH_REPO.
    HF_REPO = "astroanand/astro-code-switch-0.5_7.9B"

    def __init__(self, model_repo: str = None, **kwargs):
        # Shipped installs have no local build, so the default resolves to the
        # published weights and `load()` downloads them. Set
        # ASTRO_CODESWITCH_LOCAL_DIR to point at a locally quantized copy and
        # skip the download entirely.
        local = os.environ.get("ASTRO_CODESWITCH_LOCAL_DIR", "").strip()
        super().__init__(model_repo or local or self.HF_REPO, **kwargs)

    def load(self) -> None:
        import os

        if not os.path.isdir(self.model_repo):
            # Not a local directory — treat it as a Hub repo id and fetch it.
            # huggingface_hub caches, so this is a one-time ~4.8 GB download
            # and a no-op on every later start.
            repo = os.environ.get("WISPR_CODESWITCH_REPO", self.model_repo or self.HF_REPO)
            try:
                from huggingface_hub import snapshot_download

                print(f"[wispr] 4-bit model not found locally; downloading {repo} …")
                self.model_repo = snapshot_download(repo)
            except Exception as exc:
                raise RuntimeError(
                    f"4-bit model not found at {self.model_repo}, and downloading "
                    f"{repo} failed: {exc}\n"
                    f"Build it locally instead:\n"
                    f"  conda run -n wispr python research/decoder-quant/02_quantize.py --bits 4\n"
                    f"or run `wispr --backend gemma-e4b` to use the bf16 model."
                ) from exc
        super().load()


class AstroGemmaAdapter(GemmaE4B4bitAdapter):
    """Fine-tuned Astro Gemma-4 model configuration.

    Trained with MLX LoRA specifically addressing code-switching orthography,
    eliminating cross-script flips and achieving 100% policy purity on Tier A corpus.
    """

    name = "astro"

    def __init__(self, model_repo: str = None, **kwargs):
        super().__init__(model_repo, **kwargs)



def _ensure_video_processor_config(model_repo: str) -> None:
    """Some gemma4_unified snapshots (e.g. the 12B family) ship without a
    video_preprocessor_config.json, which AutoProcessor requires even though
    this adapter never uses video input. Write the default config into the
    cached snapshot once so loading succeeds without needing torch."""
    import json
    import os

    if os.path.isdir(model_repo):
        model_path = model_repo
    else:
        from huggingface_hub import snapshot_download

        model_path = snapshot_download(model_repo)
    config_path = os.path.join(model_path, "video_preprocessor_config.json")
    if os.path.exists(config_path):
        return

    default_config = {
        "do_convert_rgb": True,
        "do_normalize": True,
        "do_rescale": True,
        "do_resize": True,
        "do_sample_frames": True,
        "image_mean": [0.0, 0.0, 0.0],
        "image_std": [1.0, 1.0, 1.0],
        "max_soft_tokens": 70,
        "num_frames": 32,
        "patch_size": 16,
        "pooling_kernel_size": 3,
        "resample": 3,
        "rescale_factor": 0.00392156862745098,
        "return_metadata": False,
        "video_processor_type": "Gemma4UnifiedVideoProcessor",
    }
    with open(config_path, "w", encoding="utf-8") as f:
        json.dump(default_config, f, indent=2)


class Gemma12BAdapter(GemmaUnifiedAdapter):
    """Gemma 4 12B ('gemma4_unified' arch) — needs the video-processor-config
    patch that the smaller E2B/E4B ('gemma4') checkpoints already ship with."""

    name = "gemma-4-12B-it-8bit"

    def __init__(self, model_repo: str = "mlx-community/gemma-4-12B-it-8bit", **kwargs):
        super().__init__(model_repo, **kwargs)

    def load(self) -> None:
        _ensure_video_processor_config(self.model_repo)
        super().load()


class Gemma12BAeonAdapter(GemmaUnifiedAdapter):
    """Gemma 4 12B AEON-7 Abliterated MLXFP4 model configuration.

    48-layer multimodal unified model with MXFP4 quantized decoder. Loads directly
    from local HuggingFace cache:
    ~/.cache/huggingface/hub/models--AEON-7--Gemma-4-12B-it-AEON-Abliterated-MLXFP4
    Optimized for code-switching ASR without cross-script hallucinations.
    """

    name = "gemma-12b-aeon"
    DEFAULT_HUB_ID = "AEON-7/Gemma-4-12B-it-AEON-Abliterated-MLXFP4"

    def __init__(self, model_repo: str = None, **kwargs):
        if model_repo is None:
            local_snap_dir = os.path.expanduser(
                "~/.cache/huggingface/hub/models--AEON-7--Gemma-4-12B-it-AEON-Abliterated-MLXFP4/snapshots"
            )
            if os.path.isdir(local_snap_dir):
                snaps = [
                    os.path.join(local_snap_dir, s)
                    for s in os.listdir(local_snap_dir)
                    if not s.startswith(".") and os.path.isdir(os.path.join(local_snap_dir, s))
                ]
                if snaps:
                    model_repo = sorted(snaps)[-1]
            if model_repo is None:
                model_repo = self.DEFAULT_HUB_ID
        super().__init__(model_repo, **kwargs)

    def load(self) -> None:
        _ensure_video_processor_config(self.model_repo)
        super().load()

