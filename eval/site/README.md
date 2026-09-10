# eval/site — the benchmark, made readable

A local site over every track we've measured: the reference-free code-switch
ASR benchmark (5 models, 76 clips), VLM screen-grounding, TTS, memory budget,
and a live view of LLM harness runs as they execute. Served or opened as a
plain file — the same two rules apply everywhere: stdlib only, and it
re-derives nothing.

## Open it

```bash
python3 eval/site/serve.py          # recommended — audio plays inline
```

That starts a loopback-only server on `127.0.0.1:8731` and opens a browser. It
serves this directory, plus one read-only mapping so a clip can be played
without ever being copied:

```
/audio/<name>.wav  ->  ~/Library/Application Support/com.anand.astro/recordings/<name>.wav
```

GET-only, `.wav` only, path-contained, nothing written anywhere.

You can also just open the file:

```bash
open eval/site/index.html
```

Everything renders, but browsers normally refuse to read a WAV that lives
outside the page's own folder, so the inline player will be silent. Each clip
carries a copyable `afplay` line for that case. If you want to hear the clips —
and hearing them is the point — use `serve.py`.

## The views

| view                      | what it answers                                                                                                                                                                                                                                                                         |
| ------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **ASR model comparison**  | The reference-free metrics side by side, with latency, memory and no-output rate. Every metric card states what it measures **and what it does not**.                                                                                                                                   |
| **Disagreement explorer** | Pick a clip, hear it, and read all five model outputs stacked with a script badge on each. Filter to the clips where the models used 3+ scripts, went off-script, or went silent.                                                                                                       |
| **All tracks**            | Every other track measured so far — VLM grounding (LFM, Gemma), TTS, memory budget, `lily`, CUA-brain selection — one card each, headline figure copied verbatim from that track's doc, with a link to the raw file where one exists. A NO-GO reads as NO-GO here; nothing is softened. |
| **Live harness runs**     | Read-only view of `eval/results/harness/*.jsonl` + `*.meta.json`, written by the LLM harness (T-073). Run list, live status, step-by-step transcript as it appends — tokens, latency, stop reason. Needs `serve.py`; empty (not broken) if the harness hasn't written anything yet.     |
| **The 27-clip set**       | Why those 27 clips, and what filling in `eval/e1/worksheet.md` would unlock.                                                                                                                                                                                                            |

## Live updates

`serve.py` polls `eval/results/` (mtime + size, stdlib only, ~1.5s) and pushes
change events over `GET /events` (Server-Sent Events). The page subscribes via
`EventSource`, and on a change refetches only the affected panel — `/api/data`
for the ASR/tracks side, `/api/harness/runs` + `/api/harness/run/<id>` for the
harness side — no full page reload. If SSE isn't reachable (opened via
`open eval/site/index.html`, or an older server), the page silently falls back
to the static `data.js` snapshot baked in at build time. `eval/results/harness/`
is never written by this site; it's read-only here, owned by the harness.

Start at `U0677`. It is 1.8 seconds long, and the five models returned Roman
Hindi, Japanese, English and Chinese _twice_ — different Chinese. They do not
disagree about spelling. They disagree about which language they heard.

## There is no accuracy number here, by design

This corpus has **zero human reference transcripts**, so there is no WER, no
CER, and no accuracy ranking — not in the site, not in the generator, not in the
JSON it reads. See `eval/results/codeswitch_bench.md` §0. Everything shown is a
_coherence_ measure: consistency with itself, or distance from the other models.
A model can be perfectly self-consistent and consistently wrong.

The model table is sorted the way the published report sorts it — cross-script
lexeme instability, then policy purity — and says so on the page. That order is
not a ranking by correctness.

## Rebuild

```bash
python3 eval/site/build.py           # regenerate index.html + data.js
python3 eval/site/build.py --check   # assert the derived 27-clip set still matches E1
```

`build.py` is stdlib Python. There is no package manager, no build toolchain, no
CDN, no web font and no analytics — the page makes zero network requests and
works with the wifi off. The corpus is the user's own voice; nothing about it
leaves the machine.

Files: `build.py` (generator), `serve.py` (local server), `app.js` / `app.css`
(hand-written, not generated), `index.html` / `data.js` (generated — do not
hand-edit).

## Provenance

Every number is copied out of a file another agent published, never recomputed:

| on the page                                    | source                                                                                                                                                                                                                                                 |
| ---------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| metric values, per-clip hypotheses, divergence | `eval/results/codeswitch_bench_5model.json`                                                                                                                                                                                                            |
| per-clip latency                               | `eval/results/raw/{adapter}.jsonl`                                                                                                                                                                                                                     |
| the 4-model divergence comparison              | `eval/results/codeswitch_bench.json`                                                                                                                                                                                                                   |
| reproducibility figures                        | `eval/results/incumbent_repro.json`                                                                                                                                                                                                                    |
| the 27-clip set                                | `eval/e1/make_worksheet.py:load_shortlist()`, imported                                                                                                                                                                                                 |
| clip → WAV, tags, day                          | `eval/candidates.csv`                                                                                                                                                                                                                                  |
| metric definitions and caveats                 | `eval/results/codeswitch_bench.md`, `eval/NORMALISATION.md`                                                                                                                                                                                            |
| track cards (VLM/TTS/memory/lily/CUA)          | `docs/LFM-GROUNDING-REAL.md`, `docs/GEMMA-VLM-EVAL.md`, `docs/TTS-BAKEOFF.md`, `docs/TTS-HINGLISH.md`, `docs/MEMORY-BUDGET.md`, `docs/LILY-EVAL.md`, `docs/CUA-BRAIN.md` — figures transcribed verbatim into `TRACKS` in `build.py`, cited on the card |
| live harness runs                              | `eval/results/harness/*.jsonl` + `*.meta.json`, read by `serve.py`, never by `build.py`                                                                                                                                                                |

`eval/results/` and `docs/` are read-only to this generator. The one quantity derived here is
the per-hypothesis script badge (Latin / Devanagari / Han / Kana / …), computed
from Unicode ranges — a description of the bytes a model emitted, not a
judgement of whether it was right.
