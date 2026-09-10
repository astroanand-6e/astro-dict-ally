# VLM HTTP server — `server/vlm/serve_http.py` (T-060)

Closes the loop T-056 (Rust `HttpVlmClient`) and T-057 (grounding-convention
diagnosis) left open: Holly's Rust client had nothing to talk to, and
Meredith proved the model can ground _only_ under the right coordinate
convention. This is that server, built to the contract T-056 already shipped
against and using the convention T-057 proved out — see
`docs/SCREEN-CONTEXT.md` §3 and `docs/LFM-GROUNDING.md` before touching
either half.

## Running it

```bash
mkdir -p ~/Library/Application\ Support/com.anand.astro
umask 077 && echo "$(uuidgen)" > ~/Library/Application\ Support/com.anand.astro/vlm-token

VLM_HTTP_TOKEN_FILE=~/Library/Application\ Support/com.anand.astro/vlm-token \
HF_HUB_OFFLINE=1 \
./server/.venv/bin/python -m uvicorn server.vlm.serve_http:app \
    --host 127.0.0.1 --port 8767
```

Same token file path `HttpVlmClient::token_file_path()` already writes to
(`vlm_client.rs`), so pointing `VLM_HTTP_TOKEN_FILE` at it is what lets
Astro's Rust side and this server share a secret without either side
generating or transmitting one to the other.

MLX needs a real GPU. Loading the model under this harness's default bash
sandbox fails with `[metal::load_device] No Metal device available`; any
command that calls `adapter.load()` (i.e. actually starting the server, or
any test that skips the mock and loads for real) needs the sandbox disabled.
Tests in `test_serve_http.py` never load the real model (see below), so they
need no such override.

Env vars, mirroring `server/asr/serve_http.py` exactly:

| Var                   | Default        | Purpose                                                                                                                                 |
| --------------------- | -------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| `VLM_HTTP_BACKEND`    | `lfm2.5-vl-3b` | Backend key, looked up in `server/vlm/registry.py`.                                                                                     |
| `VLM_HTTP_TOKEN_FILE` | —              | Path to a 0600 file holding the shared secret. Preferred over an env var (a process's environment is world-readable via `ps` on macOS). |
| `VLM_HTTP_TOKEN`      | —              | Fallback if no token file is set.                                                                                                       |

The server refuses to start with neither set — there is no insecure default
to fall into by forgetting to set something, same reasoning as ASR.

## The ratified wire contract, as built

Ratified by god as-is (see the T-060 task message) from `docs/SCREEN-CONTEXT.md`
§3; this section is what was actually implemented, not a re-derivation.

- **`GET /health`** — unauthenticated, `{"status": "ok"}`.
- **`GET /config`** — authenticated (`x-astro-vlm-token` header),
  `{"backend": "lfm2.5-vl-3b", "model": "LiquidAI/LFM2.5-VL-3B-MLX-4bit"}`.
- **`POST /describe`** — authenticated, `multipart/form-data`: an `image`
  file part (raw PNG bytes) and a `prompt` text field. Response:
  `{"text": string, "tool_call": object | null, "raw": string}`.
- **Auth header**: `x-astro-vlm-token`, port **8767** — both exactly as
  Holly's Rust client already expects; neither was renegotiated here.
- **Errors**: HTTP status + `{"detail": "..."}`, same as ASR (401 bad/missing
  token, 400 an unreadable image upload, 500 a model-inference error).

No defect found in the contract. One clarification worth recording: the
contract's `prompt` field is _the caller's instruction text_, not the full
model prompt — this server prepends a fixed grounding preamble to it before
templating (next section). That's an implementation detail on this side of
the wire, invisible to the Rust client, and doesn't change the contract.

## Coordinate conversion — the part that had to be correct

`docs/LFM-GROUNDING.md` (T-057) is the load-bearing input here: LFM2.5-VL-3B's
own README documents its grounding format as a bounding box
`[xmin, ymin, xmax, ymax]`, **normalized integer coordinates in [0, 1000]**,
not raw pixel `x,y`. Getting this wrong silently reproduces T-055's original
0/4 grounding failure behind a real HTTP API instead of fixing it.

What this server does, concretely:

1. **Every `/describe` call gets a fixed preamble prepended to the caller's
   prompt** (`GROUNDING_PREAMBLE` in `serve_http.py`), instructing the model
   to answer location/find/click questions with a normalized-1000 bbox and to
   answer everything else in plain text. Conditional wording (_"when asked to
   locate..."_) so a prompt like "describe this screen" isn't derailed into
   producing a bounding box nobody asked for.
2. **The response is scanned for a 4-number bbox** (`_parse_bbox_normalized_1000`).
   Sanity-checked before being trusted: all four values inside `[0, 1000]`,
   and non-degenerate (`xmin < xmax`, `ymin < ymax`). A prompt that got a
   plain-English answer, or a malformed/degenerate 4-number match, correctly
   produces `tool_call: null` — that is a valid non-error outcome, not a
   failure to hide.
3. **Conversion to pixels uses the actual uploaded image's dimensions**,
   read via `PIL.Image.open` on the request body — never a hardcoded canvas
   size. A live screenshot's resolution depends on the display; trusting a
   fixed size here would silently miscompute on any machine whose screen
   isn't the 800×500 synthetic test canvas.
4. **`tool_call`, when present, carries the full conversion**:
   `bbox_normalized_1000`, `bbox_px`, `center_px`, `image_size_px`, and a
   `note` stating the measured residual error (next section) — so a caller
   reading `center_px` off the wire also gets the error bar in the same
   payload, not in a doc it has to go find.

## Known caller constraint: labels, not internal ids

T-055 found the model fills a _tool call's_ arguments with a control's
visible label (`"Submit"`), not an internal id (`"submit_btn"`), when a tool
schema is attached to the prompt. This server's `/describe` does not attach a
tool schema (the ratified contract carries only `image` + `prompt`, no tools
field), so that specific failure mode doesn't arise here directly — but it
would resurface unchanged the moment a future caller starts sending function
schemas over this same endpoint (e.g. a `cua-driver`-style click tool). What
was independently observed instead is that the model's own _grounding_
answers (see below) came back labeled by visible text (`"label": "Save"`,
`"label": "Delete"`, etc.) alongside each bbox — consistent with T-055's
finding and worth resolving by matching against on-screen text, not an
internal id, in whatever consumes `tool_call.bbox_normalized_1000` /
`bbox_px` downstream.

## Measured: latency, RSS, residual grounding error

Measured against the real model (`./server/.venv/bin/python`, sandbox
disabled, `mlx-vlm==0.6.17`), all four synthetic buttons from
`server/vlm/synthetic_ui.py` (800×500 canvas), one `/describe` call per
button through a live `TestClient` (in-process, no network hop, so this is
inference latency, not wire latency):

- **Model load**: 2.67s, peak RSS 2810.8 MB (matches the ~2200 MB on-disk
  4-bit weight size plus runtime overhead; consistent with T-055's own
  load-time report).
- **Per-`/describe` latency**: 396–533 ms (single-target grounding prompt,
  `max_tokens` default of 128 in `adapter.ground`).

| target | true center (px) | model's raw bbox_2d (normalized-1000) | converted center_px | in box? | error (px) |
| ------ | ---------------- | ------------------------------------- | ------------------- | ------- | ---------- |
| Save   | (100, 65)        | `[55, 65, 227, 164]`                  | (112.8, 57.2)       | **yes** | 15.0       |
| Cancel | (260, 65)        | `[272, 67, 392, 131]`                 | (265.6, 49.5)       | **yes** | 16.5       |
| Delete | (430, 225)       | `[492, 405, 608, 469]`                | (440.0, 218.5)      | **yes** | 11.9       |
| Submit | (680, 430)       | `[744, 801, 951, 930]`                | (678.0, 432.8)      | **yes** | 3.4        |

**4/4 in-box, 3.4–16.5 px error** — better than T-057's own
`documented_bbox_normalized_1000` sweep (3/4, 10–30 px), and notably the
model's raw response here wasn't a bare `[xmin,ymin,xmax,ymax]` list: it
came back as `[{"image_id": 0, "bbox_2d": [...], "label": "..."}]`, a
richer, self-labeled grounding format the model apparently prefers once
asked in less rigid wording than T-057's exact probe phrasing. The bbox
parser is regex-based and comma/bracket-tolerant specifically so it extracts
the 4-number array correctly regardless of what wrapper JSON surrounds it
(verified: `test_describe_converts_normalized_bbox_to_pixels` and
`test_describe_uses_actual_uploaded_image_size_not_a_fixed_canvas` in
`test_serve_http.py` pin this behavior with fixed vectors).

**Be honest about what this is and isn't**: four measurements, all in-box,
is a good result — not proof the failure mode T-057 documented (the one
miss, Cancel, in that sweep) can't recur. Every `tool_call.note` in the
actual response carries T-057's number (3/4, 10–30px) precisely so a
downstream caller sees the documented worst case, not just this run's better
one. A click that lands even 15–30px off a small button is a real product
problem; this server surfaces the error estimate on every response rather
than papering over it.

## Tests

`server/vlm/test_serve_http.py`, `unittest` (no `pytest` in the venv used —
see file docstring), 12 tests, no GPU/Metal, no real model load, no network:

```bash
./server/.venv/bin/python -m server.vlm.test_serve_http -v
```

Covers: `/health` unauthenticated, `/config`/`/describe` reject a
missing/wrong token, a plain-text (non-grounding) answer produces
`tool_call: null`, a valid normalized-1000 bbox is converted to pixels using
the _actual_ uploaded image's dimensions (two image sizes, two different
correct pixel boxes), a degenerate/malformed bbox is rejected rather than
trusted, an adapter error surfaces as HTTP 500 with the reason, an
unreadable image upload is HTTP 400, and the server refuses to start with no
token configured or a group/world-readable token file.

The GPU-free trick: `Lfm25VL3BAdapter()`'s constructor only sets attributes —
`.load()` is what touches MLX/Metal. Every test monkeypatches
`serve_http.adapter.ground` directly and calls `TestClient(app)` _without_
the `with`-context-manager form, which is what skips FastAPI's
`@app.on_event("startup")` hook (verified empirically, see the file
docstring) — so `adapter.load()` never runs even by accident.

## Dependencies

No new dependency. `server/requirements.txt` already pins `fastapi`,
`uvicorn[standard]`, `python-multipart` (needed for the `Form`/`File`
multipart parsing `/describe` uses, already required by ASR's
`/transcribe`), and `mlx-vlm`. `Pillow` (`PIL`) is already an `mlx-vlm`
transitive dependency (used by `synthetic_ui.py` and `lfm_backend.py`'s own
image path already) — not added here, just relied on, same as
`synthetic_ui.py` already does.

## What this does not do (left for a follow-up)

- **No process lifecycle** (spawn-on-demand, kill-on-drop, download
  progress) — `vlm_client.rs` deliberately left that out of T-056 pending
  this server existing; it's the natural next increment, not built here.
- **No tool-schema passthrough on `/describe`** — the ratified contract is
  `image` + `prompt` only. If a future caller needs structured function
  calls (not just grounding bboxes), that's a contract change to negotiate
  explicitly, not something to sneak in here.
- **Only one grounding call per `/describe`** — no batching, no multi-turn
  conversation state. Matches ASR's `/transcribe` (one utterance per call).
