# Screen context: how Astro's Rust backend gets a screenshot to the VLM — T-056

**Update, T-059:** §1's chosen mechanism (`/usr/sbin/screencapture`) has been replaced
as the _primary_ route by native ScreenCaptureKit + `AXUIElement` capture, per explicit
human direction that arrived after T-056 shipped ("use the swift exposed context thing
that Apple already provides"). §1's reasoning for rejecting route (b) (`cua-driver`
capturing) is untouched and still holds. See new §5 below for the native path; §1-§4
are kept as-written for history — do not read §1's "not a Swift bridge" reasoning as
still current, it is superseded by §5.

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
Clicky's own screen-capture is redundant _once_ `cua-driver`'s tools ... are both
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
  at a 1280px cap, per `PERCEPTION-DESIGN.md` §0) are about the _model's_ token cost for
  a screenshot at that size, not about the _capture mechanism_ — they say nothing that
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
(is _our_ server answering) and `describe_screen` (the actual request/response) are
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
`ServerProbe::Foreign` exists to catch on the _response_ side, so it's avoided at the
_request_ side too by not reusing the name.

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
  all). `vlm_client.rs`'s tests cover response _parsing_ against literal JSON strings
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

## 5. Native capture — ScreenCaptureKit + AXUIElement (T-059)

Replaces `screencapture` as the _primary_ capture route (route 2, between the fixture
and the shell-out — see `screen_capture.rs`'s module doc comment for the full ordering).
Not a rejection of §1's `screencapture` choice on the merits argued there — it is a
direct response to explicit human direction that arrived after T-056 shipped: "use the
swift exposed context thing that Apple already provides." §1's argument against route
(b) (`cua-driver` capturing) is untouched; this only replaces §1's _within-route-(a)_
mechanism choice.

### What's committed

- **`src-tauri/swift/native_screen_capture.swift`** (real) /
  **`native_screen_capture_stub.swift`** (stub) / **`native_screen_capture_bridge.h`**
  (C ABI) — a THIRD file pair added to the SAME Rust↔Swift seam
  `apple_intelligence.swift`/`apple_intelligence_stub.swift` already established, not a
  second bridge mechanism. `build.rs`'s new `build_native_screen_capture_bridge()`
  mirrors `build_apple_intelligence_bridge()` line-for-line in structure (swiftc
  compile → static lib → link), reusing the SAME `HANDY_FORCE_AI_STUB=1` escape hatch
  deliberately — this repo's documented `cargo check` recipe already sets that one
  flag, and a second bridge needing a second undocumented flag to keep that recipe
  working would be a regression.
- **`src-tauri/src/native_screen_capture.rs`** — the thin `unsafe extern "C"` FFI layer,
  mirroring `src-tauri/src/apple_intelligence.rs`'s role exactly: `NativeScreenCaptureResponse`
  repr(C) struct, `native_capture_available()`, `capture_screen_native(budget)` ->
  `Result<NativeCaptureResult, NativeCaptureError>`. Module is
  `#[cfg(all(target_os = "macos", target_arch = "aarch64"))]`-gated in `lib.rs`, same as
  `apple_intelligence`.
- **`src-tauri/src/managers/screen_capture.rs`** — updated to a three-route priority
  (fixture -> native -> shell-out) via a new `capture_screen_with_context()` that
  preserves the native route's structured JSON instead of discarding it;
  `capture_screen_png()` (the pre-existing pixels-only entry point) is now a thin
  wrapper over it, unchanged in signature. The shell-out (`capture_screen_png_live`)
  is demoted, not deleted or modified.

### What ScreenCaptureKit gives us that the shell-out did not

1. **Free structured window/app context, alongside the pixels, from ONE call.**
   `SCShareableContent` enumerates every on-screen window (title, frame, layer,
   `isOnScreen`, owning pid/name/bundle id via `SCRunningApplication`) and every running
   application, returned as `shareable_content_json` on `NativeCaptureResult`. A shell-out
   to `screencapture` produces pixels and nothing else — getting the same window/app
   list would need a SECOND mechanism (`CGWindowListCopyWindowInfo` or similar),
   invoked separately and reconciled by hand. ScreenCaptureKit gives both from a single
   `SCShareableContent.excludingDesktopWindows` call, already correlated (each window
   carries its owning `SCRunningApplication` directly).
2. **A best-effort `AXUIElement` tree of the frontmost app**, walked under a
   four-axis `AXTraversalBudget` (max depth, max total element count, max children per
   node, wall-clock deadline) with cycle detection — the technique
   `docs/PEEKABOO-PERCEPTION.md` §2 documents as Peekaboo's single highest-leverage
   idea, reimplemented fresh in Swift here (not ported — Peekaboo's is Swift/AXKit too,
   but MIT only licenses copying source, not "same language, so vendor the file";
   see that doc's §5 license verdict). Every axis that trips sets a `TruncationFlags`
   bit surfaced back as `ax_tree_json.truncation` — the caller is told when and how the
   tree was cut, never left to trust a silently-partial result. This is something
   NEITHER the old `screencapture` shell-out NOR `cua-driver`'s AX capture (per
   `docs/PEEKABOO-PERCEPTION.md` §5, unconfirmed whether it enforces any budget at all)
   is confirmed to provide.
3. **In-process capture, no subprocess, no temp file.** `screencapture` writes a PNG to
   a temp path and Rust reads it back; ScreenCaptureKit's `SCScreenshotManager.captureImage`
   returns a `CGImage` directly to the calling process, encoded to PNG in-memory
   (`CGImageDestination`) — one fewer moving part (no temp-file race, no leftover file
   on a crash between write and cleanup, which the old path already guarded with
   `remove_file` but native capture makes moot).

### Version gates

- **`native_capture_screen` is `@available(macOS 14.0, *)`** —
  `SCScreenshotManager.captureImage(contentFilter:configuration:)` was introduced in
  macOS 14. `native_screen_capture_available()` is a SEPARATE, unconditionally-compiled
  pure version check (`guard #available(macOS 14.0, *) else { return 0 }`) that Rust
  calls first; `capture_screen_native` in Rust checks this and returns
  `NativeCaptureError::Unavailable` before ever calling into the gated function, so
  there is no path that references an unresolvable symbol on an older OS.
- **`ScreenCaptureKit.framework` is weak-linked** (`-weak_framework ScreenCaptureKit` in
  `build.rs`) because the compiled deployment target is `arm64-apple-macosx11.0` (same
  target the AI bridge already uses), which predates both ScreenCaptureKit itself
  (12.3) and `captureImage` (14.0). Weak linking is what lets the binary still load on
  an older system at all — a hard link would fail to load the whole process, not just
  degrade this one feature.
- **Net effect on the two named target machines**: the human's M5 Pro (macOS 26) gets
  the full native path. Rishi's M4 needs macOS 14+ for it; if that machine is older,
  `native_screen_capture_available()` returns 0 and capture transparently falls to the
  `screencapture` shell-out — same PNG bytes out, just without the extra structured
  context.
- **Accessibility has no version gate** — `AXUIElement`/`AXIsProcessTrusted` are
  effectively ageless APIs; the only gate on that half is the permission check itself
  (below), which is independent of the macOS-14 gate above. A system too old for
  ScreenCaptureKit's `captureImage` never reaches the AX walk either, since it's
  performed inside the same `@available(macOS 14.0, *)` function — combining the two
  into one call was simpler than exposing an AX-only entry point nothing currently
  needs.

### Permissions — detect and report only, never request

Both permission checks are **preflight-only** APIs, called and nothing more:

- **Screen Recording**: `CGPreflightScreenCaptureAccess()`. `CGRequestScreenCaptureAccess()`
  (the _request_, which triggers the system dialog) does not appear anywhere in
  `native_screen_capture.swift` or `native_screen_capture_stub.swift`. A `false` here
  short-circuits BEFORE any `SCShareableContent`/`SCScreenshotManager` call — the reasoning
  being that merely invoking those APIs for the first time may itself trigger the OS's
  TCC prompt on some systems (this was not risked to find out), so the preflight gate
  exists specifically to avoid ever reaching that call when not already granted.
- **Accessibility**: `AXIsProcessTrusted()`. There is no programmatic _request_ API for
  Accessibility at all (unlike Screen Recording) — a user can only grant it via System
  Settings, so there was nothing to avoid calling here, only the check.
- **The two permissions are independent and degrade independently.** A denied/ungranted
  Screen Recording grant fails the WHOLE native capture (`NativeCaptureError::PermissionDenied`,
  code 1), which is the correct behavior since there is no screenshot without it and the
  Rust side falls through to `screencapture` (itself gated by the same OS permission, so
  it will hit the same wall — see "what remains unverified" below). A denied/ungranted
  Accessibility grant degrades ONLY the AX tree (`ax_tree_json: None`,
  `accessibility_permission_granted: false` reported honestly) — the screenshot and
  window/app list still succeed on their own.

### What remains untestable / unbuilt without TCC

This is the same categorical limitation §4 already named for the old shell-out route,
carried forward unchanged for the new one — nothing about switching capture mechanisms
changes what a sandboxed autonomous worker can grant itself:

- **Live native capture is entirely unverified.** No test in this task, nor any command
  run while building it, ever held a Screen Recording or Accessibility grant — this
  environment's sandbox cannot request or hold either, and this task's boundaries
  forbid triggering the request even if it could. `capture_returns_typed_result_not_panic`
  (in `native_screen_capture.rs`) runs against whichever bridge is actually linked
  (stub, per `HANDY_FORCE_AI_STUB=1`) and asserts only that the RESULT TYPE is one of
  the three expected outcomes (`Ok`, `PermissionDenied`, `Unavailable`) — it proves the
  contract shape, not that a live capture on a granted machine returns a sane image.
  **Only the human, granting both permissions on his own M5 Pro, can verify: (a) that
  `SCShareableContent`/`SCScreenshotManager.captureImage` actually return a valid PNG
  and a plausible window/app list, and (b) that the `AXUIElement` walk on a real app
  produces a sane, correctly-bounded tree with believable `truncation` flags.**
- \*\*`build_native_screen_capture_bridge()`'s REAL path (not the stub) was typechecked
  and hand-verified via direct `swiftc -typecheck`/`-c` invocations against the
  installed macOS 26.5 SDK (confirmed present, confirmed `ScreenCaptureKit.framework`
  exists there) during this task, proving the Swift source itself compiles — but
  `cargo build`/`cargo check` in this environment were run with `HANDY_FORCE_AI_STUB=1`
  per this task's own constraints, which links the STUB for this bridge too (same flag
  gates both). The real bridge's FULL integration into a `cargo build` binary
  (link step, weak-framework resolution, actual FFI round-trip end to end) is
  therefore verified by construction (identical `build.rs` pattern to the
  already-working AI bridge, same swiftc/libtool invocation shape) but not by a build
  that actually selected it.
- **`shareable_content_json`/`ax_tree_json` are left as opaque JSON strings on the Rust
  side**, not parsed into typed structs — no caller consumes them yet (same posture
  `vlm_client.rs` took in §2 for `DescribeResponse`/`HttpVlmClient` before a real
  Python server existed to call). Wiring these into `vlm_client.rs`'s `describe_screen`
  call (e.g. appending window/app context to the VLM prompt) is a natural next
  increment, not built here.
- **1280px downscaling (§4's other open item) still isn't implemented** — native
  capture returns full display resolution, same as the old shell-out did.

### What IS verified in this task

- `cargo check`/`cargo test --lib` both pass with `HANDY_FORCE_AI_STUB=1` (this repo's
  documented recipe, unchanged) — no new required flag.
- `native_screen_capture.rs`'s 2 new unit tests plus `screen_capture.rs`'s 2
  pre-existing tests all pass (4/4), none touching TCC or a live server.
- The real Swift file's syntax/types were confirmed against the actual macOS 26.5 SDK
  via direct `swiftc -typecheck` (AXUIElement's `Hashable` conformance, ScreenCaptureKit's
  `SCShareableContent`/`SCContentFilter`/`SCStreamConfiguration`/`SCScreenshotManager.captureImage`
  signatures, `CGPreflightScreenCaptureAccess`, `AXIsProcessTrusted`, `AXUIElementCopyAttributeValue`
  - `AXValueGetValue` for frame extraction, and `CGImageDestination`-based PNG encoding)
    — every API surface this file depends on was confirmed to exist and typecheck with
    the arguments used, not merely assumed from documentation.
- `cargo fmt`/`cargo clippy --lib` were run against every changed file: zero clippy
  errors, only the same class of `never used`/`never constructed` dead-code warnings
  the pre-existing `vlm_client.rs`/`cua_driver.rs` already carry for code not yet wired
  into `lib.rs`.
- No `xcodebuild` was invoked at any point — every Swift compile in this task went
  through the pre-existing `cargo build` -> `build.rs` -> `swiftc` seam, or a standalone
  `swiftc -typecheck`/`-c` call against a scratch file, identical in mechanism to what
  `cargo build` already does for the AI bridge. Neither compiles a project, links an
  app bundle, or touches code signing, so neither can invalidate the human's TCC grants.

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
- `docs/PEEKABOO-PERCEPTION.md` — the four-axis `AXTraversalBudget` technique §5 above
  reimplements, and the license analysis (ideas, not code) that governs how.
- `src-tauri/src/apple_intelligence.rs`, `src-tauri/swift/apple_intelligence.swift` +
  `apple_intelligence_stub.swift`, `src-tauri/build.rs`'s
  `build_apple_intelligence_bridge()` — the Rust↔Swift seam §5's native capture bridge
  mirrors exactly (same stub/real split, same escape-hatch env var, same
  swiftc→libtool→link build shape).
