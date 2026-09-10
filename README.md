# Astro

Push-to-talk dictation that keeps your **code-switching intact**. Hold `option + space`,
speak Hindi and English in the same sentence, and the text lands at your cursor — Hindi in
Devanagari, English in Latin, the way you actually said it.

Everything runs on your machine. No audio leaves the device.

> A fork of [Handy](https://github.com/cjpais/Handy) by CJ Pais (MIT), rebuilt around a
> code-switched ASR backend. Upstream's README is kept as `README.upstream.md`.

---

## Why this exists

Every dictation tool makes you pick one language per utterance. Say _"paneer stock mein
available hai, ya nahi confirm karo"_ and they either mangle the Hindi or transliterate the
English. Around 600 million people speak this way by default and none of the good tools
handle it.

Astro does:

```
Paneer stock में available है, या नहीं confirm करो।
```

One utterance, two scripts, no post-editing.

## How it works

```
option + space (hold)
   ↓  global hotkey  ·  rdev
Astro  ·  Tauri + Rust
   ↓  Silero VAD trims silence
   ↓  POST /transcribe  +  x-wispr-token
127.0.0.1:8766  ·  local ASR server
   ↓  gemma-4-e4b, 4-bit decoder quantization
paste at cursor
```

Two moving parts: this app, and a small local ASR server it starts for you.

## Status

Working and in daily use. Measured on an M5 Pro (48 GB):

|                |                                         |
| -------------- | --------------------------------------- |
| ASR backend    | Gemma 4 E4B, 4-bit decoder quantization |
| Model size     | 4.82 GB (down from 15.9 GB bf16)        |
| WER            | 3.76% (bf16 baseline: 3.59%)            |
| Median latency | 386 ms                                  |

The quantization is decoder-only — the audio encoder stays bf16. The decoder is 94% of the
weights, so it is the whole lever, and quantizing the encoder costs transcription quality
for almost no size saving. 3-bit was tried and is unusable: WER 260%, runaway repetition.
4-bit is the frontier, not a midpoint.

## Setup

**You need:** a Mac, [Bun](https://bun.sh), [Rust](https://rustup.rs), Xcode
Command Line Tools, and Python 3.10+.

**Apple Silicon (M1 or later) is required for the code-switch model** — that
model runs on MLX, and MLX has no Intel path. It is not a requirement for the
rest of Astro: the 67 in-process speech models are ONNX/GGML, and the build has
a working Intel path (see [BUILD.md](BUILD.md)).

```bash
xcode-select --install                      # if you have not already
curl -fsSL https://bun.sh/install | bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

### 1. Clone and build the app

```bash
git clone -b astro https://github.com/astroanand-6e/astro-dict-ally.git
cd astro-dict-ally
bun install

mkdir -p src-tauri/resources/models
curl -o src-tauri/resources/models/silero_vad_v4.onnx \
  https://blob.handy.computer/silero_vad_v4.onnx

bun run build:macos
```

If cmake complains, prefix the build:
`CMAKE_POLICY_VERSION_MINIMUM=3.5 bun run build:macos`

**Build with `bun run build:macos`, not `bun run tauri build`.** On macOS the
bare Tauri build signs the app **ad-hoc**, and an ad-hoc signature changes on
every build. macOS ties Accessibility and Microphone grants to the signature, so
every rebuild silently drops both and the global hotkey stops working until you
re-grant them. `build:macos` resolves a real signing identity out of your
keychain and exports it for you, so the signature — and the grants — survive
rebuilds. It forwards its arguments to `tauri build`, needs no `export` of your
own, and on Intel it also picks up Homebrew's ONNX Runtime automatically.
Details in [BUILD.md](BUILD.md).

If your keychain holds no codesigning certificate the script says so and stops.
A free Apple ID gets you an _Apple Development_ certificate through Xcode, and
that is enough here: it cannot be notarized, but it is **stable**, which is the
property the permission grants depend on.

**Full Xcode is not required** — Command Line Tools are enough. The build detects
a CLT-only toolchain and falls back to stubs for Apple Intelligence
(`FoundationModels` needs full Xcode); you will see a warning saying so, and
everything else works.

The app lands in `src-tauri/target/release/bundle/macos/Astro.app` — drag it to
Applications. `bun run tauri dev` runs it without bundling.

**macOS will refuse to open it the first time.** The build is signed but not
notarized, so double-clicking reports that macOS "cannot check it for malicious
software". Open **System Settings → Privacy & Security**, scroll down to
Security, and click **Open Anyway** beside the message naming Astro, then
confirm. After that it opens normally forever. (Control-click → Open used to be
the way to do this; macOS 15 removed that bypass for un-notarized apps, so it no
longer works.)

Astro asks for **Microphone** and **Accessibility** permission — the second is
what lets the global hotkey work at all.

### 2. Set up the code-switch ASR server (optional)

Skip this and Astro still works: it ships a catalog of 67 speech models
(Parakeet, Whisper, and others) that run natively in Rust and download from the
app itself. Do this part only if you want the **Hinglish/Gujlish** model.

```bash
./server/setup.sh
```

That builds a virtualenv in `server/.venv` and installs `mlx-vlm` and friends —
a few minutes, and a few hundred MB. It prints a path when it finishes.

Then select **Astro Code-Switch** as the model. If you launched Astro from this
checkout, that is all — it finds the server itself. If you are running the
installed `/Applications/Astro.app`, it cannot know where your checkout is, so
set **Settings → Models → Server directory** to the path `setup.sh` printed.

The first run downloads
[the weights](https://huggingface.co/astroanand/astro-code-switch-0.5_7.9B)
(~4.8 GB) and caches them under `~/.cache/huggingface`. Later starts are instant.
Astro launches the server itself — there is nothing to run by hand.

Already have the model quantized locally? Point at it and skip the download:

```bash
export ASTRO_CODESWITCH_LOCAL_DIR=/path/to/e4b-dec4bit
```

### Troubleshooting

| symptom                               | cause                                                                             |
| ------------------------------------- | --------------------------------------------------------------------------------- |
| "cannot be opened"                    | not notarized — System Settings → Privacy & Security → Open Anyway                |
| hotkey does nothing                   | Accessibility permission not granted                                              |
| Code-Switch model fails to load       | server venv missing, or working directory not set in Settings                     |
| `setup.sh` refuses to run             | not Apple Silicon — MLX cannot run on Intel                                       |
| build fails at codesign               | a certificate is configured that you do not have — unset `APPLE_SIGNING_IDENTITY` |
| permissions reset after every rebuild | built with bare `tauri build` (ad-hoc signing) — use `bun run build:macos`        |
| shows as "handy" in System Settings   | old build — `mainBinaryName` fixes this                                           |

## Shortcuts

|                          |                                  |
| ------------------------ | -------------------------------- |
| `option + space`         | hold to dictate                  |
| `option + shift + space` | dictate with LLM post-processing |
| `escape`                 | cancel                           |

Push-to-talk is hold, not toggle. Text appears on release — the backend is batch, not
streaming.

## Models

Astro ships a catalog of 67 speech models (SHA-256 verified, several quantizations each),
inherited from Handy. Only downloaded models appear in the picker.

The code-switched backend is separate: it runs over HTTP so the model can be swapped without
rebuilding the app.

## What is not here yet

Honest list, so nothing surprises you:

- **Streaming partials.** The backend is batch — text appears on release, not while speaking.
  A streaming model is in the catalog but not wired as the default.
- **Text-to-speech.** None.
- **Screen context.** Astro never captures the screen. That is deliberate.
- **Post-processing is off** by default, so `option + shift + space` currently behaves like
  plain dictation until a provider is configured.

## Credits

Built on [Handy](https://github.com/cjpais/Handy) by CJ Pais — MIT, and the reason this
project started from a working shell instead of a blank page. Speech models from
[mlx-community](https://huggingface.co/mlx-community) and
[handy-computer](https://huggingface.co/handy-computer). VAD is
[Silero](https://github.com/snakers4/silero-vad).

## License

MIT, inherited from Handy. See [LICENSE](LICENSE) — the upstream copyright notice is
retained as the license requires.
