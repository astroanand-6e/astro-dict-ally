# Installing Astro on a second Mac

A clean-room audit of what Astro assumes about the machine it runs on, and a
runbook a collaborator can follow alone.

Written 2026-09-01 against `astro` at `9134f0d`, on macOS 26.6.2 (Darwin
25.6.0). Everything marked **verified** was executed; everything else is read
from source and named with a file and line so it can be re-checked.

**Re-executed 2026-09-01 against `astro` at `d0fac4b` (T-030).** The code-switch
path in §4 was run end to end from a throwaway clone, a fresh venv, an empty
settings profile and an empty Hugging Face cache, and it transcribed
code-switched audio correctly. The timings in §4 are measured from that run
rather than estimated, and Step 3, Step 10 and the Appendix are corrected
where the run disagreed with the audit.

**Updated 2026-09-01 (T-036).** The Code-Switch backend's `is_downloaded` is
no longer hardcoded `true` — it now reflects real Hugging Face cache state,
and the Models tab shows a real Download button, live progress, and
auto-selects the model on completion, same as every other model. §0 and Step
9 are updated; the underlying download/spawn mechanics in §3 (`ensure_running`,
its 90 s / 30 min timeouts) are unchanged.

---

## The two answers up front

**1. Does a fresh install transcribe out of the box? Yes for English — no for
the code-switch model Astro exists for.**

Nothing in the bundle can transcribe: `/Applications/Astro.app/Contents/Resources/resources/models/`
holds exactly `silero_vad_v4.onnx` (1.7 MB) and `gigaam_vocab.txt` (2 KB) —
voice-activity detection and a vocabulary file, no ASR weights (verified by
listing the installed bundle). But onboarding's model step offers the whole
downloadable catalog, and `parakeet-tdt-0.6b-v3` is the single
`is_recommended: true` entry (`src-tauri/src/managers/model.rs:777`) at 456 MB.
It is `EngineType::Parakeet` — ONNX inside Astro's own binary. Download it,
grant Accessibility and Microphone, and dictation works with **no Python, no
checkout, no repo**.

What does _not_ work is **Astro Code-Switch** — the Hinglish/Gujlish model that
is the entire reason this fork exists. On a machine with no checkout it cannot
start, and the failure takes 90 seconds to appear. §3 is that story.

_A correction to the card's premise:_ "a fresh install is a dictation app that
cannot transcribe" is too strong. **As of T-036**, the Code-Switch backend's
`is_downloaded` is no longer hardcoded — it reflects whether
`astroanand/astro-code-switch-0.5_7.9B`'s weights are actually sitting in the
Hugging Face cache, measured against a configured size threshold
(`ModelManager::resolve_http_asr_disk_status`, `model.rs:1267`). Onboarding
still filters this backend out explicitly regardless of that flag
(`m.engine_type !== "HttpAsr"`, `src/components/onboarding/Onboarding.tsx:41`)
because it has no UI for the Server-directory prerequisite an installed `.app`
needs — see §3. So the broken-without-a-checkout backend is **still not
offered during onboarding**. A new user is steered to Parakeet V3 and never
meets the ASR gap until they go looking for it in Settings → Models, where the
Download button, its progress bar, and auto-load-on-completion now behave like
every other model's.

**2. What should we hand the collaborator? Not a `.app`. A checkout, built on
their own machine with `bun run build:macos`.**

The signature on the installed app is `Apple Development:
anandthakkar2208@gmail.com (BA23N3SZ37)`, TeamIdentifier `G8U744K8LN`, hardened
runtime, **no secure timestamp and no stapled ticket** — `xcrun stapler validate`
returns _"Astro.app does not have a ticket stapled to it."_ (verified). That
signature is for local development. It is not a distribution signature and
notarization cannot be added to it. §2 is that story.

And the recommendation follows from something simpler than signing: **the
collaborator needs the repo checkout anyway.** `server/setup.sh` lives in it,
and an installed `.app` has to be pointed at it by absolute path
(Settings → Models → Server directory). Shipping a `.app` does not save them the
clone — it only adds a Gatekeeper fight on top of it.

---

## 1. Dependency inventory — what a second machine actually needs

### HARD requirements (nothing works without these)

| Requirement                                              | Why                                                                                                                                                                                                                  | What happens without it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| -------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **macOS**                                                | `tauri.conf.json` declares `minimumSystemVersion: 10.15`. The reference machine is 26.6.2.                                                                                                                           | n/a                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| **Apple Silicon (M1+) — for the code-switch model only** | The ASR server runs MLX. `server/setup.sh:12` refuses outright: `if [[ "$(uname -s)" != "Darwin" \|\| "$(uname -m)" != "arm64" ]]` → _"the ASR server needs Apple Silicon — MLX has no CPU or Intel path."_          | On Intel, `setup.sh` exits 1 before creating the venv. There is no workaround, no CPU fallback, no Rosetta path — MLX targets the unified-memory GPU. **The rest of Astro still runs on Intel**: every in-process engine (Whisper/`transcribe-cpp`, Parakeet, Moonshine, SenseVoice, GigaAM, Canary, Cohere) is ONNX or GGML. Building on Intel additionally needs `brew install onnxruntime` and `ORT_LIB_LOCATION` / `ORT_PREFER_DYNAMIC_LINK=1` (BUILD.md, and `scripts/build-macos.sh:78-85` sets these automatically). So: Intel Mac = Astro works, code-switch does not. The teammate machine on record is an **M4 MacBook** (HANDOFF §2), so this is fine here. |
| **Microphone TCC grant**                                 | `Entitlements.plist` declares `com.apple.security.device.microphone` and `.audio-input` (verified via `codesign -d --entitlements -`). The entitlement only makes the ask _possible_; the user still has to approve. | No audio captured.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| **Accessibility TCC grant**                              | The global hotkey uses `rdev` for a system-wide event tap.                                                                                                                                                           | The hotkey does nothing. This is the single most common "the app is broken" report.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| **A network connection on first run**                    | No ASR weights ship in the bundle.                                                                                                                                                                                   | Onboarding's model step has nothing installable; the app opens but cannot transcribe.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |

### HARD requirements — code-switch model only

| Requirement                                             | Detail                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| ------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **A checkout of this repo**                             | `git clone -b astro https://github.com/astroanand-6e/astro-dict-ally.git`. **The `-b astro` matters**: the GitHub default branch is `main`, which is a 1-commit shallow clone of upstream Handy (HANDOFF §9.4, still open). Clone without it and you get the wrong app.                                                                                                                                                                                                          |
| **Python 3.10+**                                        | `server/setup.sh:19` checks `sys.version_info >= (3, 10)`; override with `PYTHON=/path/to/python3`. macOS 26 ships a system `python3` that satisfies this.                                                                                                                                                                                                                                                                                                                       |
| **`server/.venv`**                                      | Built by `./server/setup.sh`. **731 MB measured** on the reference machine (mlx, mlx-vlm, transformers, torch-free but still large). Deliberately a venv, not your global Python — `mlx-vlm` pins transformers versions that fight other installs.                                                                                                                                                                                                                               |
| **~5.2 GB of model weights**                            | `astroanand/astro-code-switch-0.5_7.9B`, public and ungated on Hugging Face (verified via the HF API: `private: false`, `gated: false`). `model.safetensors` is **5,147 MB = 4.79 GiB**, plus a 32 MB `tokenizer.json`, **5.18 GB total**. The "~4.8 GB" in README and HANDOFF is the same number in GiB — not a discrepancy, just a unit. Cached under `~/.cache/huggingface`; `huggingface_hub` stores one blob and symlinks the snapshot, so it costs 5.2 GB once, not twice. |
| **Working directory set, if using an installed `.app`** | An installed bundle's working directory is `/`. `resolve_spawn_cwd` (`http_asr_client.rs:548`) walks up at most 4 levels looking for `server/asr/serve_http.py`; from `/` there is nothing to find. See §3.                                                                                                                                                                                                                                                                      |

### HARD requirements — building from source (the recommended path)

| Requirement                                 | Size / note                                                                                                                                                                                                          |
| ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Xcode Command Line Tools**                | `xcode-select --install`. **Full Xcode is not required** — `build.rs:428` detects a CLT-only toolchain and stubs out Apple Intelligence (`FoundationModels`); you get a warning, nothing else changes. ~3 GB.        |
| **Rust (stable)**                           | `rustup`. ~1.5 GB toolchain.                                                                                                                                                                                         |
| **Bun**                                     | `curl -fsSL https://bun.sh/install \| bash`. `node_modules` measures 230 MB.                                                                                                                                         |
| **Silero VAD blob**                         | `src-tauri/resources/models/silero_vad_v4.onnx`, 1.7 MB, fetched by hand from `https://blob.handy.computer/`. It is gitignored — **the build does not fetch it for you**, and this is an easy step to skip.          |
| **A code-signing identity in the keychain** | `scripts/build-macos.sh` refuses to build without one rather than silently signing ad-hoc. A **free** Apple ID is enough — sign in to Xcode/developer.apple.com and let it issue an "Apple Development" certificate. |
| **Build disk**                              | `src-tauri/target` measures **8.0 GB** on the reference machine after a release build. Budget it.                                                                                                                    |
| **cmake workaround, sometimes**             | `CMAKE_POLICY_VERSION_MINIMUM=3.5 bun run build:macos`.                                                                                                                                                              |

### NICE TO HAVE

- **Parakeet V3 (456 MB)** as an English fallback that needs none of the Python stack. Genuinely worth having installed even if code-switch works — it is the thing that still transcribes when the server does not.
- Any of the other 60-odd catalog models. Only downloaded models appear in the picker.
- LLM post-processing (`option+shift+space`) — off by default, needs an API key. Note the standing constraint (HANDOFF §11): **never send audio or transcripts to a cloud LLM in this project.**
- `ASTRO_CODESWITCH_LOCAL_DIR` — skips the 5.2 GB download if a locally quantized copy already exists. **Not applicable to a second machine** (§3).

### NOT required, despite appearances

- **Clicky / the agent integration.** `default_clicky_enabled()` returns `false` (`settings.rs:611`), so a fresh profile never tries to reach the dead port 5555. The `clicky_enabled: true` noted in HANDOFF §2 is the dev machine's _stored_ setting, not a default. A second machine is unaffected.
- **Full Xcode.** See above.
- **A paid Apple Developer Program membership** — _unless_ you take the notarization path in §2.

### Total footprint for a second machine

| Route                                                    | Download                                                | Disk after install                                                                                                                                                                                    |
| -------------------------------------------------------- | ------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| App only, English dictation (Parakeet V3)                | ~500 MB                                                 | ~500 MB                                                                                                                                                                                               |
| Prebuilt `.app` + code-switch server                     | 40 MB app + 731 MB venv + 5.18 GB weights ≈ **5.95 GB** | ~6 GB + a repo checkout                                                                                                                                                                               |
| **Build from source + code-switch server (recommended)** | + CLT ~3 GB, Rust ~1.5 GB, node_modules 230 MB          | **~14 GB peak** (measured, T-030), of which 2.5 GB is `src-tauri/target` and can be deleted after. An earlier estimate here said 19 GB / 8 GB of target; the release-only build is smaller than that. |

---

## 2. The signing and Gatekeeper path

### What the current signature actually is

Verified with `codesign -dvvv /Applications/Astro.app`:

```
Identifier=com.anand.astro
CodeDirectory ... flags=0x10000(runtime)          ← hardened runtime, good
TeamIdentifier=G8U744K8LN
Authority=Apple Development: anandthakkar2208@gmail.com (BA23N3SZ37)
Authority=Apple Worldwide Developer Relations Certification Authority
Authority=Apple Root CA
```

There is **no `Timestamp=` line** — the signature carries no secure timestamp,
which notarization requires. And:

```
$ xcrun stapler validate /Applications/Astro.app
Astro.app does not have a ticket stapled to it.
```

So: correctly signed with a valid certificate chain, hardened runtime on, **not
notarized, not stapled, and signed with a certificate type Gatekeeper does not
accept for distribution.**

### Why `spctl` says "accepted" here and will not elsewhere

```
$ spctl -a -vvv /Applications/Astro.app
/Applications/Astro.app: accepted
override=security disabled
$ spctl --status
assessments disabled
```

`override=security disabled` is the tell. **Gatekeeper assessment is switched
off on this machine**, so `spctl` is reporting a bypass, not a pass. On a stock
Mac with assessments enabled, an Apple-Development-signed, un-notarized app that
arrives carrying `com.apple.quarantine` is refused.

**An Apple Development certificate means: this app is for the machines of the
developer who built it.** It exists so Xcode can run your build locally and so
TCC has a stable identity to key permissions to. It is not a distribution
credential. Gatekeeper's first-launch policy accepts **Developer ID Application**
signatures with a valid notarization ticket, and Mac App Store apps. Apple
Development is neither, and — this is the part that catches people —
**`notarytool` will not notarize an Apple-Development-signed binary either.**
There is no "notarize what we already have" shortcut.

### The honest options, ranked

**(a) Developer ID Application + `notarytool` + `stapler` — the only clean path.**

Requires a **paid Apple Developer Program membership ($99/yr)**. A free Apple ID
issues Apple Development certificates only; Developer ID is a paid-membership
entitlement, and whether team `G8U744K8LN` already has one is a question for the
account holder, not something this audit can determine without credentials.
Given one: build with `APPLE_SIGNING_IDENTITY="Developer ID Application: … (G8U744K8LN)"`,
sign with `--timestamp --options runtime`, submit the `.dmg` to `xcrun notarytool
submit --wait`, then `xcrun stapler staple`. The recipient then double-clicks and
it opens, with no warning and nothing to disable. This is what you do when Astro
ships to people who are not on the team.

**(b) The recipient removes quarantine themselves.**

```bash
xattr -dr com.apple.quarantine /Applications/Astro.app
```

or System Settings → Privacy & Security → **Open Anyway**.

Be precise about what this gives up, because it is more than "clicking through a
warning". The quarantine flag is what triggers Gatekeeper's _first-launch_
assessment — signature validity, notarization ticket, and a check against
Apple's revocation and malware-signature feeds (XProtect). Stripping it
recursively skips that assessment for the whole bundle. Code-signing itself
still holds (the app is still signed, and macOS still enforces the seal at
runtime), so this is not "unsigned code now runs" — it is "**macOS never asked
Apple whether this build is known-bad, and never will**". If the certificate
were later revoked, a de-quarantined copy keeps launching. The recipient is
substituting their trust in the sender for Apple's check. That is a defensible
trade between two people who know each other, and an indefensible one for
anything wider.

Two practical notes: README says _"right-click → Open"_. On recent macOS
(Sequoia and later, and this machine is 26.6.2) **Control-click → Open no longer
bypasses Gatekeeper for un-notarized apps** — Apple removed that shortcut. The
current flow is: try to open, get refused, then System Settings → Privacy &
Security → "Open Anyway". The README's line is stale. Second: quarantine is set
by the _transport_. A browser download or AirDrop sets it; `scp`, `rsync`, or a
USB stick formatted APFS/HFS+ generally do not — so "it worked when I copied it
over" and "it was refused when I downloaded it" are both true and not a
contradiction.

**(c) Build from source on the collaborator's own machine.**

```bash
bun run build:macos
```

`scripts/build-macos.sh` resolves _that machine's_ identity from _that machine's_
keychain (`security find-identity -v -p codesigning`) and exports
`APPLE_SIGNING_IDENTITY`. No certificate is committed, no certificate is
transferred, and the app is signed by its own user. A locally built bundle was
never downloaded, so it carries no quarantine flag and Gatekeeper's first-launch
assessment never runs — **there is no Gatekeeper problem to solve at all.**

Pam wrote that script for a second reason that matters more day to day: with no
identity configured Tauri falls back to **ad-hoc** signing, whose code-directory
hash changes on _every_ build. macOS keys TCC grants to the signature, so each
rebuild looks like a brand-new app and Accessibility and Microphone are silently
dropped — the hotkey just stops working (HANDOFF §9.5, BUILD.md §5). The script
refuses to build rather than sign ad-hoc, and prints how to get a free
certificate. **Never run bare `bun run tauri build` on macOS**; its failure is
silent.

### Recommendation

**Take (c). Build from source on the collaborator's machine.**

The deciding argument is not signing, it is that **they need the checkout
regardless.** The code-switch server is `server/setup.sh` inside this repo, and
an installed `.app` cannot find a checkout it was not told about. Once the clone
exists, `bun run build:macos` costs one command and buys: no Gatekeeper
exception, no quarantine strip, no certificate handling, TCC grants that survive
rebuilds, and a collaborator who can actually change code — which is the point of
handing the project to a collaborator.

Take (a) only when Astro ships to someone who will never build it. Take (b) only
as a stopgap, with the trade in §2(b) said out loud to the person doing it.

Do **not** export or transfer the private key of `Apple Development:
anandthakkar2208@gmail.com (BA23N3SZ37)`. Signing as someone else is both an
Apple Developer Agreement violation and a real security handover: that key
speaks for this developer's identity on every machine it lands on.

---

## 3. The ASR problem — the part most likely to be missed

### What a fresh profile is configured to do

A profile with no stored settings takes these defaults (`src-tauri/src/settings.rs`):

| key                          | default                                                                                       | source                 |
| ---------------------------- | --------------------------------------------------------------------------------------------- | ---------------------- |
| `selected_model`             | `""` — nothing selected                                                                       | `default_model()` :543 |
| `http_asr_base_url`          | `http://127.0.0.1:8766`                                                                       | :547                   |
| `http_asr_autostart_command` | `./server/.venv/bin/python -m uvicorn server.asr.serve_http:app --host 127.0.0.1 --port 8766` | :565                   |
| `http_asr_autostart_cwd`     | `""`                                                                                          | :583                   |
| `http_asr_backends`          | one entry, `astro-codeswitch-http`                                                            | :587                   |

Both halves of that command are **relative to the repo root**, deliberately —
the previous default hardcoded one machine's home directory and failed for
everyone else (§9.1). Relative is the right call. It just means the command is
only meaningful when the working directory is a checkout.

### What actually happens when there is no checkout

Trace it (`managers/transcription.rs:708` → `http_asr_client.rs:305`):

1. `probe()` asks `GET /config` with the token. Nothing is listening →
   `ServerProbe::Unreachable`.
2. The command is non-empty, so Astro spawns it. `resolve_spawn_cwd("")`
   (`:548`) walks up from the process's working directory looking for
   `server/asr/serve_http.py`. For an installed `.app` that directory is `/`,
   there is nothing above it, and it returns `Ok(None)` — meaning "inherit,
   don't chdir". (`Command::current_dir("")` is a chdir to the _empty path_, not
   a no-op; that was the §9.1 bug and it is correctly fixed.)
3. `sh -c "./server/.venv/bin/python -m uvicorn …"` runs with cwd `/`.
   **The spawn succeeds** — `sh` exists. `sh` is what fails, one layer down.
   Verified by running it: `sh: ./server/.venv/bin/python: No such file or
directory`, exit 127.
4. That message is the entire content of `/tmp/wispr_asr_server.log`.
5. Astro now polls `probe()` once a second. `log_shows_active_download` (`:21`)
   looks for `Fetching`+`%`, `it/s]`, or `B/s]`; a `No such file` line matches
   none of them, so the fast path applies and the loop breaks at **90 seconds**.

**What the user sees:** they pick "Astro Code-Switch (local server)" in Settings
→ Models. The model-loading spinner sits there for a **minute and a half**.
Then:

```
ASR server didn't become healthy within 90s of starting it.

Last output from /tmp/wispr_asr_server.log:
sh: ./server/.venv/bin/python: No such file or directory
```

This is honest and diagnosable — the error names the log, the log names the
missing file. It is also 90 seconds of silence first, and it reads like a
Python problem to someone who has never been told the app needs a Python
server. That is the gap.

_The mitigating fact, again:_ they have to go looking for this. Onboarding never
offers this model (§0), and the recommended Parakeet V3 works without any of it.

### Getting a working backend on a clean machine

Use the **in-repo** server. Explicitly do not try to reproduce the dev machine's
setup — `docs/PROVENANCE.md` §2 documents why it cannot transfer:

- The running server on the dev machine is `wispr-local`, a **separate private
  checkout** at `~/Github_project_portfolio/wispr-local`, launched from a
  **miniconda env** (`~/miniconda3/envs/wispr`). Neither exists on a second Mac
  and `wispr-local` is not this repo.
- Its `GemmaE4B4bitAdapter` defaults to a **locally built quantization** at
  `wispr-local/research/decoder-quant/models/e4b-dec4bit` — a 5.1 GB
  `model.safetensors` dated 2026-07-22, produced by an uncommitted local
  pipeline. **It is not published anywhere.** It is not
  `astroanand/astro-code-switch-0.5_7.9B`, and it is not reproducible from this
  repository.
- So `ASTRO_CODESWITCH_LOCAL_DIR` — the "skip the download" escape hatch — has
  nothing to point at on a second machine. Do not copy it from the dev machine's
  notes; on a clean Mac it names a directory that is not there.

The in-repo server (`server/asr/`, `registry.py`, published weights) is the only
transferable path, and it is the path §4 walks. One consequence worth knowing:
the in-repo `serve_http.py` reports `model` in `/config` (`:132`,
`MODEL_ID = getattr(adapter, "model_repo", None)`), which the older `wispr-local`
server does not — so a second machine's transcription history will carry real
model attribution from day one, while the dev machine's 631 existing rows stay
`NULL`. The new install is the better-instrumented one.

---

## 4. Runbook

Copy-pasteable, in order. Every step has a verification. Anything that does not
produce the expected output — stop and check §5 rather than continuing.

Written for the recommended route: **build from source on the collaborator's own
machine.**

### Step 0 — confirm the machine can do this

```bash
uname -m && sw_vers -productVersion
```

Expected: `arm64` and `15.0` or later. If it prints `x86_64`, the app will build
and run but the code-switch model cannot — stop after Step 6 and use Parakeet V3.

### Step 1 — toolchain

```bash
xcode-select --install                                          # skip if already installed
curl -fsSL https://bun.sh/install | bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

**Verify:**

```bash
xcode-select -p && bun --version && rustc --version && python3 --version
```

Expected: a developer-dir path, a bun version, `rustc 1.8x`, `Python 3.1x` (≥3.10).

### Step 2 — a signing identity

```bash
security find-identity -v -p codesigning
```

Expected: at least one line like
`1) <SHA1> "Apple Development: you@example.com (TEAMID)"` and
`1 valid identities found`.

If it says `0 valid identities found`: open Xcode → Settings → Accounts, add
your Apple ID (free is fine), and let it create an Apple Development
certificate. Do **not** skip this — see §2(c) for why ad-hoc signing quietly
breaks the hotkey on every rebuild.

If it lists **more than one**, `build-macos.sh` will stop and ask you to choose:

```bash
export APPLE_SIGNING_IDENTITY="Apple Development: you@example.com (TEAMID)"
```

### Step 3 — clone

> **Precondition — RESOLVED 2026-09-01.** `origin/astro` was 27+ commits behind
> local `astro`; it was pushed and the remote tip is now `6c97a61` (verified with
> `git ls-remote`). A clone taken now contains `scripts/build-macos.sh`, the
> `build:macos` package script, the `jinja2` pin, `/config`'s `model` field, and
> `docs/` + `HANDOFF.md`. The verify below still catches a stale clone, so run it.

```bash
git clone -b astro https://github.com/astroanand-6e/astro-dict-ally.git
cd astro-dict-ally
```

**Verify — this is the step people get wrong:**

```bash
git rev-parse --abbrev-ref HEAD && ls server/asr/serve_http.py
```

Expected: `astro`, and the path echoed back. If HEAD says `main`, you have
upstream Handy (1 commit), not Astro — re-clone with `-b astro`.

Then check you got a clone recent enough to follow the rest of this document.
Branch name alone does not tell you that:

```bash
ls scripts/build-macos.sh && grep -c jinja2 server/requirements.txt
```

Expected: the path echoed back, and `1`. A missing `build-macos.sh` or a `0`
means you have a stale `astro` — see the note above. The clone itself is quick
(measured: **~3 s**, 14 MB of history); it is not where the time goes.

### Step 4 — frontend deps and the VAD blob

```bash
bun install
mkdir -p src-tauri/resources/models
curl -o src-tauri/resources/models/silero_vad_v4.onnx \
  https://blob.handy.computer/silero_vad_v4.onnx
```

**Verify:**

```bash
ls -l src-tauri/resources/models/silero_vad_v4.onnx
```

Expected: roughly **1.7 MB**. If it is a few hundred bytes you downloaded an
error page — delete and retry.

### Step 5 — build

```bash
bun run build:macos
```

(If cmake complains: `CMAKE_POLICY_VERSION_MINIMUM=3.5 bun run build:macos`.)

Expected: `Signing identity: Apple Development: …` early on, then a long Rust
build, ending with a bundle path. A warning about `FoundationModels` / Apple
Intelligence stubs is expected with CLT-only and is fine, and so is
`Warn skipping app notarization, no APPLE_ID & APPLE_PASSWORD …` — this route
deliberately does not notarize (§2).

**Measured (T-030): 4 minutes, and 2.5 GB in `src-tauri/target`.** An earlier
draft said 15–40 min and ~8 GB. Read the measured figure as a floor: the machine
it was taken on already had `~/.cargo/registry` populated, so it excludes crate
downloads, and a machine that has never built a Rust project pays those on top.
Budget the higher number, and be pleasantly surprised rather than the reverse.

You get two bundles, not one: `bundle/macos/Astro.app` and a signed
`bundle/dmg/Astro_0.0.1_aarch64.dmg`. Install from the `.app` — see §2 for why
the `.dmg` is the worse choice on a second machine (a downloaded or AirDropped
`.dmg` arrives quarantined; a locally built `.app` never is).

**Verify:**

```bash
/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' \
  src-tauri/target/release/bundle/macos/Astro.app/Contents/Info.plist
codesign -dv --verbose=2 \
  src-tauri/target/release/bundle/macos/Astro.app 2>&1 | grep -E 'Authority|Identifier'
```

Expected: `Astro`; `Identifier=com.anand.astro`; and an `Authority=Apple
Development: …` line. If you see `Signature=adhoc`, Step 2 did not take —
go back, do not install this bundle.

Verified (T-030) — the actual output of that second command:

```
Identifier=com.anand.astro
Authority=Apple Development: … (…)
Authority=Apple Worldwide Developer Relations Certification Authority
Authority=Apple Root CA
```

Three `Authority` lines, a real leaf certificate, and no `adhoc` anywhere —
from a clone where nothing exported `APPLE_SIGNING_IDENTITY` by hand.
`build-macos.sh` found the identity in the keychain itself, which is the whole
point of using it over `bun run tauri build`.

### Step 6 — install, grant permissions, get English dictation working

```bash
cp -R src-tauri/target/release/bundle/macos/Astro.app /Applications/
open /Applications/Astro.app
```

Onboarding runs: Accessibility → model → agent → done. Grant Accessibility when
asked, pick **Parakeet V3** (456 MB, marked Recommended), and let it download.
Grant Microphone the first time you record.

**Verify:**

```bash
xattr /Applications/Astro.app          # must NOT list com.apple.quarantine
```

Then the real test: press and **hold** `option + space`, say something, release.
The text should appear in the focused app.

If the hotkey does nothing, Accessibility is not granted — System Settings →
Privacy & Security → Accessibility, and make sure the entry named **Astro** is
on. (A stale `handy` entry from an old build may also be listed; remove it.)

**Stop here if you only need English.** Everything below is the code-switch model.

### Step 7 — the ASR server venv

```bash
./server/setup.sh
```

Expected: `==> creating venv in server/.venv`, then `==> installing
dependencies (a few minutes…)`, then `done.` and a printed absolute path —
**copy that path**, Step 9 needs it.

**Verify — this catches the §9.9 defect before it costs you a 5 GB download:**

```bash
./server/.venv/bin/python -m pip show jinja2 | head -2
./server/.venv/bin/python -c "import importlib.util as u; print(u.find_spec('server.asr.serve_http'))"
```

Expected: `Name: jinja2` / `Version: 3.1.6`, and a `ModuleSpec` pointing at
`server/asr/serve_http.py`. The second command **must be run from the repo
root** — that is exactly the working-directory assumption the autostart command
makes. `None` here means the app's autostart will fail the same way.

### Step 8 — the token

Astro creates this itself on first run of the HTTP-ASR client, but check it now
so a permissions problem does not masquerade as a server problem:

```bash
ls -l ~/Library/Application\ Support/com.anand.astro/asr-token
```

Expected: a file with mode `-rw-------` (0600). The server **refuses to start**
if the token file is group- or world-readable (`serve_http.py:61`) — it is not
paranoia, the endpoints carry microphone audio. If the file does not exist yet,
it will appear the first time you select the code-switch model; come back and
re-check the mode then.

### Step 9 — point Astro at the checkout, and select the model

In Astro: **Settings → Models → Astro Code-Switch → Server directory** — paste the
absolute path `setup.sh` printed in Step 7. This is mandatory for the installed
`/Applications/Astro.app` (its working directory is `/`; see §3). If you are
running from the checkout via `bun run tauri dev`, leave it blank — Astro finds
it.

Then, on a fresh cache, **Astro Code-Switch (local server)** shows a Download
button rather than being directly selectable — `is_downloaded` now reflects
the real state of the Hugging Face cache (T-036), same as every other model.
Click it.

**Expect a long first download.** Astro starts the server itself, and the
server downloads **5.18 GB** of weights before it can answer anything.
`ensure_running` detects the download in the log and keeps waiting (up to 30
minutes) instead of failing at 90 s, and the Models tab now shows this as
live progress — a real percentage once the weights file's tqdm bar appears,
an indeterminate (but visibly moving) bar during the earlier "Fetching N
files" phase, never a frozen 0%. Watch the raw log too if you want:

```bash
tail -f /tmp/wispr_asr_server.log
```

Expected: `huggingface_hub` progress bars (`Fetching … %`, `B/s]`), then uvicorn
startup lines, then `Uvicorn running on http://127.0.0.1:8766`. The model
auto-selects itself once the download completes — no second click needed.

### Step 10 — verify the server is actually answering

Two checks, and they answer different questions.

**Liveness — unauthenticated by design:**

```bash
curl -s http://127.0.0.1:8766/health
```

Expected: `{"status":"ok"}` and nothing more. `/health` deliberately reveals no
backend or mode — that would be free reconnaissance for anything scanning
loopback ports.

**Identity — authenticated, and this is the one that matters (T-012,
`http_asr_client.rs:197-210`):**

```bash
curl -s -H "x-wispr-token: $(cat ~/Library/Application\ Support/com.anand.astro/asr-token)" \
  http://127.0.0.1:8766/config
```

Expected, from the in-repo server — this is the measured response, byte for
byte (T-030):

```json
{
  "backend": "gemma-e4b-4bit",
  "mode": "off",
  "model": "astroanand/astro-code-switch-0.5_7.9B"
}
```

`model` is the **Hugging Face repo id**, not a path into your cache. An earlier
draft of this document showed a `~/.cache/huggingface/…/snapshots/…` path and
that was wrong: `serve_http.py` captures `MODEL_ID` _before_ calling
`adapter.load()`, precisely because `load()` rewrites `model_repo` to a
snapshot directory, and a cache directory identifies a checkout on one machine
rather than a model. So a repo id here is the check passing, not failing.

A **path** in this field means the server was pointed at unpublished local
weights — `ASTRO_CODESWITCH_LOCAL_DIR` is set. Unset it; the path names the dev
machine's own quantization and exists on no other Mac (`docs/PROVENANCE.md`
§2).

`/health` succeeding proves only that _something_ holds port 8766 — any
webserver passes it. `/config` succeeding proves it is **Astro's** server,
because it read Astro's 0600 token file. Astro will not send microphone audio to
a server it cannot authenticate, and `ensure_running` refuses to adopt one
(`http_asr_client.rs:311`). If `/health` is fine but `/config` returns 401 or
HTML, something else has the port — §5.

### Step 11 — end to end

Hold `option + space`, say a sentence mixing English and Hindi, release. Text
appears. Then confirm it was attributed:

```bash
sqlite3 ~/Library/Application\ Support/com.anand.astro/history.db \
  "select model, backend, language from transcription_history order by rowid desc limit 1;"
```

Expected: `backend` = `http-asr/gemma-e4b-4bit`, `model` = a real model id (the
in-repo server reports one; see `docs/PROVENANCE.md`). Both `NULL` means you are
talking to an older server, not this repo's.

### Measured wall-clock — what this actually costs

Executed end to end on 2026-09-01 (M-series Mac, ~50 Mbit effective to Hugging
Face, warm pip cache). These are measured, not estimated:

| Step                                                   | Wall clock              | Notes                                                                                                                                                                                                                                                                                                                                                                                                          |
| ------------------------------------------------------ | ----------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 3 — clone                                              | **3 s**                 | 14 MB of history. Negligible.                                                                                                                                                                                                                                                                                                                                                                                  |
| 4 — `bun install` + VAD blob                           | **<5 s**                | Bun's global cache was already warm, so this is a floor, not a typical number. Expect a minute or two on a machine that has never run `bun install`. The blob is 1.8 MB.                                                                                                                                                                                                                                       |
| 5 — `bun run build:macos`                              | **238 s (4 min)**       | Release bundle, and it produced the `.app` _and_ a signed `.dmg`. `src-tauri/target` came out **2.5 GB**, not the 8 GB estimated above. Caveat, and it matters: `~/.cargo/registry` was already populated (640 MB) on this machine, so crate _downloads_ are not in this number. No `sccache` or shared `CARGO_TARGET_DIR` was in play — the object code really was compiled into this clone's empty `target`. |
| 7 — `server/setup.sh`                                  | **39 s**                | Warm pip cache. Cold, budget a few minutes: it pulls ~732 MB of wheels (mlx, transformers, torch-free but still large). Resulting `server/.venv` measured **732 MB**.                                                                                                                                                                                                                                          |
| 9 — first server start, including the weights download | **866 s (14 min 26 s)** | 9 small files in the first ~20 s, then a single 5.1 GB safetensors blob at ~6 MB/s. Startup then completes in seconds.                                                                                                                                                                                                                                                                                         |
| 10–11 — first transcription                            | **0.9 s**               | 13.9 s clip. A second clip (8.3 s) took 0.6 s. Model is already warm; nothing reloads per request.                                                                                                                                                                                                                                                                                                             |

**Clone → working code-switch transcription: about 16 minutes**, and ~15 of
those are one 5.1 GB download you cannot avoid or parallelise.

**Clone → installed, signed `.app` with English dictation: about 10 minutes**
(4 min build + the 456 MB Parakeet V3 download + granting permissions).

**Clone → everything, both paths, start to finish: about 25 minutes** on a fast
link. Worth knowing: Steps 4–5 and Step 9 are independent, so if you are in a
hurry you can start the build and then kick off the weights download in a second
terminal rather than waiting for one before the other.

Two things that are _not_ on the critical path, despite looking like they are:

- The venv. 39 s warm, minutes cold — either way it is noise next to the
  download, so there is no value in trying to skip it.
- The 9 small config/tokenizer files. They finish before you have finished
  reading the log line that announced them.

Two honest caveats on the number above:

- A slower link scales the 14 minutes linearly and nothing else. On a 10 Mbit
  connection this is an hour and a half, all of it Step 9.
- Second and subsequent machines on the same account do **not** get to reuse
  anything: the Hugging Face cache is per-machine. There is no warm path.

---

## 5. Failure modes

| Symptom                                                                                                                                                                            | Cause                                                                                                                                                                                                                                                                                                                                           | Fix                                                                                                                                                                                                                                                                                                                                                                                     |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **"Astro cannot be opened because Apple cannot check it for malicious software"**                                                                                                  | The build is signed with an Apple Development certificate and not notarized, and the copy you have carries `com.apple.quarantine` (set by browser download or AirDrop). §2.                                                                                                                                                                     | Build it locally (§2c, recommended — no quarantine is ever set), or `xattr -dr com.apple.quarantine /Applications/Astro.app` accepting §2(b)'s trade. **Control-click → Open no longer works on macOS 15+** despite what README says; use System Settings → Privacy & Security → Open Anyway.                                                                                           |
| **Hotkey stops working after every rebuild**                                                                                                                                       | Bare `bun run tauri build` signs **ad-hoc**; the cdhash changes each build, macOS sees a new app, and TCC silently drops Accessibility and Microphone. HANDOFF §9.5.                                                                                                                                                                            | Always `bun run build:macos`. If it already happened, re-grant in System Settings → Privacy & Security → Accessibility, and remove any stale duplicate entries.                                                                                                                                                                                                                         |
| **Hotkey does nothing, first install**                                                                                                                                             | Accessibility not granted. The entitlement lets Astro _ask_; it does not grant.                                                                                                                                                                                                                                                                 | System Settings → Privacy & Security → Accessibility → enable **Astro**.                                                                                                                                                                                                                                                                                                                |
| **Recording produces silence**                                                                                                                                                     | Microphone TCC not granted, or the wrong input device is selected.                                                                                                                                                                                                                                                                              | Grant Microphone; check Settings → Audio.                                                                                                                                                                                                                                                                                                                                               |
| **App shows as "handy" in System Settings**                                                                                                                                        | An old bundle from before `mainBinaryName: "Astro"`. HANDOFF §9.3.                                                                                                                                                                                                                                                                              | Delete the old bundle and the stale TCC row; re-grant against **Astro**.                                                                                                                                                                                                                                                                                                                |
| **Code-switch model spins ~90 s, then "ASR server didn't become healthy within 90s… sh: ./server/.venv/bin/python: No such file or directory"**                                    | Installed `.app`, working directory `/`, relative autostart command resolves to nothing. §3.                                                                                                                                                                                                                                                    | Settings → Models → Astro Code-Switch → Server directory = the absolute checkout path `setup.sh` printed.                                                                                                                                                                                                                                                                               |
| **"ASR server working directory does not exist: …"**                                                                                                                               | A Server directory _is_ set, but the path is wrong or was moved. `resolve_spawn_cwd` :553.                                                                                                                                                                                                                                                      | Fix the path. It must be the **repo root**, not `server/` — the module is `server.asr.serve_http`.                                                                                                                                                                                                                                                                                      |
| **Server installs cleanly, downloads all 5.18 GB, and only then dies:** `ImportError: apply_chat_template requires jinja2 to be installed. / Application startup failed. Exiting.` | The worst shape a missing dep can take. `transformers` treats `jinja2` as optional, `mlx-vlm`'s `apply_chat_template` needs it, and that sits on the model-load path during FastAPI startup — so pip reports success, the port binds, the weights download in full, and it fails minutes later naming a package nobody asked for. HANDOFF §9.9. | **A venv created from current `server/requirements.txt` is fine** (`jinja2==3.1.6` was added in `a9f0565`). A venv built earlier is not retroactively fixed: `./server/.venv/bin/python -m pip install -r server/requirements.txt`. Step 7's verify catches this _before_ the download. Rule of thumb: **any startup abort after a completed download is a dependency, not the model.** |
| **"Refusing to use the server already listening at http://127.0.0.1:8766: it rejected Astro's token…"**                                                                            | Something else holds port 8766 — most often a `wispr-local` uvicorn, or a stale Astro-spawned server whose token file changed under it. Astro refuses to adopt a server it cannot authenticate rather than hand a stranger microphone audio (`ensure_running` :311).                                                                            | `lsof -nP -iTCP:8766 -sTCP:LISTEN` to see who has it; stop it, or point Settings → Models at a different port.                                                                                                                                                                                                                                                                          |
| **`/health` returns `{"status":"ok"}` but `/config` returns 401**                                                                                                                  | Same as above — a foreign server on the port. `/health` is unauthenticated by design and _anything_ listening passes it; only `/config` proves identity.                                                                                                                                                                                        | As above.                                                                                                                                                                                                                                                                                                                                                                               |
| **`setup.sh` exits immediately: "the ASR server needs Apple Silicon — MLX has no CPU or Intel path"**                                                                              | Intel Mac. No workaround exists — MLX has no CPU backend. `setup.sh:12`.                                                                                                                                                                                                                                                                        | Use an in-process model (Parakeet V3, Whisper). English dictation works fully; code-switch does not.                                                                                                                                                                                                                                                                                    |
| **`setup.sh`: "Python 3.10+ required"**                                                                                                                                            | The `python3` on PATH is too old.                                                                                                                                                                                                                                                                                                               | `PYTHON=/opt/homebrew/bin/python3.12 ./server/setup.sh`.                                                                                                                                                                                                                                                                                                                                |
| **Server refuses to start: "WISPR_HTTP_TOKEN_FILE … is group/world readable"**                                                                                                     | The token file's mode is not 0600. Astro writes it 0600 before any content; a manual copy or a permissive umask can widen it.                                                                                                                                                                                                                   | `chmod 600 ~/Library/Application\ Support/com.anand.astro/asr-token`. Do not work around it by unsetting the check — the endpoint carries microphone audio.                                                                                                                                                                                                                             |
| **Cloned and the app looks like a different project**                                                                                                                              | GitHub's default branch is `main`, a 1-commit shallow clone of upstream Handy. HANDOFF §9.4, still open.                                                                                                                                                                                                                                        | Re-clone with `-b astro`.                                                                                                                                                                                                                                                                                                                                                               |
| **`ASTRO_CODESWITCH_LOCAL_DIR` set, server cannot find the model**                                                                                                                 | The path names the dev machine's unpublished local quantization. It does not exist on any other Mac. `docs/PROVENANCE.md` §2.                                                                                                                                                                                                                   | Unset it and let `snapshot_download` fetch the published weights.                                                                                                                                                                                                                                                                                                                       |
| **Build fails at codesign**                                                                                                                                                        | `APPLE_SIGNING_IDENTITY` names a certificate this keychain does not hold.                                                                                                                                                                                                                                                                       | `unset APPLE_SIGNING_IDENTITY` and re-run `bun run build:macos` so it auto-detects; or export the exact string from `security find-identity -v -p codesigning`.                                                                                                                                                                                                                         |
| **Build fails in cmake**                                                                                                                                                           | Known upstream policy-version issue.                                                                                                                                                                                                                                                                                                            | `CMAKE_POLICY_VERSION_MINIMUM=3.5 bun run build:macos`.                                                                                                                                                                                                                                                                                                                                 |
| **Build fails linking ONNX Runtime on an Intel Mac**                                                                                                                               | No prebuilt ORT for x86_64 macOS.                                                                                                                                                                                                                                                                                                               | `brew install onnxruntime`; `build-macos.sh` picks it up automatically (`:78-85`), or set `ORT_LIB_LOCATION` / `ORT_PREFER_DYNAMIC_LINK=1` by hand.                                                                                                                                                                                                                                     |
| **Port 8766 is already held by `…/miniconda3/envs/wispr/bin/python -m uvicorn wispr.asr.serve_http:app`**                                                                          | Not a mistake and not a stale process — that is `wispr-local`, the separate project whose server the _shipped_ app currently talks to (`docs/PROVENANCE.md`). On a machine that has both, this repo's server and that one want the same port.                                                                                                   | Nothing to fix on a fresh machine, which has no `wispr-local`. On a machine that does: leave it alone and give this repo's server another port rather than killing a running service. Astro will not adopt it anyway — its token differs, so `/config` returns 401 and `ensure_running` refuses (`:311`), which is the check working.                                                   |
| **`curl` to the server fails with "Immediate connect fail … Operation not permitted"**                                                                                             | Not the server. Something is denying the _client_ a loopback connection — a sandbox, a network-extension content filter, or a corporate endpoint agent. Distinguishable from a dead server: a dead server gives "connection refused", this gives "operation not permitted" and reports 000 rather than an HTTP status.                          | Check with `lsof -nP -iTCP:8766 -sTCP:LISTEN` — if something is listening, the port is fine and the restriction is on the caller.                                                                                                                                                                                                                                                       |
| **First code-switch load appears to hang for many minutes**                                                                                                                        | Not a hang — the 5.18 GB download runs inside the Python process before the server can answer `/health` at all. `ensure_running` detects `huggingface_hub`'s progress output and extends its patience to 30 min (`:370-395`).                                                                                                                   | `tail -f /tmp/wispr_asr_server.log`. If you see progress bars, wait.                                                                                                                                                                                                                                                                                                                    |

---

## Appendix — documentation defects found while writing this

Defects 1–3 were reported by the T-026 audit and **fixed in T-031** (README.md).
They are kept here as the record of what was wrong, not as open items.

1. **`README.md:83` tells you to build with `bun run tauri build`** — the exact
   command BUILD.md §5 and HANDOFF §9.5 say to never run on macOS, because it
   signs ad-hoc and silently revokes the TCC grants. README never mentions
   `bun run build:macos` at all; it offers the manual `export
APPLE_SIGNING_IDENTITY` dance the script exists to replace. README should say
   `bun run build:macos`.
2. **`README.md:112-114` — "use **right-click → Open**"** is stale on macOS 15 and later
   (this machine is 26.6.2). Control-click → Open no longer bypasses Gatekeeper
   for un-notarized apps; the flow is System Settings → Privacy & Security →
   "Open Anyway".
3. **`README.md:62` — "a Mac with Apple Silicon (M1 or later — MLX has no Intel
   path)"** overstates it as a requirement for the whole app. MLX is required by
   the **ASR server** only; every in-process engine is ONNX/GGML and BUILD.md
   documents a working Intel build path. The accurate statement is "Apple
   Silicon required for the code-switch model".
4. **Fixed in T-031.** All three of the above now read correctly in README.md:
   the build command is `bun run build:macos`, the Gatekeeper flow is System
   Settings → Privacy & Security → Open Anyway, and Apple Silicon is scoped to
   the code-switch model. README's troubleshooting table carried stale copies of
   the first two; those were corrected in the same pass.

5. **Found while executing this runbook (T-030), and still open: `origin/astro`
   is 27 commits behind local `astro`.** This is the one defect that stops a
   collaborator cold, because every other instruction here assumes a clone that
   has `scripts/build-macos.sh`, the `jinja2` pin and `/config`'s `model`
   field, and today's clone has none of them. Only the integrator can fix it.
   See the note on Step 3.

6. **Step 10's expected `/config` output was wrong** — it showed a local
   snapshot path where the server actually returns the Hugging Face repo id.
   Corrected in place. A reader following the old text would have read a healthy
   server as a misconfigured one, and gone looking for a variable that was never
   set.

7. **No code defect found in the fresh-install defaults.** The relative
   autostart command (`settings.rs:565`) and the empty cwd (`:583`) are both
   correct and correctly documented; the §9.1 `current_dir("")` bug is really
   fixed. The residual sharp edge is a UX one — 90 seconds of spinner before an
   accurate error — not a wrong default.
