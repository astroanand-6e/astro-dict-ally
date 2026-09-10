# Transcription provenance

Two things live here: what Astro now records about the origin of each
transcription, and a documented divergence between the ASR server this repo
ships and the one the installed app is actually talking to.

Written 2026-09-01 against `astro` at `8a3f9c9`.

---

## 1. Why the columns exist

`transcription_history` had no column naming the model, the engine, or the
language that produced a row. The T-017 corpus triage (`eval/corpus_triage.md`)
hit the consequence directly: 631 recorded clips, two of which are rendered in
Devanagari while the other 629 are Roman, and **nothing in the database can say
what produced any of them**. The two anomalies cannot be explained, and the
corpus cannot be sliced by model version, because the evidence was never
captured.

`transcription_history` therefore gained three nullable columns:

| column     | what it holds                             | example                                           |
| ---------- | ----------------------------------------- | ------------------------------------------------- |
| `model`    | the concrete model that decoded the audio | `astroanand/astro-code-switch-0.5_7.9B`           |
| `backend`  | the engine/adapter that ran               | `http-asr/gemma-e4b-4bit`, `transcribe-cpp/Metal` |
| `language` | the resolved language actually in force   | `auto`, `en`                                      |

All three are `NULL`-able with no default, and the migration does not back-fill.
The 631 pre-existing rows keep `NULL` in all three, which is the truth about
them: unattributable. A back-fill with today's model id would have manufactured
evidence for exactly the question the columns exist to answer.

### Migration shape

The columns are added by `history::LATE_MIGRATIONS`, appended at the **tail** of
the combined list built by `agent_store::build_migrations()` — after
`AGENT_STORE_MIGRATIONS`, not inside `history::MIGRATIONS`.

`rusqlite_migration` addresses migrations by position and runs only those at an
index `>= user_version`. Every existing install sits at
`MIGRATIONS.len() + AGENT_STORE_MIGRATIONS.len()` (verified: the live
`history.db` is at `user_version = 7`). Inserting the new entry in the middle
would renumber the agent-store migrations onto indices already recorded as
applied — the `ALTER`s would never run, and the (idempotent `IF NOT EXISTS`)
agent-store statements would re-run in their place. The failure mode is a schema
change that appears to succeed and does nothing, so growth here is append-only
at the tail, permanently. `provenance_columns_reach_an_already_migrated_database`
in `agent_store.rs` pins this.

### What can and cannot be captured

For every engine that runs inside Astro's own binary (transcribe-cpp, Parakeet,
Moonshine, SenseVoice, GigaAM, Canary, Cohere), `model` is the model id the
engine was actually loaded with and `backend` names the adapter.

For the HTTP-ASR engine — the one the user actually runs — the weights live in a
separate local process, so Astro does not know the model. It asks: the client
caches the authenticated `/config` body it already fetches to prove the server's
identity, and reads `backend` and `model` out of it.

**Today, against the running server, `model` is `NULL`.** The server on
`127.0.0.1:8766` answers:

```
$ curl -H 'x-wispr-token: …' http://127.0.0.1:8766/config
{"backend":"gemma-e4b-4bit","mode":"off"}
```

No model id. So a row recorded now carries `backend = "http-asr/gemma-e4b-4bit"`
and `model = NULL`. `model` is explicitly _not_ filled from
`settings.selected_model`: that value is `astro-codeswitch-http`, which names an
entry in the settings list, not a model, and recording it would be precisely the
invented attribution this work is meant to prevent.

`server/asr/serve_http.py` in this repo now reports `model` in `/config` (read
from the adapter _before_ `load()`, because `load()` rewrites `model_repo` to a
local snapshot cache path). A client talking to the in-repo server will record a
real model id; the key is absent from older servers, and the client treats
absent and `null` identically as "unknown".

Nothing is surfaced in the UI. This is data capture only.

---

## 2. The divergence: the shipped app is not running this repo's server

`settings_store.json` (live user state — read here, **not** modified) has:

```json
"http_asr_autostart_command": "/Users/anand/miniconda3/envs/wispr/bin/python -m uvicorn wispr.asr.serve_http:app --host 127.0.0.1 --port 8766",
"http_asr_autostart_cwd": "/Users/anand/Github_project_portfolio/wispr-local",
"http_asr_base_url": "http://127.0.0.1:8766",
"selected_model": "astro-codeswitch-http",
"selected_language": "auto"
```

and the process listening on 8766 is exactly that:

```
/Users/anand/miniconda3/envs/wispr/bin/python -m uvicorn wispr.asr.serve_http:app --host 127.0.0.1 --port 8766
```

So every one of the 631 clips was produced by **`wispr-local`**, a separate
checkout at `~/Github_project_portfolio/wispr-local`, not by `server/asr/` in
this repo. The repo's own default (`default_http_asr_autostart_command`) is
`./server/.venv/bin/python -m uvicorn server.asr.serve_http:app …` with the
checkout as the working directory; that default applies to fresh installs only,
and `apply_settings_migrations` deliberately rewrites just one exact legacy
string, so a store carrying the `wispr-local` command is left alone by design.

### Correcting the card's premise

The task that produced this document stated the live backend was
`mlx-whisper-large-v3-turbo`. **It is not.** `wispr-local` does contain
`mlx_whisper_backend.py`, but its `serve_http.py` defaults to
`WISPR_HTTP_BACKEND = "gemma-e4b-4bit"`, the environment does not override it,
and the running server confirms `"backend":"gemma-e4b-4bit"`. The 631 clips came
from the Gemma code-switch adapter, not from MLX Whisper.

### What is actually different between the two servers

`script_normalizer.py` (20 KB), `base.py` and `__init__.py` are byte-identical
between the two checkouts. The differences are:

- **`serve_http.py`** — the repo copy imports `make_adapter` from a new local
  `registry.py` (`wispr-local` imports it from `..cli`) and documents the
  in-repo launch command. `BACKEND`/`MODE` defaults are the same
  (`gemma-e4b-4bit` / `off`), and both copies refuse to start without
  `WISPR_HTTP_TOKEN_FILE` — which is how the app authenticates to either.
- **`gemma_backend.py`** — model resolution differs, and this is the part that
  matters for provenance. `wispr-local`'s `GemmaE4B4bitAdapter` defaults to a
  **locally built quantization** at
  `wispr-local/research/decoder-quant/models/e4b-dec4bit` (present on this
  machine: a 5.1 GB `model.safetensors` dated 2026-07-22, produced by
  `wispr-local` commit `ed0d07d` "Track A: decoder quantization scripts…"). The
  repo copy defaults to the _published_ weights
  `astroanand/astro-code-switch-0.5_7.9B`, downloading them unless
  `ASTRO_CODESWITCH_LOCAL_DIR` points at a local build.
- **`registry.py`** exists only in this repo, and it lists only the three Gemma
  adapters. `wispr-local` additionally carries `mlx_whisper_backend.py`,
  `parakeet_backend.py` and `qwen_backend.py`, reachable through its `cli`.

The practical consequence: **the model that produced the corpus is an
unpublished local build.** It is not `astroanand/astro-code-switch-0.5_7.9B`, it
is not reproducible from this repository, and it has no version string beyond a
path and a file date. Even with the new `model` column, a row recorded against
the current server can only ever say "unknown model behind
`http-asr/gemma-e4b-4bit`" until the server is either upgraded to report its
model or switched to the in-repo one.

Also relevant to the Devanagari question: the live server runs with
`MODE = "off"`, so `ScriptNormalizer` is not constructed and the two Devanagari
transcripts are raw decoder output, not a normalisation artefact.

### Pointing Astro at the in-repo server

**Not done here, and it should not be done without asking.** Switching the ASR
backend changes what the user's dictation actually runs on, and the in-repo path
downloads ~4.8 GB of weights on first use. Recorded so the choice is available:

1. `./server/setup.sh` from the repo root — creates `server/.venv` and installs
   `server/requirements.txt`. It prints the absolute checkout path to use below.
2. Stop the running `wispr-local` uvicorn on port 8766 (it holds the port, and
   `ensure_running` will not adopt a server it cannot authenticate).
3. Settings → Models → Astro Code-Switch, set:
   - command: `./server/.venv/bin/python -m uvicorn server.asr.serve_http:app --host 127.0.0.1 --port 8766`
   - working directory: the repo root printed in step 1 (an installed `.app` has
     working directory `/`, so this cannot be left blank there).
4. To keep using the existing local quantization rather than downloading the
   published weights, export `ASTRO_CODESWITCH_LOCAL_DIR=…/wispr-local/research/decoder-quant/models/e4b-dec4bit`
   for the server process. That also keeps the model identical across the
   switch, so a before/after comparison measures the server change alone.

After the switch, `/config` reports a model id and new history rows carry it.
Rows recorded before it stay `NULL`, and stay honest.
