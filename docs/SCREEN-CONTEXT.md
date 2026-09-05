# Screen context: how Astro's Rust backend gets a screenshot to the VLM — T-056

Partner card to T-055 (Jim, `worker-lfm-smoke-test-55`), which is proving LFM2.5-VL-3B
can read a UI image and emit a tool call on the Python side. This card owns the other
half: how Rust obtains a picture of the screen and gets it to that model. Built, not
just designed — see "What's committed" below for the actual files.

## 0. The strong prior, checked

The task brief's prior was: Astro already has Rust talking to a local Python/MLX server
over loopback HTTP for speech (`src-tauri/src/managers/http_asr_client.rs` +
`server/asr/serve_http.py`) — reuse that pattern rather than invent a second mechanism.

Read both files before writing any code here. The prior holds, and nothing found while
reading them argues against it: `HttpAsrClient` is a plain reqwest-blocking client
against a loopback FastAPI server, authenticated with a 0600 shared-secret token file
(never an env var — `ps` makes process environments world-readable on macOS), with an
explicit three-way probe (`Ours` / `Foreign` / `Unreachable`) so Astro never silently
adopts a stranger's process on the port. None of that reasoning is specific to audio —
it applies unchanged to a second local model server. **Verdict: reuse, not reinvent.**
`src-tauri/src/managers/vlm_client.rs` is that reuse.

## 1. The capture question — Rust captures directly, not `cua-driver`

Two candidate routes, per the task brief:

- **(a) Rust captures directly** — a crate (ScreenCaptureKit/CGWindowListCreateImage) or
  shelling out to a system binary.
- **(b) `cua-driver` captures**, via its MCP `screenshot` tool, with Rust just relaying
  the bytes.

**Chose (a).** The deciding fact: `cua_driver_enabled` defaults to `false`
(`settings.rs`), and `cua-driver` is a whole separate agent-runtime process
(`cua_driver.rs`) that most installs will never turn on. Route (b) would make "does
Astro have any screen context at all" conditional on a setting that is off by default —
screenshot capture is a more basic capability than the CUA agent loop built on top of
it, and should not inherit that loop's on/off switch. This is a straightforward
application of the same layering `PERCEPTION-DESIGN.md` §0 already assumes ("Swift
Clicky's own screen-capture is redundant *once* `cua-driver`'s tools ... are both
reachable" — i.e. `cua-driver` is treated as one interchangeable capture backend, not
the only one). Route (a) also works standalone in a headless test/CI context where no
agent runtime is running at all, which route (b) categorically cannot.

Within (a), the concrete mechanism chosen is `/usr/sbin/screencapture` (macOS's own
CLI, `-x -t png` to a temp file, bytes read back and the temp file deleted) —
**not** a `screencapturekit`/`CGWindowListCreateImage` Rust crate, and **not** the
Swift `astro-screeneye` binary the task brief also named as a proven path. Reasons:

- No new crate dependency, no new build target, no Swift bridge — `screencapture` ships
  on every Mac Astro runs on already. The task's boundaries forbid Swift changes and
  `xcodebuild`; a crate needing FFI against ScreenCaptureKit or a call into the
  `astro-screeneye` Swift binary would risk brushing against exactly the build/signing
  concerns those boundaries exist to keep out of an autonomous worker's hands.
- It is a plain child process with a plain exit code — failure (including a denied TCC
  grant) surfaces as a non-zero exit or an empty file, both turned into a specific
  `anyhow` error, not a panic or an opaque FFI error.
- `astro-screeneye`'s own measured numbers (978 prompt tokens, 1.68s cold / 0.43s warm
  at a 1280px cap, per `PERCEPTION-DESIGN.md` §0) are about the *model's* token cost for
  a screenshot at that size, not about the *capture mechanism* — they say nothing that
  favors one capture method over another, and `screencapture`'s raw PNG can be resized
  to the same 1280px cap by whichever stage does the resizing (not built here — see
  "What remains untestable / unbuilt" below).

## 2. What's committed

Two new modules under `src-tauri/src/managers/`, registered in `mod.rs`:

- **`screen_capture.rs`** — `capture_screen_png() -> Result<Vec<u8>>`. Checks
  `HANDY_SCREEN_CONTEXT_FIXTURE_PNG` first: if set, reads that file's bytes straight off
  disk and returns them, no process spawned, no permission possible to prompt for. Only
  when that env var is unset does it fall through to live capture via
  `/usr/sbin/screencapture`. **This fixture path is not a test-only shim bolted on the
  side — it is the primary, and currently the only exercised, way this whole wire gets
  proven in this repo**, because live capture requires a Screen Recording TCC grant this
  task is explicitly forbidden from triggering. A fixture path set to a file that can't
  be read is a hard error, not a silent fall-through to live capture — a caller who set
  the env var deliberately wants the fixture, not a surprise permission dialog.
- **`vlm_client.rs`** — `HttpVlmClient`, the sibling of `HttpAsrClient`: same
  shared-secret-token-file auth pattern (separate token file, `~/Library/Application
  Support/com.anand.astro/vlm-token`, distinct from ASR's `asr-token` — sharing one
  would let a process holding one server's token authenticate to the other), same
  `Ours`/`Foreign`/`Unreachable` `/config` probe, and one new method,
  `describe_screen(image_png: &[u8], prompt: &str) -> Result<DescribeResponse>`, that
  POSTs the wire contract below.

Deliberately **not** duplicated from `HttpAsrClient` into `vlm_client.rs`: process
lifecycle (`ensure_running`/spawn-on-demand/kill-on-drop) and the model-download
progress plumbing (`log_shows_active_download`, `parse_download_progress`). Both are
real, needed work, but `server/vlm/serve_http.py` — the process `ensure_running` would
spawn — does not exist yet; Jim's T-055 is what proves the Python side can load the
model and answer at all. Cloning ~250 lines of spawn/poll/kill machinery to manage a
server that isn't written yet would be speculative, not reuse. `probe`/`health_check`
(is *our* server answering) and `describe_screen` (the actual request/response) are
exactly what the wire contract needs proven now; lifecycle management is the natural
next increment once the Python server is real.

5 unit tests, all passing (`cargo test --lib`, no TCC, no network, no live server
needed): the fixture-read succeeds and round-trips exact bytes; a fixture path set to a
nonexistent file is a hard error, not a silent live-capture fallback; `DescribeResponse`
deserializes correctly both with `tool_call: null` (the "raw-only" shape the contract
explicitly allows Jim's smoke test to ship first) and with a structured `tool_call`
object; and the VLM/ASR token files are provably distinct paths.

`cargo check` and `cargo test --lib` both pass with `HANDY_FORCE_AI_STUB=1` (required on
this machine per the task brief — the unrelated `apple_intelligence.swift` bridge is
broken by an Xcode/SDK Swift mismatch here, orthogonal to this work). Both new modules
show up as expected `never used`/`never constructed` dead-code warnings, the same way
`cua_driver.rs`'s `take_stdio()` already does — neither is wired into `lib.rs`/Tauri
commands yet, deliberately: the task asked for a working, testable mechanism and an
agreed wire contract, not a full UI-reachable feature, and wiring it in is a natural,
separable next step once a real `server/vlm/serve_http.py` exists to talk to.

## 3. The wire contract — agreed with Jim (T-055) via hive message

Sent to `worker-lfm-smoke-test-55` before implementing, so the contract wasn't guessed
in isolation (see the hive outbox message for the exact text sent). Proposed, and
implemented against here:

- **`GET /health`** — unauthenticated, `{"status": "ok"}`. Mirrors ASR's `/health`
  exactly: liveness-probeable before a client has a token.
- **`GET /config`** — authenticated (`x-astro-vlm-token` header), `{"backend": string,
  "model": string | null}`. Used by `HttpVlmClient::probe` the same way
  `HttpAsrClient::probe` uses ASR's `/config`: to prove "this is our server", not just
  "something is listening on this port" — the same identity-vs-liveness distinction
  `http_asr_client.rs`'s own doc comments call out as the whole reason `/health` is
  insufficient for that check.
- **`POST /describe`** — authenticated, `multipart/form-data`:
  - `image` — a file part, raw PNG bytes, `image/png`.
  - `prompt` — a plain text form field, the instruction to send alongside the image.

  Chose multipart over base64-encoded JSON for the same reason `/transcribe` already
  uses multipart for audio: raw bytes in a file part avoid base64's ~33% size overhead,
  and it's one shape to reason about across both local-model endpoints rather than two.

  Response, `application/json`:

  ```json
  {
    "text": "<model's plain-text output>",
    "tool_call": { "...": "..." },
    "raw": "<the model's raw wire-format output, e.g. LFM's Pythonic call text>"
  }
  ```

  `tool_call` is `null` when the server hasn't parsed the model's raw output into
  structured JSON — explicitly allowed so Jim's smoke test can ship `raw`-only before a
  Pythonic-call parser exists on the Python side, per the wire contract message sent to
  him. `raw` is always present regardless, so nothing is lost even when `tool_call` is
  null.
- **Errors** — HTTP status + FastAPI-default `{"detail": "..."}`, same as ASR: 401 for a
  bad/missing token, 500 with the failure reason in `detail` for an inference error.

**Auth header is `x-astro-vlm-token`, distinct from ASR's `x-wispr-token`**, deliberately
— two different servers, two different token files; a shared header name would invite
sending the wrong token to the wrong server, which is exactly the confusion
`ServerProbe::Foreign` exists to catch on the *response* side, so it's avoided at the
*request* side too by not reusing the name.

Port proposed: **8767**, sibling to ASR's 8766. Not hardcoded anywhere load-bearing in
`vlm_client.rs` — `HttpVlmClient::new` takes `base_url` as a parameter, same as
`HttpAsrClient::new`, so the actual port is a caller/settings concern, not baked into
the client.

This message was sent as a proposal with an explicit invitation for Jim to counter
(different port/route/encoding) before or after his own smoke test lands; if he pushes
back, `vlm_client.rs`'s request/response shapes are the two places to update — the rest
of the module (auth, probing, error handling) is contract-agnostic.

## 4. What remains untestable / unbuilt without TCC or the real Python server

- **Live capture is unverified in this task**, by design — running
  `capture_screen_png()` with no fixture env var set would invoke `screencapture`,
  which would prompt for Screen Recording permission the first time any process does
  so. That is the human's physical click, per this task's boundaries, and nothing here
  triggers it. The fixture path is what makes the rest of the wire (encoding, request
  shape, response parsing, auth, error handling) fully exercisable without it.
- **`describe_screen` against a real server is unverified** — `server/vlm/serve_http.py`
  doesn't exist yet (that's downstream of Jim's T-055 proving the Python side works at
  all). `vlm_client.rs`'s tests cover response *parsing* against literal JSON strings
  and the token-file/probe logic's shape, but no test in this task made a real HTTP
  round trip to a running server, because there is no server yet to round-trip to.
- **1280px downscaling before sending to the model is not implemented.** `screencapture`
  captures at native display resolution; `PERCEPTION-DESIGN.md`'s 978-token figure
  assumes a 1280px-max-dimension cap. Resizing the PNG before it reaches
  `describe_screen` is a real next step (client-side, in Rust, before the multipart
  POST) but out of scope for proving the wire contract itself, and not built here.
- **Not wired into `lib.rs`/Tauri commands/settings.** No `HttpVlmClient` is constructed
  anywhere the running app would reach it yet, and there's no settings field for its
  base URL, autostart command, or a `vlm_enabled` toggle (mirroring
  `cua_driver_enabled`). Left for the follow-up that also builds
  `server/vlm/serve_http.py` and its process lifecycle — see §2's "deliberately not
  duplicated" note.

## References

- `src-tauri/src/managers/http_asr_client.rs`, `server/asr/serve_http.py` — the pattern
  reused here.
- `src-tauri/src/managers/cua_driver.rs` — why route (b) was rejected (`cua_driver_enabled`
  defaults false; stdio-piped MCP process, not a network port).
- `docs/PERCEPTION-DESIGN.md` §0 — the 978-token/1280px screenshot figures, and the
  premise that `cua-driver`'s capture is one interchangeable backend, not the only one.
- `docs/CUA-WIRING.md`, `docs/MCP-SURFACE.md` — `cua-driver` process/MCP surface,
  confirming it is a separate opt-in agent runtime, not a always-on capture service.
- Hive outbox message to `worker-lfm-smoke-test-55` (T-055) — the wire-contract proposal
  this document's §3 implements.
