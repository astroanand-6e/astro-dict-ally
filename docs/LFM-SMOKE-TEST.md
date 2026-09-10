# LFM2.5-VL-3B smoke test — T-055

`docs/LFM-VLM-EVAL.md` (T-051) was research: benchmark numbers off Liquid AI's
own model card, licence terms, memory arithmetic. Nothing in it had actually
loaded the model. This is the first executable step: load LFM2.5-VL-3B for
real, on this machine, from the weights already in the local HF cache, and
see whether it can look at a UI image and produce a structured action.

**Code:** `server/vlm/` (`base.py`, `lfm_backend.py`, `synthetic_ui.py`,
`smoke_test.py`) — a sibling package to `server/asr/`, same shape. No changes
to `server/asr/`.

## How to run it

MLX needs a real GPU; this harness's default bash sandbox blocks Metal
(`[metal::load_device] No Metal device available`), so this one command needs
the sandbox disabled. From the repo root, with the venv that already has
`mlx-vlm==0.6.17` installed (**not** bare `python3` — that's miniconda and
lacks it):

```bash
./server/.venv/bin/python -m server.vlm.smoke_test
```

Prints one JSON report to stdout: load metrics, the synthetic UI's ground
truth, and the raw model output for both probes. `HF_HUB_OFFLINE=1` is set at
import time (before `mlx_vlm`/`huggingface_hub` is ever imported), so it can
only load from the local cache and can never silently trigger a download.

No new dependencies were installed — everything used (`mlx_vlm`, `PIL`,
`resource`) was already present in `server/.venv` or the stdlib.

## What was actually run

One venv note first: this worktree (`worktrees/worker-lfm-smoke-test-55`) has
no `server/.venv` of its own — worktrees don't share untracked directories.
The task description's path is correct for the main checkout; here the
smoke test was run against the venv at
`/Users/anand/Github_project_portfolio/astro_dict_ally/server/.venv`, which
is the same `mlx-vlm==0.6.17` install the task verified. Confirmed by
`import mlx_vlm; importlib.metadata.version("mlx-vlm")` → `0.6.17` before
running anything real.

## 1. Load

```
model:        lfm2.5-vl-3b-mlx-4bit
model_repo:   LiquidAI/LFM2.5-VL-3B-MLX-4bit
load_time_s:  0.84 – 0.98   (two runs, both cold-cache-hit, no download)
peak_rss_mb:  2788           (measured via resource.getrusage after load)
```

Whole-process peak (`/usr/bin/time -l`, includes load + both probes):
**2,913,615,872 bytes ≈ 2778 MB**, total wall time **2.09 s** (1.36 s user +
0.66 s sys). So generation added essentially no extra resident memory beyond
the load itself — expected, since the 4-bit weights (2.2 GB on disk) plus
runtime overhead dominate over a ~130-token KV cache.

Loading via `processor.tokenizer.apply_chat_template(...)` required one fix
found by inspection, not assumption: the top-level `processor` object
(`Lfm2VlProcessor`) has `chat_template is None` — the model's
`chat_template.jinja` is only attached to `processor.tokenizer`. Calling
`processor.apply_chat_template(...)` (what `mlx_vlm.prompt_utils
.apply_chat_template`'s wrapper effectively does for this model family, and
what a first attempt used) fails with `Cannot use apply_chat_template
because this processor does not have a chat template.` The fix was one line:
call `processor.tokenizer.apply_chat_template(...)` directly, which also
exposes the wire format faithfully since it's the model's own jinja, not a
library's abstraction over it.

## 2. Grounding probe — RAW output, honest result

Synthetic 800×500 window, four labelled buttons at known pixel boxes (built
in-process with PIL; no screen capture, no TCC). Target: the "Delete" button,
ground-truth center `(430, 225)`, box `(360, 200, 500, 250)`.

Prompt:

> This is a screenshot of a 800x500 pixel application window. Find the
> 'Delete' button and reply with ONLY its pixel coordinates as 'x,y' (the
> center of the button), nothing else.

**Raw model output, verbatim:** `400, 300`

**Verdict: wrong.** `(400, 300)` is not inside the Delete button's box
(`y=300 > y1=250` — below the button entirely). Euclidean error from the true
center is ~80 px on an 800×500 canvas (~10% of the image height). Only one
prompt was tried — this is reported as-is, not tuned. This is a single data
point, not a statistically powered result, but it's a real negative: naive
pixel-coordinate prompting on this specific synthetic layout did not land
inside the target box.

Timing: `ttft_ms: 1571.8`, total `latency_ms: 1608.7`,
`tokens_per_sec: 161.75` (via `stream_generate`, first-token latency = time
to first yielded token from the generator).

Caveat worth flagging for anyone re-running this: LFM2.5-VL-3B's published
ScreenSpot-v2 numbers (78–82%, see `docs/LFM-VLM-EVAL.md` §1) were almost
certainly measured with the model's _native_ grounding convention (VLMs
commonly expect normalized 0–1000 coordinates or a `<box>` tag rather than
raw pixel numbers in an English sentence) — this probe did not try to
discover or match that convention; it asked in the most naive way a
CUA-driver prompt plausibly would, and reported what came back. A follow-up
task that tries the model's actual expected grounding format before drawing
a final "can/can't ground" conclusion is a reasonable next step, not done here.

## 3. Tool-call probe — RAW output, the highest-value artifact

Tool schema: a `click(element_id: string)` function, OpenAI-style JSON
schema, passed via `tools=[...]` to `processor.tokenizer.apply_chat_template`.
Instruction: "Click the Submit button." (ground-truth id `submit_btn`,
label `"Submit"`.)

**Raw model output, verbatim:**

```
<|tool_call_start|>[click(element_id='Submit')]<|tool_call_end|>
```

This confirms `docs/LFM-VLM-EVAL.md`'s claim from the model card: the wire
format is **Pythonic-call-list wrapped in `<|tool_call_start|>` /
`<|tool_call_end|>` special tokens** — a single Python-syntax function call,
not a JSON object, and different from Gemma's convention (`gemma_backend.py`
never emits or parses tool calls at all, so there was nothing to compare
against directly in this repo; `mlx_vlm.tool_parsers.gemma4` uses
`<|tool_call>` as its start token, confirming the two families genuinely
differ).

It parsed cleanly with the vendored `mlx_vlm.tool_parsers.pythonic
.parse_tool_call` (no bespoke regex needed — that module already existed in
the installed `mlx-vlm==0.6.17` and matches this exact
`<|tool_call_start|>[...]<|tool_call_end|>` shape):

```json
{ "name": "click", "arguments": { "element_id": "Submit" } }
```

**One real finding buried in that parse:** the model filled `element_id` with
`'Submit'` — the button's **visible label text** — not `submit_btn`, the
internal id from the tool schema/ground truth. It correctly identified which
button and correctly invoked the correctly-named tool with the correctly-named
argument, but it grounded the argument value in what it could see on screen,
not in an internal id it was never shown. That is expected behavior for a
vision model with only pixels as input, but it is a real integration
constraint for `cua-driver`: if the harness's real element ids are internal
(e.g. AX-tree identifiers) rather than visible labels, `cua-driver`'s tool
dispatch will need to resolve "what the model said" back to "which element
that is" (e.g. via visible-label matching or grounding coordinates), not
assume the model will echo an id it never had at generation time.

Timing: `latency_ms: 227.2`, `tokens_per_sec: 161.14` (short output — the
whole tool call is ~10 tokens).

## 4. Honest verdict

- **Load: works.** Sub-second load from local cache, ~2.8 GB resident,
  matches the ~2.2 GB on-disk 4-bit weights plus runtime overhead. No
  download was triggered (`HF_HUB_OFFLINE=1` enforced).
- **Tool calling: works, cleanly.** One real probe, first attempt, produced a
  correctly-formed, correctly-parsed, correctly-targeted tool call in the
  documented Pythonic special-token format. This is the strongest positive
  result of the whole session and directly de-risks the
  "can the harness even parse what this model emits" question from
  `docs/LFM-VLM-EVAL.md` §3 — the answer is yes, using the vendored
  `mlx_vlm.tool_parsers.pythonic` parser already installed alongside
  `mlx-vlm`.
- **Grounding: unresolved, leaning negative on this one try.** The single
  naive pixel-coordinate probe landed outside the target button. This does
  not contradict the published ScreenSpot-v2 numbers (which almost certainly
  use a different coordinate convention this probe didn't attempt to
  reproduce), but it means **"can LFM2.5-VL-3B ground a UI well enough to
  drive `cua-driver`" is still an open question**, not a settled yes. The
  benchmark number is real; whether it transfers to whatever prompt/coordinate
  convention `cua-driver` would actually use has not been shown by this task.
- **Argument grounding uses visible text, not internal ids** — a real
  integration constraint for whoever wires the tool-call output into
  `cua-driver`'s actual dispatch.

**Bottom line: LFM2.5-VL-3B is real, loads fast, fits comfortably in memory,
and speaks a tool-call format this environment can already parse — that part
is proven, not theoretical. Whether it can ground a UI accurately enough to
drive an agent loop is not proven by this smoke test; the one grounding probe
run here failed, and a proper evaluation (multiple targets, the model's
actual expected coordinate convention, more than one image) is the natural
next step before committing to LFM as the CUA brain.**

**Update, T-057:** that follow-up evaluation was done — see
`docs/LFM-GROUNDING.md`. Verdict: **coordinate convention**, not a blind
model or a harness bug. The model correctly describes the same synthetic UI
it "failed" to ground (control probe), and re-asking with its own documented
normalized-[0,1000]-bbox format (vs. this doc's naive raw-pixel `'x,y'`
prompt) took in-box accuracy from 0/4 to 3/4 across all four buttons, same
weights, same image.
