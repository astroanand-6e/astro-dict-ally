"""Backend lookup for the VLM server.

Sibling of `server/asr/registry.py`, same shape and same reasoning: imported
lazily so selecting a backend never costs the import time (or the
dependencies — `mlx_vlm`, `transformers`) of any backend that wasn't chosen.
Only one backend exists today (T-057's LFM2.5-VL-3B), but the indirection
costs nothing and keeps `serve_http.py` symmetric with the ASR server.
"""

from importlib import import_module

from .base import VLMAdapter

BACKENDS = {
    "astro": (".gemma_backend", "Gemma4_12BUnifiedAdapter"),
    "astro-gemma": (".gemma_backend", "Gemma4_12BUnifiedAdapter"),
    "lfm2.5-vl-3b": (".lfm_backend", "Lfm25VL3BAdapter"),
    "gemma-4-12b-unified": (".gemma_backend", "Gemma4_12BUnifiedAdapter"),
}


def make_adapter(backend: str, **kwargs) -> VLMAdapter:
    try:
        module_name, class_name = BACKENDS[backend]
    except KeyError:
        known = ", ".join(sorted(BACKENDS))
        raise SystemExit(f"Unknown backend {backend!r}. Available: {known}") from None
    module = import_module(module_name, package=__package__)
    return getattr(module, class_name)(**kwargs)
