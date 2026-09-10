# Kokoro-82M TTS — measured, not re-derived (T-089)

`docs/TTS-BAKEOFF.md` picked Kokoro-82M and `docs/TTS-TRACK.md`/T-085 built the
seam (`server/tts/`) around it, but nothing had actually synthesized audio —
`mlx-audio` was not installed and no weights were fetched. This doc is the
measured follow-up: what happened when it was actually run, on this machine
(Apple M4, 16GB), via `mlx-audio==0.5.1` and model `prince-canuma/Kokoro-82M`.
No re-derivation of the bake-off's engine comparison — see that doc for why
Kokoro was picked over the alternatives.

## What was installed

Into `server/.venv` (all now pinned in `server/requirements.txt`):

- `mlx-audio==0.5.1` — already an _unpinned transitive_ dependency of
  `mlx-vlm==0.6.17` (already in `server/.venv`); pinned explicitly here so a
  future `mlx-vlm` bump can't silently change it out from under this seam —
  see requirements.txt's comment for why that class of bug matters (T-074).
- `misaki==0.7.4` — Kokoro's English G2P; not a declared `mlx-audio`
  dependency, imported lazily with a helpful `ImportError` if missing.
- `num2words==0.5.14`, `spacy==3.8.16`, `phonemizer==3.4.0` — misaki's own
  runtime deps, none declared as _its_ dependencies either. Found by running
  the actual import chain, not by reading misaki's docs.
- `en_core_web_sm==3.8.0` (spaCy's small English model, via spaCy's release
  URL, not the plain PyPI index) — misaki's G2P uses it for POS-tagging
  out-of-dictionary words.
- `pytest==9.1.1` — see "environment consolidation" below.
- **`espeak-ng` (Homebrew, not pip)** — a system binary/library, not a Python
  package. misaki's `EspeakFallback` needs it for out-of-dictionary English
  words (plain words, not exotic ones: "Kokoro" itself isn't in misaki's
  built-in dictionary). Without it, `EspeakFallback` silently disables itself
  ("OOD words will be skipped") and any OOD word's `phonemes` stays `None`,
  which then crashes `misaki/en.py` with a bare `TypeError` — not a helpful
  error. Installed via `brew install espeak-ng`; `server/setup.sh` now checks
  for it and installs it if missing.

Model weights: Kokoro-82M's q8 safetensors (~86MB, confirmed: 56 files),
auto-downloaded by `mlx_audio.tts.utils.load_model()` to the standard HF
cache (`~/.cache/huggingface`) on first call, same as `mlx-vlm` already does
for this repo's ASR backends. Not committed; not copied anywhere in-repo.

## Environment consolidation

Installing `pytest` into `server/.venv` had zero dependency conflicts with
`mlx-vlm`/`mlx-audio`/anything else already there. `server/.venv` is now the
one complete environment: `python -m pytest server/tts/tests -q` and
`python -m unittest server.tts.tests.test_segmenter server.tts.tests.test_router`
both pass (15 tests) from it. The `torch-mps` conda env (had `pytest` but not
`indic_transliteration`) is no longer needed for this package's tests.

## The two UNVERIFIED assumptions in `kokoro_mlx.py` — resolved

See the file's own module docstring for the full detail; summary:

1. **Import path** (`from mlx_audio.tts.utils import load_model`) — **correct
   as written.** It returns an `mlx.nn.Module`, not a "pipeline" (the
   adapter's `self._pipeline` name is misleading, not wrong — left as-is).
2. **Result-object shape** — **wrong as written, now fixed.**
   `Model.generate(...)` returns a _generator_ of `GenerationResult` objects
   (one per text chunk), not a single result with a `.audio` attribute. The
   original code called `getattr(result, "audio", None)` on the generator
   itself, which always silently returned `None` — every call would have
   "succeeded" with no audio. Fixed by consuming the generator and
   concatenating each chunk's audio into one PCM buffer.
   `GenerationResult`'s actual fields have no `word_timings` or `tokens` —
   confirmed by inspecting the dataclass, not guessed — so
   `_extract_word_timings` **always** degrades to
   `timings_are_estimated=True` today. That degrade path itself was already
   correct in T-085's code; it just never had real data to have a chance
   against, and now that's confirmed rather than assumed.

Also found and fixed, not previously known:

3. **`lang_code` is not inferred from `voice`.** `generate()` defaults
   `lang_code="a"` (American English) regardless of voice. Passing a British
   voice (`bm_george`) without `lang_code="b"` runs American-accent G2P
   against a British voice model — silently wrong, not silently broken.
   Fixed: `speak()` now derives `lang_code` from the voice's first letter,
   matching `read-aloud`'s shipped `kokoro.js` adapter's documented
   `voice.at(0)` rule for the same model family (see that file's own comment
   at the top for the citation).

## Real synthesis: what actually happened

Two runs verified end to end, WAVs written to a scratch dir (not committed):

- **Plain English**: "Hello, this is a test of Kokoro text to speech
  synthesis running fully on device." — synthesized successfully via
  `KokoroMLXAdapter.speak(text, "en")` directly.
- **Mixed-script span routing**: "Kya tum कल office aa rahe ho? See you
  there, take care!" — through `TTSRouter.synthesize_reply()` (segmenter +
  router, the actual production call path). Note: romanized Hindi ("Kya
  tum...") stays language `"en"` by the segmenter's own documented design
  (script detection, not language-ID within Latin script — see
  `segmenter.py`'s docstring) — only the Devanagari word `कल` triggers a
  language switch. Result: 3 spans — English before, Hindi (`कल`, 3 chars)
  correctly routed to `UnimplementedSink` and reported as a clean, non-fatal
  failure ("3 chars silently dropped, not mis-spoken"), English after.
  `ReplySynthesis.success=True` overall (partial speech, not silence) — the
  router's contract held exactly as designed.

### Measured numbers

Apple M4, 16GB, `mlx-audio==0.5.1`, voice `bm_george`, 24kHz mono 16-bit PCM.
Sandbox note: MLX needs real Metal access (`[metal::load_device] No Metal
device available` under the default sandbox) — all synthesis measured with
`dangerouslyDisableSandbox: true`.

| Metric                                                                                                          | Value                                                                                                                                              |
| --------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| Model load (`load_model(...)`, weights already cached)                                                          | ~0.4–0.5s                                                                                                                                          |
| **Cold** call (first synthesis on a fresh process — pays MLX's one-time graph compile for this voice/lang_code) | ~1.3s for 6.4s of audio → **RTF ≈ 0.20**                                                                                                           |
| **Warm** call (steady state, same process, same voice/lang_code)                                                | ~0.23s for 6.4s of audio → **RTF ≈ 0.036**                                                                                                         |
| Peak RSS, this process (model + spaCy + misaki + transformers imports, one synthesis)                           | ~625–635MB                                                                                                                                         |
| Word timings                                                                                                    | **Estimated** (`timings_are_estimated=True`), evenly divided by word count — never real per-word timing, confirmed above; never fabricated as real |

`docs/TTS-BAKEOFF.md`'s "0.17 RTF reported on M5 Pro via Core ML" —
**different backend (Core ML) and different hardware, not independently
reproduced here** — but the cold-call MLX number measured here (RTF ≈ 0.20)
lands in the same ballpark, and the warm-call number (RTF ≈ 0.036, ~28×
real-time) is well inside it. Both regimes are comfortably real-time-safe
(<1.0). One anomalous run during initial testing (before the venv was
rebuilt cleanly) showed RTF ≈ 1.8 on the very first call of a freshly
reinstalled environment — not reproduced on two subsequent clean runs, so
treated as a one-time cold-disk-cache effect (first `mmap` of the
safetensors weights, or first-ever Metal shader compile on that specific
process) rather than a steady-state number. **Practical implication:** a
real integration should fire one throwaway warm-up `speak()` call at
`load()` time so the user's _first real_ utterance gets the warm number, not
the cold one.

Peak RSS here (~630MB) is a real but small addition against this project's
16GB M4 budget (Gemma 6.3GB + ASR 5.18GB = 11.5GB already committed);
running Kokoro warm inside the same long-lived process keeps this project
around ~12.1GB of 16GB — workable, but worth remembering the memory budget
is not comfortably loose.
