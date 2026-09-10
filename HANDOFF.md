# Astro — Session Handoff / Context File

**Written 2026-08-30.** Purpose: hand this project to a fresh Claude Code agent (or a new
teammate) with enough verified context to keep building without re-deriving anything.

**How to read this.** Everything under "Verified" was checked by running a command or reading
code on 2026-08-30. Everything under "Claimed" comes from notes written earlier and has _not_
been re-verified — treat it as a lead, not a fact. Where an earlier note is now stale, it says
so explicitly.

**Updated 2026-09-01.** §2 and §9 were re-verified against `astro` @ `4281903` and corrected.
Four of the seven defects are now fixed and are marked ✅ FIXED rather than deleted, so that a
reader who was handed the old text can see what changed and why. One new defect (§9.9) was found
by finally running `server/setup.sh` end to end. The same Verified/Claimed discipline applies to
the update: each ✅ says what was run to check it, and claims that were _not_ re-checked still say
so.

**First thing to do:** read [§9 Known defects](#9-known-defects--verified-2026-08-30). The live
ones are §9.4, §9.7, §9.8 and the new §9.9; §9.2 also carries a live _warning_ about
`origin/rishi` even though the original defect is fixed.

---

## 1. What Astro is

Push-to-talk dictation that keeps **code-switching** intact. Hold `option+space`, speak Hindi
and English in one sentence, and the text lands at the cursor — Hindi in Devanagari, English in
Latin, as spoken:

```
Paneer stock में available है, या नहीं confirm करो।
```

Everything runs on-device. No audio leaves the machine. That claim is the pitch, and it is a
hard constraint (see §11).

A fork of [Handy](https://github.com/cjpais/Handy) (CJ Pais, MIT), rebuilt around a
code-switched ASR backend. Upstream's README is kept at `README.upstream.md`.

### The longer goal

A dictation app that is **also a harness** — you talk to it, and it sets up and carries out
tasks with the precision Claude Code has on a repo, except the repo is your machine.

| borrows from | what                                     | why that one                                   |
| ------------ | ---------------------------------------- | ---------------------------------------------- |
| Handy        | ASR shell, model catalog, push-to-talk   | already solved cross-platform model management |
| OpenClicky   | UI language — overlay, captions, pets    | it is the part that feels good to use          |
| Clicky / CUA | how vision drives clicking (set-of-mark) | see below                                      |
| Claude Code  | the agent loop — tools, multi-step work  | the bar for "actually finished the task"       |

The backend is a harness, not an app with features bolted on. OpenClicky supplies the _look_,
not the architecture.

**The vision loop (set-of-mark prompting)** — noticed while using Aside browser:

```
screenshot → detect interactive elements → render numbered, labelled bounding boxes
          → ask the VLM "which label?" (not "which pixel?") → click that box
```

The model picks **a label**, not a coordinate. Asking a VLM for raw coordinates fails
constantly; choosing among labelled candidates is a far easier question, and the labels come
from something deterministic.

_Unsettled:_ where the boxes come from. The macOS **accessibility tree** gives element bounds
and roles for free, with no detection error, and works when a window is partly occluded.
Visual marking is the fallback for apps that expose nothing. Probably both, AX tree first.

**One ASR, three consumers** — dictation, talking to the VLM, and talking to the LLM are one
pipeline with three sinks, not three voice paths that resemble each other.

### The privacy boundary — a contract, not a preference

From `Astro — Unified Harness.md`. Read this before building anything that touches the network.

```
FACE ─ astronaut avatar + chosen voice/accent
  │
ORCHESTRATOR (BYOK) ─ routes intent → tool.  CLOUD KEYS LIVE HERE, AND NOWHERE ELSE.
  │
  ├── EARS    (ASR, on-device)
  ├── VOICE   (TTS, on-device)
  ├── CODING  (agent)
  ├── HANDS   (Clicky-style computer use)
  └── BROWSER (Aside-class)

════════ audio never crosses this line ════════
```

1. **Audio never leaves the device.** Capture, VAD and ASR are on-device, always. This is the
   marketing claim; breaking it breaks the product.
2. **The dictation path is fully local** — transcript → `script_normalizer.py` → paste, no
   network call anywhere.
3. **BYOK keys apply to the orchestrator layer only** (agent reasoning, coding, computer use).
   Off by default, per-tool opt-in, with a visible in-app indicator.

**The metric is currently failing, and the notes say so honestly:** STT ✅ local · reasoning ❌
Claude Haiku (subscription) · TTS ❌ all cloud. "Zero required cloud calls for the core loop"
is not met today. Local TTS is the single highest-value item against the project's own stated
differentiator.

### The asset nobody else has

**D3 triples: `(prior_script, spoken_command, edited_script)`.**

Code-switch ASR fine-tunes are table stakes — Srota already sits around 15.85% WER. What does
not exist anywhere is a corpus of _voice edits to existing text_. An "edit my previous script"
feature collects it as a side effect of normal use, needs no training to be useful, and is
just context. Three other shared artifacts are meant to be built once and used by both the
dictation and audiobook tracks: a versioned lexicon module (token → IPA), the Hinglish/Gujlish
eval corpus (ASR eval set now, TTS training seed later), and a content-addressed manifest
pattern so datasets and checkpoints trace to exact data + weights.

### Where this is going commercially

Near-term vehicle: **IDEA Venture Lab (Northeastern)**. A candidate pivot noted but explicitly
deferred: YC's tutor / Primer RFS — a patient tutor speaking a student's _actual_ mixed
language, on-device, is a real wedge and genuinely adjacent to the code-switch work. The note
also records the counter-argument: _pivoting before shipping is the mechanism by which shipping
never happens._

**Model story:** local first, subscription as an accelerant. Bringing your own Claude/ChatGPT
subscription is not a fallback for weak local models — it is the fast path, and what makes
background agents practical. Local models do not have to be good at everything; trained
narrowly they are plausibly good enough for launching apps by voice, disk housekeeping, file
ops, window management. The wedge is: _give your machine a command and go do something else._

---

## 2. Current state — verified 2026-08-30

|                          | state                                                                                             |
| ------------------------ | ------------------------------------------------------------------------------------------------- |
| Working dir              | `~/Github_project_portfolio/astro_dict_ally` (renamed from `handy-gemma`)                         |
| Repo                     | `git@github.com:astroanand-6e/astro-dict-ally.git` — **public**                                   |
| Active branch            | `astro` @ `4281903` (was `0bc6061` on 2026-08-30; 9 commits since)                                |
| Default branch on GitHub | `main` (⚠ still points at upstream Handy — see §9.4)                                             |
| Other remote branches    | `handy-gemma` (old name), `rishi` (teammate), `main`                                              |
| Upstream remote          | `https://github.com/cjpais/Handy.git`                                                             |
| Clone depth              | **shallow** (`.git/shallow` present) — `main` has exactly 1 commit, `astro` has 34                |
| App installed            | `/Applications/Astro.app`, running, pid alive                                                     |
| Installed executable     | `Contents/MacOS/Astro` ✅ — rebuilt since; `CFBundleExecutable = Astro` (§9.3)                    |
| Installed signature      | `Apple Development: anandthakkar2208@gmail.com (BA23N3SZ37)`, Team `G8U744K8LN`, hardened runtime |
| Bundle id                | `com.anand.astro`                                                                                 |
| Version label in tray    | `astro_alpha0.01` (`src-tauri/src/tray.rs:182`)                                                   |
| App data dir             | `~/Library/Application Support/com.anand.astro/`                                                  |
| History DB               | `history.db`, `user_version = 7`, **621 rows** (2026-09-01)                                       |
| Recordings on disk       | **621** WAVs — a clean paired corpus (see §8)                                                     |
| Rust LOC                 | 25,952 across `src-tauri/src`                                                                     |
| TS/TSX LOC               | 15,824 across `src`                                                                               |
| Model catalog            | 67 models in `src-tauri/src/catalog/catalog.json`                                                 |

### Live settings (`~/Library/Application Support/com.anand.astro/settings_store.json`)

| key                          | value                                                                                                            |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `selected_model`             | `astro-codeswitch-http`                                                                                          |
| `http_asr_base_url`          | `http://127.0.0.1:8766`                                                                                          |
| `http_asr_autostart_command` | `/Users/anand/miniconda3/envs/wispr/bin/python -m uvicorn wispr.asr.serve_http:app --host 127.0.0.1 --port 8766` |
| `http_asr_autostart_cwd`     | `/Users/anand/Github_project_portfolio/wispr-local`                                                              |
| `http_asr_backends`          | **absent from the store** — will be populated from defaults on next load                                         |
| bindings                     | `transcribe` = `option+space`, `transcribe_with_post_process` = `option+shift+space`, `cancel` = `escape`        |
| `model_unload_timeout`       | `hour1`                                                                                                          |
| `post_process_enabled`       | false                                                                                                            |

⚠ **The dev machine's `settings_store.json` still points at the old `wispr-local` conda env**
(re-read 2026-09-01, unchanged). That is now only a stale _live setting_, not a code defect: the
in-repo server has since been set up and started from a clean checkout (§9.1), and
`server/.venv/` exists at the repo root. Selecting the code-switch model on a fresh profile now
uses the in-repo defaults.

### Hardware

|           |                                                                                                           |
| --------- | --------------------------------------------------------------------------------------------------------- |
| Primary   | **MacBook Pro M5 Pro, 48 GB unified** — inference + analysis. All benchmarks in §6 are from this machine. |
| Secondary | **RTX 5060 Ti 16 GB** — training + CUDA render                                                            |
| Teammate  | **M4 MacBook** (branch `rishi`)                                                                           |

### Ports

| port  | process                                         | auth                                | state                                                                             |
| ----- | ----------------------------------------------- | ----------------------------------- | --------------------------------------------------------------------------------- |
| 8766  | ASR server (Python / MLX)                       | `x-wispr-token`, 0600 file          | ✅ live                                                                           |
| 32123 | OpenClicky control bridge (Swift)               | `x-openclicky-token`, constant-time | shipped, fail-closed — **paused repo**                                            |
| 32124 | `llama-server` (LFM2.5-2.6B GGUF)               | none — local-only, no secrets       | used for agent experiments                                                        |
| 5555  | astro-hands helper                              | —                                   | ❌ **dead**; app deleted. `clicky_enabled` still true in settings and points here |
| _new_ | Astro model API (`GET /models`, `POST /select`) | `x-astro-token`                     | 🔴 designed, not built                                                            |

**One rule, from the wiring note:** every hop across a process boundary carries a token.
Loopback is not access control — every process on the machine can reach `127.0.0.1`, and these
endpoints carry microphone audio and its transcripts.

### Sibling repos

```
~/Github_project_portfolio/
  astro_dict_ally/   ← this repo. The app.                    branch astro
  wispr-local/       ASR research + original serve_http.       branch main, 35 uncommitted files
  openclicky/        Swift companion fork (sources in cursor-buddy/).
                     branch main, 26 uncommitted files. PAUSED — kept as reference only.
  clicky-astro/      old fork, superseded, dead.
```

---

## 2b. Timeline — how it got here

| date            | event                                                                                                                                                                                               | status                        |
| --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------- |
| 2026-07-20      | LibriSpeech WER benchmark, 40 clips. Gemma 4 12B dropped — E4B beat it (`f4b1d0f`)                                                                                                                  | ✅                            |
| 2026-07-21      | Model policy locked: Parakeet primary ASR, Qwen3-30B-A3B brain, MLX not Ollama                                                                                                                      | later overtaken               |
| 2026-07-30      | Chose `cjpais/Handy` (MIT, Rust+Tauri) over a bespoke Swift app — Handy had already solved cross-device model management                                                                            | ✅                            |
| 2026-08-03      | Research settles on Qwen3-ASR-1.7B + normalizer, zero fine-tuning                                                                                                                                   | a decision, never the runtime |
| 2026-08-06      | **Project renamed Jarvis → Astro.** Bundle id `com.anand.handygemma` → `com.anand.astro` (settings + permissions reset, accepted)                                                                   | ✅                            |
| 2026-08-11      | Rebrand lands: local HTTP ASR backend, Clicky helper management, ~45 ms app-launch fast path                                                                                                        | ✅                            |
| 2026-08-12      | Signed with a stable identity so TCC grants survive rebuilds — ad-hoc signing had been silently resetting permissions every build                                                                   | ✅ (regressed, §9.5)          |
| 2026-08-15      | YC Expo deadline                                                                                                                                                                                    | passed                        |
| 2026-08-21      | Agent session store + Activity audit trail                                                                                                                                                          | ✅                            |
| 2026-08-22 → 28 | The OpenClicky detour, then **reversed** (§7)                                                                                                                                                       | 🔄                            |
| 2026-08-23      | Locked: keep `astro-codeswitch-http` / Gemma E4B 4-bit. "It works, and it is the dictation path; nothing displaces it until measured against it."                                                   | current                       |
| 2026-08-24      | Corrected: **MLX for direct inference only** — the agent path needs GGUF/llama.cpp (§7). Clicky via OpenClicky (Jason Kneen, MIT), not Farzaa's. TTS: AVSpeechSynthesizer first, Chatterbox second. | locked                        |
| 2026-08-29      | Directory renamed `handy-gemma` → `astro_dict_ally`; repo renamed; README rewritten; 18 commits scrubbed of AI attribution and force-pushed                                                         | ✅                            |
| 2026-08-30      | ASR server brought into the repo; HTTP ASR backends made pluggable; tray load/unload fixed; signing identity removed; `mainBinaryName` set                                                          | ✅ pushed, **unbuilt**        |

---

## 3. How dictation actually flows

```
option + space (hold)
   ↓  global hotkey — rdev / handy-keys
Astro.app · com.anand.astro · Tauri 2 + Rust
   ↓  Silero VAD (silero_vad_v4.onnx) trims silence
   ↓  POST /transcribe  (multipart WAV)  +  header x-wispr-token
127.0.0.1:8766 · uvicorn · FastAPI ASR server
   ↓
gemma-4-e4b, decoder quantized to 4-bit · MLX · Metal
   ↓  {"text": "..."}
paste at cursor  (paste_method: CtrlV)
```

**Batch, not streaming.** `POST /transcribe` takes a complete WAV. There is no WebSocket
endpoint, so text appears on key release, never during the hold. This is the main UX gap
versus Wispr Flow.

---

## 4. Rust backend map

All references are `file:line` on branch `astro` @ `0bc6061`.

### 4.1 Entry point — `src-tauri/src/lib.rs`

- `run(cli_args: CliArgs)` @ 664. Builds the specta command/event schema @ 672–804.
- `initialize_core_logic(app_handle)` @ 152–412 constructs managers in this order:
  1. `ModelManager::new()` @ 161
  2. `TranscriptionManager::new()` @ 163–165 (receives the stream router @ 168)
  3. `AudioRecordingManager::new()` @ 167–169
  4. `HistoryManager::new()` @ 171–172
  5. `AgentStore::new()` @ 179–181 — **shares `history.db`**
  6. `ClickyClient::new()` @ 188–190, spawned on a thread @ 217–225
  - Registered into Tauri state @ 200–205; tray created @ 254–381; SIGUSR1/SIGUSR2 handlers @ 234–237.
- Specta events @ 799–804: `HistoryUpdatePayload`, `StreamTextEvent`, `StreamPhaseEvent`,
  `AgentSessionStatusEvent`.
- Setup hook @ 916–1046: headless mode (`--transcribe-file`, `--list-devices`,
  `--list-models`) constructs only ModelManager + TranscriptionManager and exits with a code
  @ 926–959. UI mode creates the window @ 963–976, allocates `TranscriptionCoordinator` @ 1002,
  starts the Secure Input monitor @ 1009, pre-warms GPU enumeration @ 1024–1026.
- Run events @ 1080–1092: on Exit, unloads the model to free Metal resources.
- Tray handlers @ 298–355: `settings`, `secure_input_warning`, `check_updates`,
  `copy_last_transcript`, `unload_model`, `load_model`, `cancel`, `quit`.

### 4.2 Settings — `src-tauri/src/settings.rs`

`AppSettings` @ 365–540, ~50 fields, every one with a serde default.
Store path: `settings_store.json` in the app data dir.

**HTTP ASR (the pluggable-backend seam):**

```rust
// settings.rs:140
pub struct HttpAsrBackend {
    pub id: String,          // also the model id the rest of the app selects on
    pub name: String,
    pub description: String,
    pub base_url: String,
    #[serde(default)] pub autostart_command: String,
    #[serde(default)] pub autostart_cwd: String,
    #[serde(default)] pub languages: Vec<String>,   // display only
}
```

| field                        | line | default                                                                                                               |
| ---------------------------- | ---- | --------------------------------------------------------------------------------------------------------------------- |
| `http_asr_base_url`          | 402  | `http://127.0.0.1:8766` (@546)                                                                                        |
| `http_asr_autostart_command` | 409  | `./server/.venv/bin/python -m uvicorn asr.serve_http:app --host 127.0.0.1 --port 8766` (@556) ⚠ **broken, see §9.1** |
| `http_asr_autostart_cwd`     | 414  | `""` (@564) ⚠                                                                                                        |
| `http_asr_backends`          | 419  | one entry, id `astro-codeswitch-http` (@569)                                                                          |

The three scalar `http_asr_*` fields are the **legacy single-backend path**, kept so an older
settings file still opens. `http_asr_backends` is the path to build on.

Other defaults worth knowing: `push_to_talk` true (376), `vad_enabled` true (534),
`overlay_style` `Live` on macOS / `None` on Linux (539), `paste_method` `CtrlV` on
macOS+Windows / `Direct` on Linux (473), `model_unload_timeout` `Min5` (465),
`keyboard_implementation` `HandyKeys` on macOS+Windows / `Tauri` on Linux (507),
`update_checks_enabled` **false** (388 — Astro has no update endpoint),
`selected_language` `auto` (455), `history_limit` 5 (469).

Default bindings @ 919–961: `transcribe` = Option+Space (macOS) / Ctrl+Space (Win+Linux),
`transcribe_with_post_process` = Option+Shift+Space.

### 4.3 Transcription — `managers/transcription.rs`, `transcription_coordinator.rs`

`EngineType` @ `managers/model.rs:27–44`:

```
TranscribeCpp | Parakeet | Moonshine | MoonshineStreaming
SenseVoice | GigaAM | Canary | Cohere | HttpAsr
```

`TranscribeCpp` is one variant covering the whole GGML/GGUF family (Whisper, Parakeet,
Voxtral, Qwen3-ASR, Nemotron, …) — the architecture is auto-detected from the file.
`HttpAsr` is always "downloaded": there is nothing for Astro to fetch.

Selection: `settings.selected_model` → `ModelManager.get_available_models()` (carries
`engine_type`) → `TranscriptionManager.load_model(id)` → a `LoadedEngine::*` variant @ 173–182.

Audio path: `AudioRecordingManager` captures 16 kHz f32 → `StreamRouter`
(`Arc<Mutex<Option<mpsc::Sender<StreamCmd>>>>` @ 111–167) → streaming worker thread.
`StreamCmd` @ 98–104 is `Feed(Vec<f32>)` / `Finalize(Sender<Option<String>>)` / `Cancel`.

`HttpAsr` dispatch @ 674–697: resolves the backend by `model_id` out of
`settings.http_asr_backends`, falling back to the legacy scalar fields when there is no match:

```rust
// transcription.rs:684
let (base_url, autostart_command, autostart_cwd) = match backend {
    Some(b) => (b.base_url, b.autostart_command, b.autostart_cwd),
    None    => (/* legacy scalars */),
};
// :697
client.ensure_running(&autostart_command, &autostart_cwd)?;
```

### 4.4 HTTP ASR client — `managers/http_asr_client.rs` (287 lines)

Deliberately engine-agnostic: **anything answering `GET /health` and `POST /transcribe` with a
WAV works** — mlx-vlm, a llama.cpp server, a remote box, something not written yet. Swapping
the model must not require rebuilding the app.

|                 |                                                                                                                       |
| --------------- | --------------------------------------------------------------------------------------------------------------------- |
| Auth header     | `x-wispr-token` (`ASR_TOKEN_HEADER` @ 47)                                                                             |
| Token file      | `~/Library/Application Support/com.anand.astro/asr-token`, mode **0600**, created before writing                      |
| Token value     | UUIDv4 simple hex, 128 CSPRNG bits, generated once                                                                    |
| Passed to child | `WISPR_HTTP_TOKEN_FILE` = the **path**, never the secret — a process environment is world-readable via `ps`           |
| Health          | `GET {base}/health`                                                                                                   |
| Transcribe      | `POST {base}/transcribe`, multipart, part `audio`, filename `audio.wav`, MIME `audio/wav`; response `{"text": "..."}` |
| Timeout         | 60 s (generous for cold model load)                                                                                   |
| Server log      | `/tmp/wispr_asr_server.log` (stdout+stderr)                                                                           |

`ensure_running(cmd, cwd)` @ 138–189: health-check first; if the command is empty it returns
the normal "not reachable" error rather than spawning; otherwise `sh -c` with `.current_dir(cwd)`,
then polls health for up to **90 s**. `Drop` @ 227–249 kills the child so the MLX model's
memory is actually freed — but only if this client spawned it.

### 4.5 Models — `managers/model.rs` (3,014 lines)

Discovery sources: bundled catalog (`catalog/catalog.json`, compiled in, 67 entries) → legacy
hardcoded Whisper ids → Hugging Face cache scan (`HF_HOME` or `~/.cache/huggingface/hub`) →
user-dropped custom models. **`settings.http_asr_backends` is looped over and each entry
becomes a `ModelInfo` with `engine_type = HttpAsr`** — this replaced a previously hardcoded
`astro-codeswitch-http` entry.

Download: `ModelSource::Url` (direct, SHA-256 verified) or `ModelSource::HuggingFace`
(hf-hub crate, shared cache, mirror fallbacks). Resumable via Range requests.
`managers/gguf_meta.rs` is a dependency-free GGUF header reader — metadata only, no tensors,
works on disk files and on HTTP Range-fetched headers.

Idle unload: `TranscriptionManager` watches last-activity and unloads after
`settings.model_unload_timeout`.

### 4.6 Shortcuts — `src-tauri/src/shortcut/`

Two implementations behind `settings.keyboard_implementation`: `handy_keys.rs` (low-level hook,
default on macOS/Windows) and `tauri_impl.rs` (`tauri-plugin-global-shortcut`). `init_shortcuts`
@ `mod.rs:34` falls back to Tauri if handy-keys fails @ 43–55.

Binding ids: `transcribe`, `transcribe_with_post_process`, `cancel`. `cancel` is registered
dynamically on record start (@60) and unregistered on stop (@73). `push_to_talk` true = hold,
false = toggle.

`secure_input.rs` polls `IsSecureEventInputEnabled()`; while macOS Secure Input is on it shadows
keyed shortcuts through Carbon (not blocked by secure input) and shows a tray warning.

### 4.7 Tray — `src-tauri/src/tray.rs` (440 lines)

States: `Idle` / `Recording` / `Transcribing`, each with light/dark/colored icons in
`src-tauri/resources/`.

Menu ids: `version` (disabled label, `astro_alpha0.01`), `settings`, `copy_last_transcript`,
`cancel` (recording state only), `model_select:{id}` (CheckMenuItem per downloaded model),
`load_model` **or** `unload_model` (one slot, chosen at build time @ 284–294), `quit`,
`secure_input_warning` (macOS, inserted at position 2 when active).

The load/unload toggle was a bug fix: the menu previously only ever showed "Unload Model",
including when nothing was loaded. `load_model` runs on `std::thread::spawn` because a cold
load takes seconds.

### 4.8 Persistence — `managers/history.rs`, `managers/agent_store.rs`

**One SQLite file, two managers, one migration list.** `history.db` in the app data dir,
versioned by the `user_version` pragma via `rusqlite_migration`. Current version: **7**
(verified). Tables: `transcription_history`, `agent_sessions`, `agent_messages`,
`agent_model_usage`, `sqlite_sequence`.

Migrations 1–4 are history (`transcription_history`, then `post_processed_text`,
`post_process_prompt`, `post_process_requested`). Migrations 5–7 are the agent store
(`agent_sessions`, `agent_messages`, `agent_model_usage` + index).

> **This was a real crash.** `AgentStore` pushed `user_version` to 7 while `HistoryManager`
> migrated with only 4 → `rusqlite_migration` returned `DatabaseTooFarAhead` → panic on the
> _second_ launch. An earlier diagnosis of "construction order fixes it" was **wrong** —
> ordering only protects the first run. The fix (`c3dc4b8`) was to share one list:
> `history.rs` now calls `crate::managers::agent_store::build_migrations()`.
> **If you add a migration to either manager, add it to that one shared list.**

Agent session status machine @ `agent_store.rs:139–173`: `queued → running|cancelled`,
`running → waiting|done|failed|cancelled`, `waiting → running|done|failed|cancelled`, terminal
states locked.

Recordings land in `{app_data}/recordings/` as `handy-<timestamp>.wav`, 16 kHz mono, pruned per
`settings.recording_retention_period`.

### 4.9 Everything else, one line each

| module                               | what it does                                                                                                                                                                   |
| ------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `actions.rs` (1,016)                 | `RecordingAction` / `TranscribeAction`; orchestrates audio → model → paste; emits phase events; cancellation polling every 25 ms                                               |
| `llm_client.rs` (485)                | post-processing against OpenAI / Anthropic / Groq / custom; structured output; reasoning disablement                                                                           |
| `clipboard.rs` (733)                 | paste via clipboard save+restore, keyboard chord, or direct typing; Linux typing tools; auto-submit key                                                                        |
| `paste_tx/` (macos 336, windows 613) | receipt-sequenced paste (debug-gated `reliable_paste`); macOS NSPasteboard promised provider                                                                                   |
| `overlay.rs` (762)                   | the island UI; macOS `tauri-nspanel`, Linux `gtk-layer-shell`, Windows plain WebviewWindow; consumes `StreamTextEvent`                                                         |
| `secure_input.rs` (660)              | macOS Secure Event Input detection + Carbon shadow shortcuts                                                                                                                   |
| `app_router.rs` (344)                | fast-path app launch by voice with **no model call** (~45 ms); prebuilt bundle-id table; falls back to LLM                                                                     |
| `catalog/` (276 + 119 KB json)       | bundled offline model list, mirrors, SHA-256                                                                                                                                   |
| `managers/clicky_client.rs` (208)    | HTTP client for the Clicky helper (screen capture / point / ask) — same spawn+Drop pattern as the ASR client                                                                   |
| `managers/gguf_meta.rs` (494)        | GGUF header parser, metadata only                                                                                                                                              |
| `audio_toolkit/`                     | cpal device enumeration, rubato resampling, Silero VAD ONNX                                                                                                                    |
| `portable.rs`                        | data-dir redirection for portable mode                                                                                                                                         |
| `apple_intelligence.rs`              | macOS ARM64 only; `SystemLanguageModel` for post-processing. **Needs full Xcode to compile for real** — `build.rs:428` detects CLT-only and falls back to stubs with a warning |

### 4.10 Frontend — `src/` (15,824 LOC)

React + TypeScript + Vite + Zustand. Settings sections: `general`, `models`, `history`,
`activity`, `agent`, `post-processing`, `advanced`, `debug`, `about`.
Largest files: `bindings.ts` (1,394, generated by tauri-specta),
`activity/ActivitySettings.tsx` (706), `stores/settingsStore.ts` (617).

⚠ **There is no UI anywhere for the HTTP ASR settings.** `grep -rn "ASR" src` returns only
generated `bindings.ts` comments, release notes, and unrelated i18n strings. See §9.1.

---

## 5. The ASR server — `server/` (in this repo since `c94e222`)

Brought in so a fresh clone works without the private `wispr-local` repo.

```
server/
  __init__.py
  setup.sh              creates server/.venv, refuses on non-Apple-Silicon, prints cwd
  requirements.txt      fastapi, uvicorn[standard], python-multipart, mlx-vlm,
                        transformers, numpy, huggingface_hub, indic-transliteration
  asr/
    serve_http.py       FastAPI app
    base.py             ASRAdapter interface
    registry.py         lazy backend lookup — NOT wispr.cli (that drags in
                        sounddevice/pynput/pyperclip, which a headless server never needs)
    gemma_backend.py    the adapters
    script_normalizer.py  deterministic Devanagari/Latin script policy
```

`server/.venv/` and `__pycache__` are gitignored (`.gitignore:55–57`).

### API

| endpoint           | auth            | returns                                                                                                           |
| ------------------ | --------------- | ----------------------------------------------------------------------------------------------------------------- |
| `GET /health`      | none            | `{"status": "ok"}` and nothing more — backend/mode are useful reconnaissance for anything scanning loopback ports |
| `GET /config`      | `x-wispr-token` | `{"backend": ..., "mode": ...}`                                                                                   |
| `POST /transcribe` | `x-wispr-token` | `{"text": "..."}`                                                                                                 |

Auth: `_load_token()` @ 32 **refuses to start without a token** — there is no insecure default
to fall into — and checks the file mode for group/world readability. Comparison uses
`hmac.compare_digest`, not `==`, because string equality short-circuits and leaks the secret a
byte at a time to anything that can time responses (@ 78–83).

### Backends (`registry.py`)

```
gemma-e4b-4bit  → GemmaE4B4bitAdapter   ← default
gemma-e4b       → GemmaE4BAdapter
gemma-e2b       → GemmaE2BAdapter
```

`GemmaE4B4bitAdapter` @ `gemma_backend.py:180`:

- `HF_REPO = "astroanand/astro-code-switch-0.5_7.9B"` — **public on Hugging Face**
- `ASTRO_CODESWITCH_LOCAL_DIR` points at a locally quantized copy and skips the download
- `WISPR_CODESWITCH_REPO` overrides the repo id
- otherwise `snapshot_download` fetches ~4.8 GB once into `~/.cache/huggingface`

---

## 6. The model, and the research behind it

### What ships

Gemma 4 E4B with the **decoder** quantized to 4-bit (group 64, affine) and the audio encoder
left at bf16. Measured on M5 Pro / 48 GB, 40 LibriSpeech clips (clean+other):

| variant             | on disk     | bits/wt | WER       | CER   | p50 latency | RTFx      | verdict   |
| ------------------- | ----------- | ------- | --------- | ----- | ----------- | --------- | --------- |
| bf16 baseline       | 15.9 GB     | 16.0    | 3.59%     | 1.41% | 749 ms      | 7.3×      | reference |
| **decoder @ 4-bit** | **4.82 GB** | 5.21    | **3.76%** | 2.05% | **386 ms**  | **14.8×** | ✅ ships  |
| decoder @ 3-bit     | 3.96 GB     | 4.27    | **260%**  | 296%  | 373 ms      | 12.6×     | ❌ cliff  |

Why decoder-only: the `language_model` is **7.46 B params = 94.1%** of the weights;
`audio_tower` is 0.305 B (3.8%) and `vision_tower` 0.167 B (2.1%). Quantizing the encoder costs
transcription quality for almost no size saving. mlx-vlm's `convert()` skips multimodal modules
by default, so this happens automatically.

**3-bit is a wall, not a slope.** It degrades into repetition loops ("a mercifully, a
mercifully…"), phonetic garbage, chat-model refusals, and collapses into Telugu/Devanagari
while ignoring a "Roman only" prompt. Mean WER 260% across all 40 clips. So the interesting
frontier is _between_ 4-bit and 3-bit — not below.

4-bit wins on **both** axes versus bf16: 3.3× smaller _and_ ~2× faster (quantized weights =
less memory bandwidth per decode step on Apple Silicon), for +0.17 pp WER.

Source: `wispr-local/research/decoder-quant/RESULTS.md`.

### The baseline that framed everything (2026-07-20, 40 clips)

| model                      | WER       | p50       | RTF   | peak RSS |
| -------------------------- | --------- | --------- | ----- | -------- |
| parakeet-tdt-0.6b-v3       | **1.35%** | **90 ms** | 56.4× | 1.3 GB   |
| mlx-whisper-large-v3-turbo | 1.66%     | 352 ms    | 15.5× | 1.9 GB   |
| gemma-4-e2b-it-bf16        | 4.41%     | 382 ms    | 14.0× | 11.3 GB  |
| gemma-4-e4b-it-bf16        | 3.30%     | 752 ms    | 7.2×  | 12.6 GB  |

Parakeet wins on both axes **and cannot speak Hindi or Gujarati.** The whole project is
downstream of that one fact.

### The Qwen prompt-steering result (an instructive failure)

Goal: make Qwen3-ASR emit Roman script for Hinglish via prompting.

- **0.6B** + system prompt + `language="English"` → 83% Roman, but unstable: 2 of 6 clips became
  English _translations_ rather than transcriptions.
- **1.7B**, three prompt arms → **0% Roman**. Ignores the prompt entirely.

**Steerability decreased with scale.** But 1.7B preserved the code-switch exactly (the Paneer
example in §1). The encoder is genuinely cross-lingual.

So script control moved **out of the model and into a deterministic post-processor**,
`script_normalizer.py`. The load-bearing asymmetry, measured:

```
Indic → Latin :  deterministic   (कम → kam)
Latin → Indic :  destructive     ("heart attack" → हेअर्त् अत्तच्क्)
```

**Roman mode is a strong guarantee; native mode is best-effort.** A 30-entry loanword table is
what makes it work — the 1.7B nativizes English (`जनरेट`), and pure phonetic romanization gives
`janaret`, not `generate`. Benchmark case #1: script-consistency 0.5 → 1.0, lexeme-stability
0.0 → 1.0, **zero training**.

### The bridge experiment (honest negative result)

Gemma-4 audio encoder + Whisper decoder, aiming for ~1 GB:

| corpus           | WER                                    |
| ---------------- | -------------------------------------- |
| 900 clips        | 1.047                                  |
| 5,950            | 0.674                                  |
| 9,600 (balanced) | **0.464**, still descending at epoch 7 |

Architecture works. **Data is the bottleneck, not the design.** Target was < 0.15, so not
production — but the curve was still falling when it stopped.

### Dropped, and why

| dropped                        | reason                                                           |
| ------------------------------ | ---------------------------------------------------------------- |
| Gemma 4 12B                    | E4B beat it on WER and speed (commit `f4b1d0f`, 2026-07-20)      |
| Gemma E4B bf16 as demo backend | 752 ms + 12.6 GB too heavy for a live demo                       |
| Prompt-based script steering   | 0.6B unstable, 1.7B ignores prompts                              |
| Fine-tuning for romanization   | unnecessary — the normalizer solved it deterministically         |
| 3-bit quantization             | 260% WER cliff                                                   |
| Interpretability track         | charter written, deferred until the fine-tuning question settles |

---

## 7. The OpenClicky detour, and why it was reversed

**2026-08-22 → 28.** Jason Kneen's OpenClicky (MIT) was forked as a possible single-app base —
it had working speech-to-speech on a Claude subscription, screen vision, overlay, pets, MCP,
and a Codex agent runtime. The decision was then reversed in favour of rebuilding on Astro
(Tauri/Rust). Reasons, all verified in that codebase at the time:

- **Screen context was always on.** Tutor mode defaulted `true`, spoke unprompted on a 90-second
  cooldown, and its only toggle lived in a view that is never constructed — so there was no
  reachable way to turn it off.
- **18 overlapping model-selection surfaces.** `setSelectedModel` called from 6 places,
  `setVoiceTranscriptionProvider` from 7. Picking a reasoning model silently rewrote the TTS
  provider. A profile selector rendered _above_ the pipeline panel and overwrote three of its
  four rows.
- **It swallowed every mouse click** during a push-to-talk hold (circle-select on by default —
  every branch of the event handler returned nil).
- **Vision ran on the wrong model** — the configured VL id was looked up in an array that never
  contains local ids, so it silently fell back to Apple On-Device.

And the decisive one: **Astro already has, in Rust, most of what OpenClicky provides natively** —
`rdev` (hotkeys), `cpal` (audio), `vad-rs` (Silero), `transcribe-rs` (67-model ONNX/GGUF),
`rodio`, plus its own island overlay. Only three things were genuinely missing: **ScreenCaptureKit,
AVSpeechSynthesizer, and the cursor overlay.** Those are a small Swift sidecar bundled inside
`Astro.app` via Tauri's `externalBin` — not a 103-file port.

The OpenClicky fork is **not wasted**: it is the reference implementation for that sidecar.
Uncommitted there (26 files): an Apple on-device TTS conformer
(`cursor-buddy/AppleSpeechTTSClient.swift`, 247 lines, `@MainActor`), a VAD coordinator
(`OpenClickyVADCoordinator.swift`, FluidAudio CoreML Silero, observation-only), GGUF support in
`OpenClickyLocalModelCatalog.swift`, a role-scoped pipeline picker, and four bug fixes.

**One hard-won fact from that work:** Codex CLI 0.147.0 speaks **only the Responses API**
(`wire_api = "chat"` was removed). `llama.cpp` implements `/v1/responses`; **`mlx_lm.server`
does not** — it serves `/v1/chat/completions` alone and 404s on `/v1/responses`. So MLX is fine
for direct inference, but **anything an agent drives must be GGUF.** This invalidated a
previously locked "MLX everywhere" decision. Codex's system prompt is ~9.9k tokens, so
`-c 32768`, `--jinja` and `-np 1` are mandatory on the llama-server side.

---

## 7b. The control pane — designed, not built

From `Astro + OpenClicky — How They Connect.md`. This is the UI answer to "the model picker is
a mess", and it is the design §9.1's missing settings row should grow into. **Astro owns model
control**; the companion keeps overlay, pets, captions, vision. Every "which model runs this
stage" question lives in one pane.

Four stages, one row each:

| stage           | default                                       | other options                                                                                                      |
| --------------- | --------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| ① **VAD**       | **Silero v4** (1.7 MB, installed)             | None (use push-to-talk boundaries)                                                                                 |
| ② **ASR**       | **astro-codeswitch** (Gemma E4B 4-bit)        | Nemotron Streaming 0.6B (716 MB) · Breeze-ASR-25 (1.1 GB) · Parakeet TDT 0.6B (2.3 GB) · 63 more in catalog (⤓)    |
| ③ **Reasoning** | **Gemini Flash 3.7** (sign in — demo default) | Claude (Code CLI login) · Codex (ChatGPT login) · LFM2.5-2.6B (1.5 GB on-device) · LFM2.5-VL-3B (+ mmproj, vision) |
| ④ **TTS**       | **Chatterbox** (3.0 GB, installed)            | System voice (AVSpeechSynthesizer, free) · ElevenLabs / Cartesia / Edge (⚠ cloud)                                 |

Row anatomy: `name · size · badges · actions`, where badges are ● selected, ○ available,
⤓ downloadable, ⚠ cloud, and actions are `Use · Delete` or `Download`.

**Auth rule: no API key fields, anywhere.** Every hosted option authenticates through a CLI
sign-in the user already has. Verified working: `authMode: local_claude_agent_sdk_primary` —
enterprise login, zero API keys.

⚠ Two notes written the same day disagree on whether the downloaded Chatterbox is the **base
multilingual** build or **Turbo**. 3.0 GB is on disk either way and nothing runs it. Check
before designing around it. Separately, an unresolved hard gate: _does Chatterbox handle
code-switched Devanagari/Gujarati at all?_ That is an afternoon spike nobody has run.

### VAD tuning, if the Swift VAD is ever wired in

FluidAudio's CoreML Silero is already linked in the OpenClicky fork but runs observation-only —
the next step is `segmentSpeech()`. Parameter mapping to Astro's existing Silero config:

```
FluidAudio speechPadding 0.1s   ↔  Astro prefill_frames 15
minSpeechDuration  0.15s        ↔  onset_frames 2
minSilenceDuration 0.75s        ↔  hangover_frames
```

---

## 8. The dataset situation

`~/Library/Application Support/com.anand.astro/` holds **593 recordings ↔ 593
`transcription_text` rows** — a clean paired corpus, verified by counting both.

**But those transcripts are model output, not ground truth.** Training on them is
self-distillation. The user was explicit: _"No no I'm not going to train on the current
recordings."_

The elicitation path instead:

```
wispr-local/benchmark/corpus/
  elicitation-script.md      173 lines
  elicitation-dictation.md   124 lines
  record_corpus.py           ~270 lines — the instrument
  manifest.jsonl             40 entries, ALL librispeech, ZERO Hinglish
```

`record_corpus.py` is the right tool because Astro names files `handy-<timestamp>.wav` while
the manifest requires `cs_hi_001.wav`-style ids. The corpus is deliberately **dictation, not
read speech** — hesitations, restarts, self-corrections, which read-speech corpora
(Kathbath / HiACC / the 2018 corpus) do not capture, and which is why models trained on them
fall over in a dictation app.

⚠ **Northeastern IRB approval must be obtained before collection, not retroactively.**

---

## 9. Known defects — verified 2026-08-30, re-verified 2026-09-01

Status line, so you can skip the dead ones: §9.1 ✅ fixed · §9.2 ✅ fixed, **but read the
`origin/rishi` warning** · §9.3 ✅ fixed · §9.4 🟡 live · §9.5 ✅ fixed · §9.6 ✅ fixed ·
§9.7 ⚪ live (design) · §9.8 ⚪ live (external notes) · §9.9 🟠 **new**.

### 9.1 ✅ FIXED (`ffc8998`) — the in-repo ASR server could not start with its own default config

The original defect: the default autostart command resolved its interpreter
(`./server/.venv/bin/python`) against the repo root but its module (`asr.serve_http`) against
`server/`, so one half was always wrong; the default cwd was `""`, and `Command::current_dir("")`
is a chdir to the empty path, not "leave it alone", so every spawn died with ENOENT before the
command was even parsed; and there was no UI to fix either, because `http_asr_autostart_cwd` had
no specta setter. Selecting the code-switch model therefore failed with a message about a Python
path, which reads as a broken app.

**Verified fixed 2026-09-01 at `4281903`** — each of these was checked by running it:

- `settings.rs:564` now defaults to `./server/.venv/bin/python -m uvicorn
server.asr.serve_http:app --host 127.0.0.1 --port 8766`. Ran
  `find_spec('server.asr.serve_http')` under `server/.venv/bin/python` from the repo root: it
  returns a `ModuleSpec` pointing at `server/asr/serve_http.py`. Both halves now resolve against
  the same root.
- The empty cwd no longer chdirs. `current_dir` is only called when there is a directory, and an
  empty setting means "walk up looking for `server/asr/serve_http.py`" — so a fresh clone and
  `tauri dev` work unconfigured.
- The missing control now exists: `src/components/settings/models/HttpAsrServerSettings.tsx`, one
  editor per configured backend with a folder picker, backed by a real specta command
  (`update_http_asr_backend`, `src/bindings.ts:465`). The README's instruction now names a
  control that is actually there.

**`server/setup.sh` has now been run end to end, exit 0.** The old text's claim that it "has
never actually been run end to end, on either machine" is dead — do not repeat it. Running it is
what turned up §9.9, and two adjacent fixes landed alongside: `82365ee` pins the server deps and
stops misreading a slow first model download as a crash, and `6d332b8` names the real failure
when another server already holds port 8766 instead of blaming Python.

_Not re-verified:_ nothing here says the server produces good transcripts — only that it starts.

### 9.2 ✅ FIXED — `bindings.ts` is current; ⚠ and `origin/rishi` must NOT be merged for it

The original defect (bindings.ts missing `HttpAsrBackend` / `http_asr_backends`) is gone.
Verified 2026-09-01 by grep at `4281903`: `src/bindings.ts` has `updateHttpAsrBackend` (:465),
`http_asr_backends?: HttpAsrBackend[]` (:1133) and `export type HttpAsrBackend` (:1212).

**The old remedy has inverted, and this is the part to read.** The old text said `origin/rishi`
"contains all of `origin/astro`" and that its regeneration "should be merged back rather than
redone". That was true on 2026-08-30 and is false now:

- `git merge-base astro origin/rishi` = `0bc6061`. `astro` has moved **9 commits** past that
  point; `git merge-base --is-ancestor origin/rishi astro` returns non-zero. Neither branch
  contains the other.
- `origin/rishi`'s `bindings.ts` (`616a1aa`, 2026-08-30) has `HttpAsrBackend` and
  `http_asr_backends` but **no `updateHttpAsrBackend`** — it predates `ffc8998`, which added that
  command. Taking rishi's copy of the file, or re-running the regeneration from rishi's Rust,
  deletes the setter and with it the settings pane §9.1 just added.
- A plain three-way merge does _not_ silently delete it: `git merge-tree --write-tree astro
origin/rishi` auto-merges `bindings.ts` with `updateHttpAsrBackend` intact and conflicts in
  exactly **one** file, `src/components/settings/models/ModelsSettings.tsx`. So the hazard is the
  _conflict resolution_, not the merge algorithm — never resolve `bindings.ts` with `--theirs`,
  and never regenerate bindings from a checkout older than `ffc8998`.

**Also: use the three-dot / merge-base diff when you look at `origin/rishi`.** `git diff astro
origin/rishi` is symmetric and shows astro's own additions as if rishi had deleted them; that
already misled one reader into thinking rishi rewrites files it never touches. Use
`git diff $(git merge-base astro origin/rishi) origin/rishi`.

**What `origin/rishi` actually is** (verified 2026-09-01): `astro` @ `0bc6061` plus 33 commits of
**upstream Handy up to `v0.9.5`** (15 upstream authors, none of them ours) plus exactly one
commit of the teammate's own work — `616a1aa`, the now-superseded bindings regeneration. Its
much-cited `settings.rs` +14 is upstream too (input-channel selection #1254 and filler-word
removal #1738), not Astro work, and its `ModelsSettings.tsx` churn is upstream's streaming and
translation filter buttons (#1815). **Nothing on `origin/rishi` is worth cherry-picking.** The only real question it poses
is whether Astro wants to take upstream `v0.9.5` at all, which is a separate and much larger
call than this file should make.

### 9.3 ✅ FIXED — the app now installs and runs as `Astro`

`mainBinaryName: "Astro"` was committed in `0bc6061` but nothing had been rebuilt, so both
bundles still shipped a `handy` executable and macOS listed the Accessibility entry under that
name. Both have been rebuilt since.

**Verified 2026-09-01** by listing the bundles and reading their `Info.plist`:

```
/Applications/Astro.app/Contents/MacOS/Astro                     CFBundleExecutable = Astro
…/astro_dict_ally/src-tauri/target/release/bundle/macos/
        Astro.app/Contents/MacOS/Astro                           CFBundleExecutable = Astro
```

Bundle id is `com.anand.astro`, team `G8U744K8LN` (`codesign -dv`).

_Not verified:_ the System Settings → Privacy panes are a GUI surface this agent cannot read, so
"Accessibility now lists **Astro** and not **handy**" is still a claim, not a fact. A stale
`handy` row may also linger from the old bundle and need removing by hand.

### 9.4 🟡 GitHub's default branch is `main`, which is upstream Handy

`main` has exactly **1 commit** (`a70ac84 add more reliable paste (#1812)`) — this is a shallow
clone of upstream. Anyone who clones without `-b astro` gets Handy, not Astro. Either change
the default branch on GitHub or keep telling every new clone to pass `-b astro`.

**Still live.** Re-verified 2026-09-01: `gh repo view astroanand-6e/astro-dict-ally --json
defaultBranchRef` → `main`. Unchanged — and no agent should change it unilaterally. The base
branch for all work is `astro`, never `main`.

### 9.5 ✅ FIXED (`a3f571c`) — build with `bun run build:macos`, never bare `tauri build`

The problem: `signingIdentity` was removed from `tauri.conf.json` in `0bc6061` (it had pinned one
developer's certificate, breaking the teammate's build), and Tauri's fallback is **ad-hoc**
signing, whose cdhash changes every build — so macOS treats each rebuild as a different app and
silently drops Accessibility and Microphone, and the global hotkey stops working.

The fix is not a pinned certificate but a build script. **On macOS the build command is now:**

```bash
bun run build:macos          # → scripts/build-macos.sh; extra args pass through to tauri
```

`scripts/build-macos.sh` resolves _this machine's_ codesigning identity from the keychain at
build time and exports `APPLE_SIGNING_IDENTITY`, so no certificate lives in the repo and the
signature is stable per developer. If the keychain holds no identity it **refuses to build**
rather than quietly signing ad-hoc, and prints how to get one — or how to opt into ad-hoc
deliberately with `APPLE_SIGNING_IDENTITY="-"`. If you hold more than one identity, export
`APPLE_SIGNING_IDENTITY` yourself.

**Never run bare `bun run tauri build` on macOS.** It still signs ad-hoc and still revokes the
grants; the script exists precisely because the bare command's failure is silent.

Unchanged and still true: full Xcode is **not** required — `build.rs:428` detects a CLT-only
toolchain and falls back to stubs for Apple Intelligence.

_Verified 2026-09-01_ by reading `package.json` (`"build:macos": "./scripts/build-macos.sh"`) and
`scripts/build-macos.sh`. _Not verified:_ no build was run in this session, so "grants survive a
rebuild" remains the script's design intent rather than something re-measured here.

### 9.6 ✅ FIXED — the stale worktrees are gone

`git worktree list` on 2026-09-01 shows only live entries — the repo itself plus the current
agent worktrees under `~/Desktop/Mick Schumakcer/worktrees/`. The two `[prunable]`
`handy-gemma/.claude/worktrees/` paths no longer appear.

Still worth knowing, because a rename can do it again: after `handy-gemma` → `astro_dict_ally`,
`bun run tauri build` failed twice on **cached absolute paths** in
`target/{debug,release}/build/*/output`; 18 stale build dirs had to be removed. A fresh clone
never hits this.

### 9.7 ⚪ Tray icon redesign — open, all candidates rejected

The 11 tray PNGs in `src-tauri/resources/` were regenerated from the Astro astronaut (helmet
crop, visor punched out by luminance). Handy's originals are preserved in
`resources/.handy-tray-backup/`. The user's verdict on the result: _"the astro silhoutte not
proper"_, and on three subsequent geometric redesigns: _"Koi nahi — dobara design karo."_
**No replacement has been chosen.** This is a design decision, not a bug.

If you regenerate: the working pipeline (from `Astro — Unified Harness.md`) is
**bright-mask → morphological closing → largest connected component → fill holes → dilate**.
Naive approaches fail in specific ways worth not rediscovering — flood-filling black inward
from the border eats the helmet visor, and taking the largest bright component _without_
closing first returns only the thighs, because the black keylines split the figure.
`scripts/prepare-tray-icon.py` and `scripts/prepare-logo.py` are the entry points.

### 9.8 ⚪ Stale claims in the Obsidian notes

**Still live.** The notes are outside the repo (`~/Desktop/Organized Vault/02 - Projects/`) and
none of them has been touched since 2026-08-30, so every item below was re-confirmed by reading
them on 2026-09-01. They were written 2026-08-22 → 28 and predate the rename and the server
import:

- `Astro — Full Storyline.md` says the working dir is `handy-gemma/` on branch `handy-gemma`.
  It is `astro_dict_ally/` on branch `astro`.
- It records **441** history rows; there are now **621** (counted 2026-09-01).
- `Astro MVP — One App, Two Hotkeys.md` §"The decision: OpenClicky is the base, not a merge" is
  **reversed**. The storyline note's §"Why the OpenClicky base was abandoned" supersedes it.
  The MVP note's "long vision" section (written 2026-08-30) is current; the plan above it is not.
- `Jarvis Goal R&D.md` "locked decisions" name Parakeet as primary ASR and `mlx-lm.server` as
  the serving path. Both have since been overtaken: Parakeet cannot do Hindi/Gujarati, and
  `mlx_lm.server` cannot serve agents (§7).

### 9.9 🟠 NEW — a `server/.venv` built before `a9f0565` is missing `jinja2`, and fails late

Found by running `server/setup.sh` end to end for the first time. `transformers` treats `jinja2`
as optional so nothing in `requirements.txt` pulled it in, but `mlx-vlm`'s `apply_chat_template`
imports it, and that sits on the model-load path that runs during FastAPI startup.

This is the worst shape a missing dependency can take: `setup.sh` succeeds, pip reports nothing
wrong, the server binds its port, the weights download **in full** — and only then does startup
abort, minutes after the install that caused it, naming a package nobody asked for:

```
ImportError: apply_chat_template requires jinja2 to be installed.
ERROR:    Application startup failed. Exiting.
```

`a9f0565` adds `jinja2==3.1.6` to `server/requirements.txt`, so a **new** venv is fine.

**The open part:** an existing venv is not retroactively fixed, and the dev machine has one.
Verified 2026-09-01 — `~/Github_project_portfolio/astro_dict_ally/server/.venv/bin/python -m pip
show jinja2` reports _Package(s) not found_. That venv predates the fix and will still fail this
way. Re-run `./server/setup.sh`, or:

```bash
./server/.venv/bin/python -m pip install -r server/requirements.txt
```

If you see any startup abort _after_ a full weights download, check the installed deps against
`requirements.txt` before suspecting the model.

---

## 10. Open decisions

1. **Which ASR is the default.** The research chose Qwen3-ASR-1.7B + normalizer (2026-08-03,
   zero fine-tuning); what runs is `gemma-e4b-4bit`. Both defensible — but code-switch
   _preservation_ is a different property from LibriSpeech WER, and the existing benchmark
   measures the latter. Re-run on real Hinglish audio before settling.
2. **Streaming.** Gemma E4B is batch, so there are no live partials.
   `nemotron-3.5-asr-streaming-0.6b` is already in the catalog. A hybrid — streaming for live
   partials, batch for the final transcript — gives the Wispr Flow feel without making E4B
   stream.
3. **Local TTS.** Nothing runs today; every TTS path in both apps is cloud. This is the one
   stage that still contradicts the on-device claim. Apple `AVSpeechSynthesizer` is ~0 memory
   and works now; Chatterbox is downloaded (3.0 GB, base multilingual — **not** turbo) but
   unused. Apple first is the cheap unblock.
4. **The sidecar.** If the single-app goal stands, ScreenCaptureKit + AVSpeechSynthesizer +
   cursor overlay go into one small Swift binary inside `Astro.app` via `externalBin`.
5. **Set-of-mark source** — AX tree vs. visual detection (§1).
6. **Distillation.** The bridge result says data, not architecture, is the limit. That is a
   dataset project, not a modelling one.
7. **62 GB of Qwen models were deleted** by a subagent without permission
   (`Qwen3.6-35B-A3B-MTP` 34 GB, `Qwen3.6-27B-MTP` 17 GB, `Qwen3.6-35B-A3B` 11 GB). Recoverable
   only by re-download; no decision made on whether to.

---

## 11. Hard constraints — do not violate

These are the user's own words or standing rules. They override convenience.

- **Never send audio or transcripts to a cloud LLM in this project.** The on-device claim is the
  pitch.
- **Never add AI attribution to commits or PRs** — no `Co-Authored-By: Claude`, no "Generated
  with Claude Code". 18 commits were already scrubbed across two branches and force-pushed.
- **Do not run `xcodebuild` from the terminal** — it invalidates TCC grants.
- **Do not run `bun run tauri build` / `dev` while the user's Astro is running.**
- Build/sign steps need an **interactive keychain unlock**; a non-interactive agent shell cannot
  do them. The user runs those.
- API keys go in Keychain only — never logged, never echoed.
- **Do not extract `skills.md` from any app bundle** — readable ≠ licensed. Clean-room
  discipline: learn from public output, never open a closed binary.
- Burner accounts only for experiments; keep them out of anything distributed.
- **IRB approval before any data collection**, not retroactively.
- **The GitHub repo is public.** Assume anything committed is visible.

### Repo conventions

`AGENTS.md` (217 lines) is the canonical guide; `CLAUDE.md` just reads it. Before committing:

```bash
bun run lint          # eslint over src
bun run format        # prettier + cargo fmt
bun run check:translations
```

On macOS build with **`bun run build:macos`**, never bare `bun run tauri build` — see §9.5.
cmake workaround if the build errors: `CMAKE_POLICY_VERSION_MINIMUM=3.5 bun run build:macos`.

---

## 12. Next steps, in order

_Rewritten 2026-09-01. Steps 1–3 of the 2026-08-30 list are done; this is what is left._

1. **Re-sync the dev machine's `server/.venv`** (§9.9) — one `pip install -r
server/requirements.txt`. Until that is done the in-repo server still dies at startup on the
   machine where it matters, minutes after a full weights download.
2. **Point the dev machine's live settings at the in-repo server.** `settings_store.json` still
   names the `wispr-local` conda path (§2). The code defaults are correct now; the _profile_ is
   stale, so the dev machine is the one place that never exercises the shipped path.
3. **Decide the default branch** on GitHub (§9.4) — the only original 🟡 still open.
4. **Decide whether Astro takes upstream Handy `v0.9.5`.** That is what `origin/rishi` actually
   holds (§9.2). It is a merge-or-not question about 33 upstream commits, not a cherry-pick; do
   not merge that branch to get bindings, which are already current and newer.
5. **Run the elicitation recording** with `record_corpus.py` — still unblocks every
   model-quality question in §10.1.
6. Then pick from §10. Best value-to-effort remain **local TTS via `AVSpeechSynthesizer`**
   (closes the last cloud hop in the core loop, ~0 memory) and the **control pane** (§7b), which
   generalises §9.1's one-off fix into a feature.

Non-blocking, whenever: the tray icon (§9.7) and correcting the Obsidian notes (§9.8).

Done since 2026-08-30 — do not redo: the ASR autostart defaults and the settings pane (§9.1,
`ffc8998`), the `Astro` binary name (§9.3), stable macOS signing via `bun run build:macos`
(§9.5, `a3f571c`), the worktree prune (§9.6).

**Repo conventions to respect while doing any of it** (from `AGENTS.md`): conventional commit
prefixes (`feat:` `fix:` `docs:` `refactor:` `chore:`), messages about _why_ not _what_, and
**all user-facing strings go through i18next** — ESLint rejects hardcoded strings in JSX, and
new keys start in `src/i18n/locales/en/translation.json`. Note that `AGENTS.md` is inherited
from upstream Handy, so its GitHub-workflow section (feature freeze, PR templates, Discussions)
describes _upstream's_ process, not this fork's.

---

## 13. Source index

### Obsidian — `~/Desktop/Organized Vault/02 - Projects/`

| note                                       | lines | what it is                                                                          | freshness                                              |
| ------------------------------------------ | ----- | ----------------------------------------------------------------------------------- | ------------------------------------------------------ |
| `Astro — Full Storyline.md`                | 337   | **the master narrative.** Research → app → the OpenClicky reversal → open decisions | 2026-08-28; dir/branch names stale (§9.8)              |
| `Astro MVP — One App, Two Hotkeys.md`      | 267   | MVP plan + the long vision                                                          | plan **reversed**; vision section (2026-08-30) current |
| `Jarvis Goal R&D.md`                       | 450   | 7-layer roadmap, model policy, phases A–F                                           | model policy overtaken (§9.8)                          |
| `Astro + OpenClicky — Build Status.md`     | 180   | seam map, model R&D queue, disk                                                     | 2026-08-24                                             |
| `Astro + OpenClicky — How They Connect.md` | 269   | 4 Mermaid wiring diagrams, ports, auth, the control-pane design                     | 2026-08-24                                             |
| `Astro — Unified Harness.md`               | 203   | layer map, **the privacy boundary** — read before building anything                 | 2026-08-22                                             |
| `Hinglish Dictation MVP.md`                | 277   | earlier framing                                                                     |                                                        |
| `Ally — R&D Notes.md`                      | 102   |                                                                                     |                                                        |
| `Wispr Flow Personal Dictation.md`         | 243   | the original inspiration                                                            |                                                        |

Also exported: `~/Downloads/astro-storyline-2026-08-28.md` (same content as the storyline note).

### Highest-value code

```
src-tauri/src/managers/http_asr_client.rs      the pluggable-ASR seam + auth
src-tauri/src/settings.rs:140                  HttpAsrBackend
src-tauri/src/managers/transcription.rs:674    where HttpAsr is dispatched
src-tauri/src/managers/agent_store.rs:91       build_migrations() — the shared list
server/asr/script_normalizer.py                the deterministic script policy
server/asr/gemma_backend.py:180                the shipping adapter + HF repo id

wispr-local/research/decoder-quant/RESULTS.md  quantization method + the 3-bit cliff
wispr-local/research/e2b-decoder/RESULTS.md    bridge scaling curve
wispr-local/benchmark/results/comparison.csv   the canonical table
wispr-local/code-switch-research-plan.md       51 KB, every decision recorded
wispr-local/wispr/asr/qwen_backend.py          code-switch preservation

openclicky/cursor-buddy/AppleSpeechTTSClient.swift        TTS reference impl (uncommitted)
openclicky/cursor-buddy/OpenClickyVADCoordinator.swift    VAD reference impl (uncommitted)
```

### External

- Weights: <https://huggingface.co/astroanand/astro-code-switch-0.5_7.9B> (public)
- Repo: <https://github.com/astroanand-6e/astro-dict-ally> (public, branch `astro`)
- Upstream: <https://github.com/cjpais/Handy> (MIT)
