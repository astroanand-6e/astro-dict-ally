# Clicky ↔ Astro Integration Plan — Refreshed Against Disk (2026-09-02)

This is a corrected re-read of `~/Desktop/Clicky-Astro Integration Plan.md` (205
lines, undated in-file but last touched before this repo was renamed). That file
is **not modified** — this document supersedes it for anyone picking up the work.
The original's phase numbering and structure are kept; every factual claim in it
was checked against the four repos on disk today and tagged:

- **VERIFIED** — claim still true, real `path:line` given.
- **CORRECTED** — claim was true in shape but a detail (path, name, line number) drifted; old → new given.
- **STALE/ALREADY DONE** — the work item itself has since been completed (or overtaken), so the instruction is obsolete.
- **UNVERIFIABLE** — requires running code, a GUI, or a benchmark this pass didn't perform.

## TL;DR — what's actually startable today

| Phase                        | Status                                    | Blocked on                                                                                                                                       |
| ---------------------------- | ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| **0 — repo hygiene**         | **STALE/DONE**, except one regression     | `gh` token is currently invalid (see below) — needs one interactive `gh auth refresh`                                                            |
| **1 — Clicky goes headless** | **~90% DONE already**, diverged from spec | Old input-stack files (BuddyDictationManager etc., ~2,150 lines) are still present, undeleted; HTTP route names differ from the plan (see below) |
| **2 — Astro drives Clicky**  | **~85% DONE already**, diverged from spec | UI lives under `settings/agent/`, not a new `settings/clicky/ClickySettings.tsx` as the plan specified — a deliberate-looking rename, not a gap  |
| **3 — the eye**              | **DONE**, per plan                        | Nothing — `astro-screeneye` exists and `POST`/`GET /capture` is live in `CompanionHTTPServer.swift`                                              |
| **4 — TTS**                  | **Startable now**, not started            | `ElevenLabsTTSClient` still has no protocol; Worker deploy needs a human (Cloudflare account + ElevenLabs key)                                   |
| **5 — computer use**         | **Blocked**, per plan's own gate          | Needs the skill compressed to ~1k tokens before starting; upstream `Cua` project still the open path                                             |

Net: **someone has already been executing Phases 0–2** on both repos since this
plan was written, along a route that keeps the plan's contract ("Astro owns ears,
Clicky owns eyes and hands, text over HTTP") but diverges on file/route names.
Re-running Phases 0–2 as literally written would duplicate or conflict with
existing code — read the "What changed" notes under each phase before touching
either repo.

## Corrected repo table (was: Context section)

|            | repo (plan said)                                                   | repo (today)                                                                                                                                                         | stack                    | role      |
| ---------- | ------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------ | --------- |
| **Astro**  | `~/Github_project_portfolio/handy-gemma` → `cjpais/Handy`          | **CORRECTED** → `~/Github_project_portfolio/astro_dict_ally`, branch `astro`, origin `git@github.com:astroanand-6e/astro-dict-ally.git`, upstream `cjpais/Handy.git` | Tauri 2.x, Rust + React  | unchanged |
| **Clicky** | `~/Github_project_portfolio/clicky-astro` → `astroanand-6e/clicky` | **VERIFIED** (repo path/remote unchanged), but branch is `feature/local-model-backend` (plan said it would become `feat/local-model-backend`)                        | Swift / SwiftUI / AppKit | unchanged |

Note: `astro_dict_ally` still carries a stale local branch literally named
`handy-gemma` (leftover from the rename) alongside `main` and `astro` — harmless,
but worth deleting in a future hygiene pass; not touched here per this card's
boundaries.

**A third, more current source exists and the plan doesn't know about it:**
`~/Github_project_portfolio/openclicky` (remote `origin` not checked further,
last commit `257fc111` 2026-08-12 21:26 +0200 — a few hours _after_
`clicky-astro`'s last commit `3f95d0f` 2026-08-12 00:41 -0400). It is **not** a
fork of `clicky-astro`'s current state, it's a much larger, independently
grown codebase:

- 118 Swift files in `cursor-buddy/` vs. 27 in `clicky-astro/leanring-buddy/`.
- `CompanionManager.swift` alone is **16,370 lines** in `openclicky`, plus
  `CompanionManager+AIResponsePipeline.swift` (1,913), `+Onboarding.swift` (888),
  `+PointTagParsing.swift` (194), `+Profiles.swift` (45),
  `+BrowserWorkspaceDictation.swift` (52) — vs. `clicky-astro`'s single
  1,188-line `CompanionManager.swift`.
- It already has `sendTranscriptToClaudeWithScreenshot` as **non-private**
  (`CompanionManager+AIResponsePipeline.swift:29`), a notch/panel UI
  (`OpenClickyNotchPanelView.swift` + `+Sections.swift`), Codex integration,
  computer-use models, a 3D viewer, and its own automation store — features
  `clicky-astro` doesn't have.
- **This plan targets `clicky-astro`, not `openclicky`.** Stated plainly since
  the task asked: `openclicky` looks like a _different, more feature-rich
  fork lineage_ someone has been actively growing in parallel, not a newer
  snapshot of the same `clicky-astro` codebase the plan was written against.
  Anyone deciding which Swift codebase to build the headless split from should
  treat this as a real fork-choice decision, not assume `clicky-astro` is simply
  outdated — the two have diverged in scope, not just in time. Flagging for god
  rather than picking one, since it changes which ~3,000+ lines get deleted.

## The architectural decision — unchanged, still holds

**VERIFIED**, still true on disk: Astro owns mic/VAD/ASR
(`src-tauri/src/managers/http_asr_client.rs`, 878 lines today, up from whatever
it was when the plan called it "the template" — still the right shape to copy).
Clicky's headless companion (`leanring-buddyApp.swift:5`) already documents the
same contract in its own header comment: _"Headless companion app. No dock icon,
no main window, no menu bar panel — it runs the push-to-talk voice pipeline and
cursor overlay in the background, driven over a local HTTP server by a separate
app."_ — i.e. someone has already written Phase 1's intent into the file's own
doc comment.

**STALE/ALREADY DONE** — the "deleted from Clicky" line-count table (~3,150
lines across `MenuBarPanelManager.swift`, `CompanionPanelView.swift`, and the
transcription-provider stack) is half-executed:

| File                                             | Plan says                                   | On disk today                                   |
| ------------------------------------------------ | ------------------------------------------- | ----------------------------------------------- |
| `MenuBarPanelManager.swift`                      | delete (part of ~1,004 lines w/ panel view) | **GONE** — not found anywhere in `clicky-astro` |
| `CompanionPanelView.swift`                       | delete                                      | **GONE** — not found anywhere in `clicky-astro` |
| `BuddyDictationManager.swift`                    | delete (866 lines)                          | **STILL PRESENT**, 866 lines, unchanged         |
| `AssemblyAIStreamingTranscriptionProvider.swift` | delete (478 lines)                          | **STILL PRESENT**, 478 lines                    |
| `OpenAIAudioTranscriptionProvider.swift`         | delete (317 lines)                          | **STILL PRESENT**, 317 lines                    |
| `AppleSpeechTranscriptionProvider.swift`         | delete (147 lines)                          | **STILL PRESENT**, 147 lines                    |
| `GlobalPushToTalkShortcutMonitor.swift`          | delete (132 lines)                          | **STILL PRESENT**, 132 lines                    |
| `BuddyTranscriptionProvider.swift`               | delete (~104 of the ~208 combined)          | **STILL PRESENT**, 100 lines                    |
| `BuddyAudioConversionSupport.swift`              | delete (~104 of the ~208 combined)          | **STILL PRESENT**, 108 lines                    |

So the panel is gone and the app is already headless in spirit
(`leanring_buddyApp.swift` has no panel wiring, `LSUIElement=true` is set — see
below), but the **input stack the plan wanted deleted (2,148 lines) is still
there and still presumably live**, since `BuddyDictationManager` etc. haven't
been stripped from `leanring_buddyApp.swift`/`CompanionManager.swift` call
sites (not exhaustively traced here — that's an implementation-card question,
out of scope for this doc).

**Verified safe** claim about the overlay/panel dependency direction:
**UNVERIFIABLE from a static pass without the deleted files** — moot now since
the panel files are already gone; can't re-check the historical dependency
direction the plan describes without `git log -p` archaeology, which wasn't
run (out of scope for this card).

## Critical files — corrected

**Clicky** (`clicky-astro/leanring-buddy/`)

- `CompanionManager.swift` — **CORRECTED**: `sendTranscriptToClaudeWithScreenshot(transcript:)` is private, but at **`:748`**, not `:606` (file has grown to 1,188 lines). Confirmed still `private` (`leanring-buddy/CompanionManager.swift:748`).
- `leanring_buddyApp.swift` — **STALE/ALREADY DONE**: this file no longer has "panel refs at :32, :48, :63" — the panel is gone entirely (114 lines total today; no `Panel` symbol anywhere in the file). It now documents the headless contract in its own header comment (`:5`) and wires `CompanionHTTPServer` directly (`:38`, `:70`).
- `CompanionVisionModelClient.swift` / `LocalModelAPI.swift` / `LocalModelServerManager.swift` — **VERIFIED**, all three present, unchanged claim ("model backend is already swappable and already spawns/adopts a local server").
- `ElevenLabsTTSClient.swift` — **VERIFIED**: still `final class ElevenLabsTTSClient` (`:14`), no protocol. Phase 4 claim holds.
- `Info.plist` — **VERIFIED**: config still read via `AppBundleConfiguration.stringValue(forKey:)` pattern; confirmed keys present (`CompanionHTTPServerPort`, `CompanionModelProvider`, `LocalModel*`, `LSUIElement`).

**Astro** (now `astro_dict_ally/`, not `handy-gemma/`)

- `src-tauri/src/managers/http_asr_client.rs` — **VERIFIED**, 878 lines, still the template.
- `src-tauri/src/lib.rs` — **VERIFIED**: `initialize_core_logic()` at `:152`, `collect_commands![` at `:673`, `collect_events![` at `:800`.
- `src-tauri/src/settings.rs` — **VERIFIED**: `#[serde(default = "…")]` pattern present throughout.
- `src-tauri/src/shortcut/mod.rs` — **VERIFIED**: `#[tauri::command] #[specta::specta]` pattern present.
- `src/stores/settingsStore.ts` — **VERIFIED**: `settingUpdaters` map at `:76`.
- `src/components/Sidebar.tsx` — **VERIFIED**: `SECTIONS_CONFIG` at `:45`.
- `src/components/settings/index.ts` — **VERIFIED**, present, but see Phase 2 note: no Clicky-specific export lives here.

## Phase 0 — repo hygiene

**STALE/ALREADY DONE**, with one live regression:

- `gh` is installed and was authed as `astroanand-6e` — **CORRECTED**: `gh auth status` today reports the keyring token is **invalid**:
  ```
  X Failed to log in to github.com account astroanand-6e (keyring)
  - The token in keyring is invalid.
  - To re-authenticate, run: gh auth refresh -h github.com
  ```
  This needs one interactive `gh auth refresh -h github.com` from a human (browser flow) before any `gh`-driven step (PR opening, etc.) will work. Not something this worker can fix.
- Astro's origin — **STALE/DONE**: already `git@github.com:astroanand-6e/astro-dict-ally.git`, and `upstream` already points at `https://github.com/cjpais/Handy.git`. The `git remote set-url`/`git remote add upstream` commands in the plan are no-ops today.
- "108 uncommitted files in `handy-gemma`, 9 in `clicky-astro`" — **STALE/DONE**: both repos are clean (`git status --porcelain` empty in both) and both are many commits deep, not "a shallow single-commit fork." The `feat/astro-rebrand` / `feat/local-model-backend` branch instruction is moot; `clicky-astro` is already on `feature/local-model-backend` (name differs slightly — plan said `feat/`, actual is `feature/`).

## Phase 1 — Clicky goes headless

**Mostly done, diverged from the plan's exact shape.** What's actually there:

1. **Delete the panel + input stack.**
   - Panel deletion: **DONE** (`MenuBarPanelManager.swift`, `CompanionPanelView.swift` both absent).
   - Input-stack deletion: **NOT DONE** — all seven files listed above (2,148 lines) are still present and were not stripped from `leanring_buddyApp.swift`/`CompanionManager.swift`. This remains a real, startable implementation task.
   - `CompanionManager`, overlay, `CompanionScreenCaptureUtility` (132 lines, verified), `ElementLocationDetector.swift` (335 lines, verified present) are all kept, matching the plan.

2. **Expose the pipeline.** **NOT DONE** — `sendTranscriptToClaudeWithScreenshot` is still `private` (`CompanionManager.swift:748`). No public `handleTranscript(_:)` wrapper found anywhere in the file. This is still an open, startable task.

3. **Add an HTTP control server using `Network.framework`.** **DONE, but under a different name and route set than the plan specifies.** The file is `CompanionHTTPServer.swift` (587 lines, not `CompanionControlServer.swift`), uses `NWListener` (verified, `:19` imports `Network`), and binds `127.0.0.1` only (verified in its own doc comments). **CORRECTED — routes**:

   | Plan's route        | Actual route today                                                       | Notes                                                                                                                                                     |
   | ------------------- | ------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
   | `GET /health`       | `GET /health` (`:224`)                                                   | **VERIFIED**, matches                                                                                                                                     |
   | `GET /state`        | `GET /state` (`:229`)                                                    | **VERIFIED**, matches                                                                                                                                     |
   | `POST /transcript`  | `POST /ask` (`:236`)                                                     | **CORRECTED** — different name, same shape: takes `{"prompt": "..."}`, runs screenshot+model pipeline                                                     |
   | `POST /screenshot`  | `GET /capture` (`:232`)                                                  | **CORRECTED** — different verb _and_ name; returns labeled base64 JPEGs, same purpose                                                                     |
   | `POST /overlay`     | `POST /point` (`:239`)                                                   | **CORRECTED** — narrower: takes `{x,y,label,screen}` and points; no separate show/hide overlay verb found                                                 |
   | `GET /events` (SSE) | **not found**                                                            | **STALE/gap** — no SSE endpoint exists; state is currently poll-only via `GET /state`                                                                     |
   | _(none planned)_    | `POST /permissions/request`, `GET/POST /config` (`:242`, `:245`, `:248`) | extra routes beyond the plan — permission-prompting and runtime provider switching (`local`/`claude`/`gemini`/`openai`), which the plan didn't anticipate |

   Port: **CORRECTED** — Info.plist key is `CompanionHTTPServerPort` as planned, but the **default is `5555`**, not `5757` (`CompanionHTTPServer.swift:62`, `Info.plist:6`). Whoever writes Astro's `clicky_client.rs` (see Phase 2 — already done) needs to know it's `5555`, and indeed the Astro-side `default_clicky_base_url()` should be checked against this before trusting either in isolation.

4. **`LSUIElement` + bundle id.** **VERIFIED, done**: `Info.plist:9` sets `LSUIElement = true`; `PRODUCT_BUNDLE_IDENTIFIER = com.anand.astro.hands` confirmed in `leanring-buddy.xcodeproj/project.pbxproj` (4 occurrences, main target + 2 test targets, all correctly namespaced e.g. `com.anand.astro.hands.Tests`).

## Phase 2 — Astro drives Clicky

**Mostly done, diverged in the frontend's shape only.**

1. **`clicky_client.rs`** — **DONE**, and it's a close mirror of the plan's spec: `src-tauri/src/managers/clicky_client.rs` (208 lines) has `Arc<Mutex<Option<Child>>>` (`:47`), `ensure_running()` that presumably health-checks first (`:130`, name matches plan exactly), a `Drop` impl that kills the tracked child (`:169`, `:176`), `health_check()` (`:60`), plus **extras beyond the plan**: `fetch_state()` (`:85`) and `request_permissions()` (`:107`) — these map onto Clicky's `GET /state` and `POST /permissions/request` routes, so the Rust and Swift sides already agree with each other even where they disagree with the plan.
2. **Settings** — **DONE**: `settings.rs` has `clicky_enabled`, `clicky_base_url`, `clicky_autostart_command`, `clicky_autostart_cwd` exactly as specified, **plus** `clicky_orchestrator` (not in the plan) — likely the `local|claude|gemini|openai` provider selector surfaced via `POST /config`.
3. **Commands + registration** — **DONE**: seven `clicky_*`/`change_clicky_*` commands registered in `collect_commands![` (`lib.rs:729-737`); `ClickyClient` is `app_handle.manage()`d in `initialize_core_logic()` (`lib.rs:188-205`), including adopt-or-spawn-at-launch logic gated on `clicky_enabled` (`lib.rs:208-222`) — this is the exact discipline the plan asked for.
4. **Sidebar section / settings UI** — **CORRECTED, not a gap**: there is no `src/components/settings/clicky/ClickySettings.tsx` and no Clicky-specific export in `settings/index.ts` as the plan specified. Instead, the Clicky toggle lives inside **`src/components/settings/agent/AgentSettings.tsx`** alongside onboarding flows (`src/components/onboarding/OrchestratorOnboarding.tsx`, `src/components/onboarding/AgentOnboarding.tsx`). A `Sidebar.tsx:87-88` code comment confirms this was a deliberate fix, not an oversight: _"its own enable toggle. Gating it on clicky_enabled hid the only control that can set clicky_enabled, so the agent could never be turned on."_ — i.e. someone tried the plan's literal shape (a section gated on the very setting it's meant to control), hit the chicken-and-egg bug, and folded Clicky into the existing "agent" settings surface instead. `settingUpdaters` in `settingsStore.ts:169-178` has all five `clicky_*` updaters wired.
5. **Wire the loop** (route non-dictation utterances to `/transcript` instead of pasting) — **UNVERIFIABLE without deeper trace**: not confirmed whether Astro's transcription-complete path actually branches to Clicky yet; the plumbing (client, commands, settings) is there but this specific call site wasn't located in this pass. Flag as open/needs-check, not confirmed-done.
6. **`ClickyStateEvent`** — **NOT FOUND**: no `tauri_specta::Event` deriving type named `ClickyStateEvent` located, and no SSE source exists on the Swift side yet (see Phase 1.3 gap) to feed it. Genuinely open.

## Phase 3 — the eye

**VERIFIED, done, per the plan's own claim.** `~/Github_project_portfolio/astro-screeneye` exists (`Package.swift` confirms an executable target `screeneye`), and its `Sources/screeneye/main.swift` explicitly documents itself as ported from `clicky-astro/leanring-buddy/CompanionScreenCaptureUtility.swift`. The plan's Phase-1 screenshot route now maps to `GET /capture` (see Phase 1.3 correction above) rather than `POST /screenshot`, but the underlying capability is live. The specific token/latency numbers (978 tokens, 1.68s/0.43s) are **UNVERIFIABLE** in this pass — would require running the local Qwen model, out of scope for a docs card.

## Phase 4 — TTS

**Startable now, unchanged from the plan.**

1. `CompanionTTSClient` protocol extraction — **NOT DONE**, `ElevenLabsTTSClient` verified still a bare `final class` (see Critical Files above). Task as-written is accurate and ready to start.
2. Worker deploy — **UNVERIFIABLE / requires a human**: `clicky-astro/worker/` directory exists (confirmed in the repo's top-level listing) but its deploy state (secrets set, `wrangler deploy` run) wasn't checked — needs Cloudflare account access, out of scope here. The placeholder is **VERIFIED still in place**: `CompanionManager.swift:73` — `private static let workerBaseURL = "https://your-worker-name.your-subdomain.workers.dev"` — line number matches the plan exactly.
3. `KokoroTTSClient` stub / Chatterbox note — **NOT FOUND**, no Kokoro or Chatterbox references anywhere in `clicky-astro`. Task as-written is accurate and ready to start. (The referenced `Full-Cast Audiobook Pipeline` note wasn't located on disk in this pass — treat that pointer as **UNVERIFIABLE**.)

## Phase 5 — computer use (gated, do last)

**VERIFIED, gate still applies, nothing has changed.** `clicky-astro/skills/cua-driver/` has exactly 5 files as claimed: `SKILL.md` (810 lines — matches the plan's line count exactly), `TESTS.md` (232), `WEB_APPS.md` (379), `README.md` (89), `RECORDING.md` (35). No `ClickyComputerUseRuntime` binary found anywhere under `clicky-astro` (**VERIFIED** "was not copied" claim). The token-budget gate (~59,400 vs. 16,384-token context) is **UNVERIFIABLE** without re-running the token count, but the underlying file sizes that justify it are confirmed unchanged. Upstream `Cua` (`github.com/trycua/cua`) wasn't independently checked (network fetch, out of scope) — treat "the open path is upstream Cua" as **UNVERIFIABLE, not re-confirmed**.

Note: `~/Github_project_portfolio/wispr-local/ASTRO-TOWERS-PLAN.md` is the file Phase 2.5 means by "`ASTRO-TOWERS-PLAN.md` §1" — the plan didn't give a path; this one does. **VERIFIED** to exist at that path; its §1 content wasn't re-read for this card (out of scope — this card is about the Clicky plan, not the Towers plan).

## Verification steps (unchanged from original — still the right checklist)

Not re-run in this pass (this is a docs/verification card, not an implementation
or QA card), but nothing here needed correcting — the steps are still meaningful
against the current repo shape, modulo the route-name corrections in Phase 1.3
above (e.g. step 1's `POST /transcript` should now read `POST /ask`, and the
`/health` check is unchanged).

## What cannot run unattended — unchanged, one addition

All five bullets in the original still hold. One more to add given today's
finding: **`gh auth refresh -h github.com` is now itself a blocking interactive
step** (Phase 0), separate from the original `gh auth login` bullet — the token
that was once valid has since expired/invalidated.

## T-043 — Route reconciliation: `clicky_client.rs` vs. `CompanionHTTPServer.swift`

Read against the Swift source directly this pass (not just this doc's Phase 1.3
summary): `~/Github_project_portfolio/clicky-astro/leanring-buddy/CompanionHTTPServer.swift`
(587 lines, `NWListener`, `.loopback`-only, port from `CompanionHTTPServerPort`
Info.plist key, default `5555`) against
`src-tauri/src/managers/clicky_client.rs` (208 lines) and the `clicky_*` fields
in `src-tauri/src/settings.rs`.

**Verdict: the two sides already agree on every route the Rust side actually calls.** No auth on either side (loopback-only, `127.0.0.1`, no token/header checked by the Swift router). No Rust fix was needed; this section is docs-only.

| Route                  | Method                            | Swift handler                                                                         | Request body                                     | Response body                                                                                                                                                   | Rust caller                                                                                                                                              | Agreement                                                                                                                                                                                                                                                     |
| ---------------------- | --------------------------------- | ------------------------------------------------------------------------------------- | ------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `/health`              | GET                               | `route():224` → literal 200                                                           | none                                             | `{"status":"ok"}`                                                                                                                                               | `ClickyClient::health_check` (`clicky_client.rs:60`) — GETs, only checks `error_for_status()`, ignores body                                              | **AGREE** — Rust doesn't need the body shape since it only checks the status code                                                                                                                                                                             |
| `/state`               | GET                               | `handleStateRequest` (`:260`)                                                         | none                                             | `{"voiceState","hasAccessibilityPermission","hasScreenRecordingPermission","hasMicrophonePermission","hasScreenContentPermission"}` (all top-level, no nesting) | `ClickyClient::fetch_state` (`clicky_client.rs:85`) → deserializes into `ClickyState` with `#[serde(rename_all = "camelCase")]` and matching field names | **AGREE** — every JSON key the Swift side sends has a matching Rust field; serde matches by name, so the two sides' differing field _order_ (Swift: voice/access/recording/mic/content; Rust struct: voice/access/recording/content/mic) is irrelevant        |
| `/permissions/request` | POST                              | `handlePermissionRequest` (`:371`)                                                    | none                                             | `{"requested":true,"hasScreenContentPermission":…,"hint":"…"}`                                                                                                  | `ClickyClient::request_permissions` (`clicky_client.rs:107`) — POSTs, only checks `error_for_status()`, ignores body                                     | **AGREE**                                                                                                                                                                                                                                                     |
| `/capture`             | GET (`?cursorOnly=true` optional) | `handleCaptureRequest` (`:285`)                                                       | none                                             | `{"captures":[{"label","isCursorScreen","screenshotWidthInPixels","screenshotHeightInPixels","imageBase64Jpeg"}]}`                                              | **not called from Rust**                                                                                                                                 | **N/A — not a mismatch.** No Rust method targets `/capture` at all; nothing to reconcile because nothing exists to disagree. Wiring this is the pre-existing open item ("wire the loop") already tracked in Phase 2 item 5 above, not a route-name/shape bug. |
| `/ask`                 | POST                              | `handleAskRequest` (`:320`), body `{"prompt":"..."}`                                  | `{"prompt":"..."}`                               | `{"text":"...","durationSeconds":…}`                                                                                                                            | **not called from Rust**                                                                                                                                 | **N/A — not a mismatch**, same reasoning as `/capture`                                                                                                                                                                                                        |
| `/point`               | POST                              | `handlePointRequest` (`:390`), body `{"x","y","label","screen"}`                      | `{"x":n,"y":n,"label":"...","screen":n}`         | `{"status":"ok"}`                                                                                                                                               | **not called from Rust**                                                                                                                                 | **N/A — not a mismatch**, same reasoning                                                                                                                                                                                                                      |
| `/config`              | GET / POST                        | `handleGetConfigRequest`/`handlePostConfigRequest` (`:425`, `:445`)                   | POST: `{"provider"?,"localPresetId"?,"apiKey"?}` | `{"provider","localPresetId","availablePresets","hasStoredApiKey"}`                                                                                             | **not called from Rust** — `clicky_orchestrator` setting is local-only/descriptive (per settings.rs comment, `settings.rs:455-458`)                      | **N/A — not a mismatch**, intentional per existing code comment, not a gap this card addresses                                                                                                                                                                |
| Port                   | —                                 | `CompanionHTTPServer.swift:62` — Info.plist `CompanionHTTPServerPort`, default `5555` | —                                                | —                                                                                                                                                               | `settings.rs:622-624` — `default_clicky_base_url() = "http://127.0.0.1:5555"`                                                                            | **AGREE** — already `5555` on both sides, not `5757` as the original plan assumed                                                                                                                                                                             |

**Why no Rust changes were made:** every route `clicky_client.rs` actually
calls (`/health`, `/state`, `/permissions/request`) already matches the Swift
server's method, path, request shape, and response shape exactly, including
the port. The three routes Rust doesn't call yet (`/ask`, `/capture`,
`/point`) aren't disagreements to fix — they're unimplemented callers, which
is the pre-existing "wire the loop" gap this doc's Phase 2 item 5 and the
"Open questions" section already flag as open, separate work. Adding new
Rust methods to call them would be new functionality, not a reconciliation
fix, and is out of this card's scope.

`cargo check` (from `src-tauri/`, with the repo's existing
`HANDY_FORCE_AI_STUB=1` escape hatch — this machine's Xcode/SDK Swift version
mismatch makes the real `apple_intelligence.swift` bridge fail to compile
regardless of this card's changes, unrelated to Clicky) passes clean, 5
pre-existing warnings only, no errors.

## Open questions for god (not decided by this worker)

1. **Fork choice**: is `openclicky` meant to eventually replace `clicky-astro` as the Swift codebase this integration builds from, or are they intentionally separate lineages? This changes which ~2,000+ lines of dead input-stack code are worth deleting and where.
2. **Route-name drift**: ~~should Astro's `clicky_client.rs` (already written) be reconciled against Clicky's actual routes~~ — **RESOLVED by T-043** (see the "Route reconciliation" section above): the two sides already agree on every route Rust actually calls (`/health`, `/state`, `/permissions/request`, port `5555`); no Rust fix was needed. `/ask`, `/capture`, `/point` remain unwired from the Rust side — that's the "wire the loop" gap in Phase 2 item 5, not a route mismatch.
3. **SSE `/events` + `ClickyStateEvent`**: genuinely unbuilt on both sides; confirm this is still wanted before someone starts it, since the poll-based `GET /state` path may already be sufficient in practice.
