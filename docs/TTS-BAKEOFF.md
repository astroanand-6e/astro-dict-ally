# TTS bake-off: quality × efficiency re-check on `TTS-TRACK.md`'s Chatterbox pick

Scope: T-052. `docs/TTS-TRACK.md` (T-040, merged) picked Chatterbox
Multilingual + a community Indic LoRA + segment-and-concatenate, gated on a
3-part spike that has not run. This doc does not re-derive that track and
does not re-litigate its central finding — **no engine anywhere does native
mid-utterance code-switching**; every one resolves language per-call, so
segment-and-concatenate is required regardless of which engine wins this
comparison. What this doc adds: a second pass over the same field, narrowed
to two axes the human asked about explicitly — **quality** and
**efficiency** — with efficiency now under real pressure because Gemma 4
12B (6.3GB, per `HANDOFF.md`/T-051) and ASR (5.18GB) already occupy **11.5GB
of a 16GB M4** before TTS is even loaded.

**Hard constraint respected:** no cloud TTS is proposed or benchmarked
anywhere below. All candidates are on-device only.

**Boundaries respected:** research only. No model downloaded, no audio
synthesized, no benchmark run here — every number below is either cited to
a source or explicitly marked unverified.

---

## Comparison table

RTF = real-time factor (synthesis time ÷ audio duration; <1.0 is faster than
real-time). TTFA = time-to-first-audio, the latency that matters for a
speaking assistant (not total synthesis time for the whole utterance).
"Resident" is what the model costs while loaded and generating, not its
on-disk size — this is the number that competes with Gemma/ASR for the
remaining ~4.5GB.

| Engine                                                                                        | License                                                                                         | Params / on-disk (quantized)                                                                                                                        | RTF on Apple Silicon                                                                                                                                                                                      | TTFA                                                                                                                                                                                                                      | Hindi                                                                                                                                                                                                                                                                                                                                                                      | Gujarati                                                                                                                                                                            | Voice cloning                                                                                                  | MLX / Core ML path                                                                                                                                                                          | Resident memory                                                                                                                                                                                                                                                                                          | Quality evidence                                                                                                                                                                                                                                                                                    |
| --------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Chatterbox Multilingual** (T-040's pick)                                                    | MIT                                                                                             | 0.5B / ~3GB fp32 base                                                                                                                               | Reported ~2–3× faster on MLX GPU vs CPU-only on the same box; one benchmark claims RTF 0.0014, which is implausibly fast for an autoregressive 0.5B model and is **not trusted** here — flagged, not used | High — autoregressive (diffusion/flow-based T3 decoder), same class as `read-aloud`'s own `chatterbox-nano` entry, which the registry itself rates `ttfa: "high"` with the note "slower to start than Kokoro"             | ✅ (1 of 23 base languages)                                                                                                                                                                                                                                                                                                                                                | ❌ base; ✅ only via unverified third-party LoRA (unchanged from T-040)                                                                                                             | ✅ zero-shot, cross-language                                                                                   | Unofficial only: `Jimmi42/chatterbox-tts-apple-silicon-code` (single-contributor MLX port on Hugging Face) and an MLX-Audio community listing. No official Resemble AI Apple Silicon build. | ~0.8GB reported for the community MLX fp16 port — **but** an open upstream bug, [`resemble-ai/chatterbox` issue #218](https://github.com/resemble-ai/chatterbox/issues/218), reports a memory leak of ~222–800MB accumulating **per generation** on Apple Silicon, unbounded over a long-running process | Third-party aggregator sites cite ~4.0 MOS for Chatterbox and ~3.91 NMOS for "Chatterbox-Flash" vs. ElevenLabs v3; no primary Resemble AI MOS paper found — treat as **unverified marketing-adjacent**, not a cited eval                                                                            |
| **Kokoro-82M**                                                                                | Apache-2.0                                                                                      | 82M / 86MB at q8 (confirmed: this repo's own `~/Github_project_portfolio/read-aloud/src/engines/registry.js`, which already ships it in production) | 0.17 RTF reported on M5 Pro via Core ML; separate reports of 0.1–0.2× real-time (i.e. ~5–10× faster than playback) on M-series via MPS                                                                    | Low — non-autoregressive, streams audio as it generates (`read-aloud` registry rates it `ttfa: "low"`)                                                                                                                    | **Correction to `TTS-TRACK.md`:** Kokoro v1.0 does have Hindi voices (`hf_alpha`, `hf_beta`, `hm_omega`, `hm_psi`), confirmed on `hexgrad/Kokoro-82M`'s own `VOICES.md`. T-040's "❌ not in language list" was accurate for the version it checked but is now stale. Hindi _voice quality_ is unverified — no MOS or native-speaker review found for these specific voices | ❌ still no Gujarati voice in the 9-language set (en/ja/zh/es/fr/it/pt/hi)                                                                                                          | ❌ still fixed voice bank, no cloning (unchanged from T-040, confirmed again here)                             | ✅ multiple: `mlx-audio` (Blaizzy), `kokoro-mlx` (gabrimatic), `kokoro-coreml` (mattmireles) — more independent ports than any other candidate here                                         | Smallest of any candidate by a wide margin — well under 500MB resident is a safe estimate for an 82M-parameter q8 model, though no published resident-RAM number found (only disk size and RTF)                                                                                                          | Third-party aggregator (Trelis Research, via a blog summary) cites "4.5 MOS, 17% CER" as the best of a multi-model test; another aggregator puts it at 3.9. Spread between sources is wide enough that neither number should be treated as authoritative without the primary Trelis writeup in hand |
| **Supertonic 3** (new candidate — already in `read-aloud`'s registry, not evaluated in T-040) | Weights: OpenRAIL-M (use restrictions — no harm/impersonation, attribution required); code: MIT | ~99M / 404MB fp32 in `read-aloud`'s config (int8-quantized variants exist per Supertone's own repo, size not independently confirmed here)          | Not found in an Apple-Silicon-specific published number; Supertone's own materials pitch it as CPU-fast, ONNX Runtime, no GPU required                                                                    | Medium (`read-aloud` registry: `ttfa: "medium"`, non-streaming)                                                                                                                                                           | ✅ Hindi is one of its 31 languages (both `read-aloud`'s registry and Supertone's own model card list `hi`)                                                                                                                                                                                                                                                                | **Not confirmed** — not seen in the language list surfaced by either source; would need the full 31-language list checked directly against Supertone's card before ruling in or out | Not evaluated here — not a stated feature in either source consulted                                           | Not found — ONNX Runtime CPU path only in every source seen; no MLX/Core ML port located                                                                                                    | Should be small given ~99M params and CPU-only design, but no published resident-RAM figure found                                                                                                                                                                                                        | No MOS or paper found in this pass — `read-aloud`'s own note ("31 languages and strong text normalization") is a feature claim, not a quality score                                                                                                                                                 |
| **Chatterbox + Indic LoRA** (T-040's pick, unchanged)                                         | Base MIT; adapter license unaudited                                                             | Same as base Chatterbox + adapter weights (small, LoRA-scale)                                                                                       | Same caveats as base Chatterbox above — inherits its RTF/leak profile                                                                                                                                     | Same as base Chatterbox                                                                                                                                                                                                   | ✅ inherited                                                                                                                                                                                                                                                                                                                                                               | ✅ via adapter (unverified quality, per T-040)                                                                                                                                      | ✅ inherited                                                                                                   | Same unofficial MLX port applies if adapter weights are compatible — not verified here                                                                                                      | Same as base Chatterbox, plus the leak risk described above; adapter itself adds negligible resident cost                                                                                                                                                                                                | No independent MOS for the adapter; T-040 already flagged this as the one open quality risk                                                                                                                                                                                                         |
| **XTTS-v2 (Coqui)**                                                                           | Code MIT; pretrained weights CC-BY-NC (non-commercial — unchanged blocker from T-040)           | ~460M / multi-GB                                                                                                                                    | 0.34 RTF reported on an M5 Max (aggregator source, `contracollective.com`)                                                                                                                                | High — GPT-based autoregressive, plus Coqui has an [open bug](https://github.com/coqui-ai/TTS/issues/3649) for MPS-device support on Apple Silicon, meaning even the RTF number above may not reflect a stable Metal path | ✅ native                                                                                                                                                                                                                                                                                                                                                                  | ❌ still not in the 17-language list (unchanged from T-040)                                                                                                                         | ✅ zero-shot, cross-language                                                                                   | Unofficial community reports only; no MLX build found; a live MPS bug undercuts confidence in any Apple Silicon path                                                                        | ~4.5GB reported resident on an M5 Max (aggregator source) — **this alone exceeds the ~4.5GB of headroom left after Gemma 4 12B + ASR**, before accounting for the OS and the app itself                                                                                                                  | Aggregator sources cite ~4.0–4.1 MOS; no primary paper found in this pass                                                                                                                                                                                                                           |
| **IndicF5 (AI4Bharat)**                                                                       | Base MIT                                                                                        | Not re-derived — unchanged from T-040                                                                                                               | 5.56 RTF on MPS, per AI4Bharat's own published benchmark (already cited in T-040) — i.e. **5.6× slower than real-time**, disqualifying on the efficiency axis by itself                                   | Very high — RTF alone means several seconds of dead air before any audio, let alone the first token                                                                                                                       | ✅ native                                                                                                                                                                                                                                                                                                                                                                  | ✅ native                                                                                                                                                                           | ✅ (needs 3 inputs: reference clip + its transcript + target text — more integration friction than the others) | None found                                                                                                                                                                                  | Not published (no CPU/ANE number exists per T-040); given the RTF, likely GPU/MPS-bound and heavy                                                                                                                                                                                                        | No MOS found; T-040 already noted this gap                                                                                                                                                                                                                                                          |
| **Piper**                                                                                     | MIT                                                                                             | Tiny (per-voice ONNX, tens of MB)                                                                                                                   | Real-time on a Raspberry Pi 5 with no GPU; "roughly an order of magnitude faster than real time" on a modern desktop CPU (Piper's own claims, not independently re-verified here)                         | Low — streaming, non-autoregressive                                                                                                                                                                                       | ❌ not in Piper's mainline voice list found in this pass                                                                                                                                                                                                                                                                                                                   | ❌ same                                                                                                                                                                             | ❌ no cloning — fixed per-voice models, same architecture class as Kokoro                                      | Native ONNX, runs anywhere including ARM/RPi; no dedicated MLX/Core ML port needed given how cheap it already is on CPU                                                                     | Smallest of any candidate here by disk size; resident cost negligible                                                                                                                                                                                                                                    | No MOS found; Piper's own positioning is "good enough for accessibility," not SOTA quality — included as an efficiency reference point only, not language-viable for this product                                                                                                                   |
| **Sesame CSM**                                                                                | Not re-verified (out of scope this pass — see below)                                            | —                                                                                                                                                   | —                                                                                                                                                                                                         | —                                                                                                                                                                                                                         | ❌ English only, per every source checked in this pass                                                                                                                                                                                                                                                                                                                     | ❌                                                                                                                                                                                  | ✅ (its main draw)                                                                                             | ✅ listed as supported in `mlx-audio`'s model table                                                                                                                                         | Not found                                                                                                                                                                                                                                                                                                | One aggregator source calls CSM's non-verbal tokenization "the clear winner" but says its actual voice-cloning/audio quality "doesn't quite meet the standard set by F5" — a mixed, not flattering, secondary claim                                                                                 |
| **F5-TTS (base)**                                                                             | Unverified license in this pass (community forks vary)                                          | —                                                                                                                                                   | —                                                                                                                                                                                                         | —                                                                                                                                                                                                                         | ❌ base English/Chinese only (Hindi/Gujarati only via the IndicF5 fork, already covered above)                                                                                                                                                                                                                                                                             | ❌ base                                                                                                                                                                             | ✅ zero-shot                                                                                                   | Present in some MLX-Audio-adjacent projects; not confirmed as a first-class MLX-Audio model in this pass                                                                                    | Not found                                                                                                                                                                                                                                                                                                | One aggregator cites 4.1 MOS; no primary paper found                                                                                                                                                                                                                                                |

---

## What changed vs. what's unchanged from `TTS-TRACK.md`

**Unchanged:** the core finding that no engine does native mid-utterance
code-switching, and that segment-and-concatenate with a reused cloned-voice
reference is the only path anyone actually offers today. Chatterbox
Multilingual remains the only engine in this list that has native Hindi,
voice cloning, an MIT base license, and a (third-party, unverified) path to
Gujarati via the LoRA. Kokoro, Supertonic, Piper, XTTS-v2, Sesame CSM, and
base F5-TTS are all disqualified on the same axis T-040 already used —
missing Gujarati, missing English, or missing cloning — so on a strict
"does it cover the actual product requirement" basis, nothing here
_replaces_ Chatterbox + Indic LoRA as the only complete candidate.

**New on the efficiency axis, and the reason this doc doesn't stop at
"confirmed, no changes":**

1. **A memory leak, not just a resident-size number.** T-040 characterized
   Chatterbox by its ~3GB disk size. This pass found
   [`resemble-ai/chatterbox` issue #218](https://github.com/resemble-ai/chatterbox/issues/218),
   an open bug reporting 222–800MB of unreclaimed memory accumulating **per
   generation** specifically on Apple Silicon. On a 16GB machine already at
   11.5GB resident for Gemma 4 12B + ASR, a handful of consecutive
   utterances could exhaust the remaining budget in a long-running
   assistant session — this is a materially different risk than "does it
   fit once," which is all a static resident-memory number would show.
2. **No official Apple Silicon build exists.** The MLX port
   (`Jimmi42/chatterbox-tts-apple-silicon-code`) is a single contributor's
   community adaptation, not something Resemble AI ships or supports. T-040
   already flagged the Indic LoRA as third-party and unaudited; this pass
   finds the _Apple Silicon runtime itself_ is in the same position for the
   base model. That's a second unaudited dependency stacked on the first.
3. **Kokoro's Hindi gap has partially closed.** Kokoro v1.0 added four
   Hindi voices (`hf_alpha`/`hf_beta`/`hm_omega`/`hm_psi`) after whatever
   version T-040 checked. This does not change the recommendation — Kokoro
   still has no Gujarati and no voice cloning, both hard requirements — but
   it is a correction to the record, and it is directly relevant if the
   product ever needs a _non-cloned, single-language_ Hindi voice for some
   other surface (e.g. a system notification), where Kokoro's near-zero
   resident cost and mature MLX/Core ML tooling (three independent ports
   found) would make it the obvious pick over spinning up Chatterbox for
   that narrower job.
4. **Supertonic 3 is a real dark horse worth a follow-up look, not a
   verdict here.** It's already in this repo's own ecosystem
   (`read-aloud`'s registry lists it as an experimental option), it's an
   order of magnitude smaller than Chatterbox (99M vs 500M params), and it
   claims Hindi. But its Gujarati coverage could not be confirmed or ruled
   out in this pass, it has no voice cloning feature found, and it has no
   published Apple Silicon RTF or MLX/Core ML port — three gaps that would
   need closing before it could even enter the same conversation as
   Chatterbox for this product. It is not disqualified; it is
   under-researched. Flagging it as a candidate for a future, narrower spike
   rather than folding it into this bake-off's verdict.

---

## Verdict: CONFIRMS `TTS-TRACK.md`, with the spike's scope widened

Chatterbox Multilingual + the Indic LoRA + segment-and-concatenate remains
the recommendation. Nothing found in this pass offers Gujarati + English +
voice cloning + on-device + a permissive license the way Chatterbox does,
and the quality evidence for every alternative here is at least as
unverified as Chatterbox's own (aggregator-sourced MOS numbers, no primary
papers located for any candidate in this table).

**What changes about the 3-part spike `TTS-TRACK.md` already called for:**
add a fourth, mandatory check before committing engineering time:

4. **Memory-leak soak test on the actual target hardware.** Run the
   segment-and-concatenate wrapper through a realistic session's worth of
   consecutive utterances (not one synthesis call) with Gemma 4 12B and the
   ASR model both resident, and watch total process memory over the run —
   not just after one generation. If issue #218's leak reproduces on the
   MLX port at anywhere near the reported 222–800MB-per-generation rate,
   this displaces the pick outright regardless of how the other three spike
   items land, because no code-switch quality result matters if the process
   gets OOM-killed mid-conversation on a 16GB machine that's already 72% (11.5GB)
   committed before TTS loads.

If that soak test fails, IndsicF5 is not a fallback here either — T-040
already showed its RTF (5.56 on MPS) fails the efficiency axis on its own,
independent of any memory concern. The honest fallback in that scenario is
narrower than T-040 implied: re-open this bake-off specifically for
"Gujarati + English + cloning + a memory-bounded runtime," which as of this
pass has exactly one candidate (Chatterbox) and zero backups — a gap worth
surfacing to the human now rather than discovering after the spike fails.

---

## What I could not verify

- **No RTF number for Chatterbox Multilingual on real Apple Silicon
  hardware from a primary source.** The 0.0014 figure found is not trusted
  (see table) and no other number was located. This is the single most
  important missing fact for the efficiency axis and should be the first
  thing the spike measures.
- **No published resident-memory figure for Kokoro or Supertonic** — both
  estimated from parameter count and disk size, not measured or cited.
- **Supertonic 3's Gujarati support** — not confirmed or ruled out; the two
  sources consulted (`read-aloud`'s registry and Supertone's public
  materials) either omitted or didn't surface the full 31-language list in
  a form this pass could check against Gujarati specifically.
- **Every MOS/CER number in the table above comes from third-party
  aggregator blogs** (Trelis Research summaries, `heyneo.com`,
  `contracollective.com`, `gigagpu.com` and similar), not from a primary
  paper or an official model card stating a MOS methodology. None should be
  treated as a citable quality claim — they are included only because the
  task asked for "MOS or label unverified," and "an aggregator blog cites
  a number with no stated methodology" is exactly the unverified case, not
  the verified one.
- **XTTS-v2's Apple Silicon MPS path stability** — an open Coqui bug
  ([#3649](https://github.com/coqui-ai/TTS/issues/3649)) exists for MPS
  device support; whether it's since been fixed was not checked further
  once XTTS-v2 was already disqualified on Gujarati and memory grounds.
- **Whether Chatterbox's memory leak (issue #218) has been fixed in a
  newer release** — the issue's current open/closed status and any fix
  timeline were not checked; this is exactly what spike item 4 above should
  settle empirically rather than by reading GitHub further.
- No audio was synthesized, no model was downloaded, and no benchmark was
  run for this document, per this task's boundaries — every number above is
  either cited to a source found during research or explicitly marked as
  not found.
