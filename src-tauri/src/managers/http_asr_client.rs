use anyhow::{anyhow, Result};
use serde::Deserialize;
use std::io::{Cursor, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// stdout/stderr of the spawned Python/MLX server both land here — see
/// `ensure_running`.
const ASR_SERVER_LOG_PATH: &str = "/tmp/wispr_asr_server.log";

/// The first activation of the code-switch model triggers a ~4.8GB
/// `huggingface_hub.snapshot_download` inside the Python server, which can
/// take much longer than a normal cold model load on a slow connection.
/// `huggingface_hub`'s tqdm progress bars land in the log we're already
/// redirecting stdout to, so we can tell "still downloading" apart from
/// "actually crashed" by grepping for its output shape instead of guessing
/// a single fixed timeout for both cases.
pub(crate) fn log_shows_active_download(log_tail: &str) -> bool {
    (log_tail.contains("Fetching") && log_tail.contains('%'))
        || log_tail.contains("it/s]")
        || log_tail.contains("B/s]")
}

/// Pulls a byte-level `(downloaded, total)` out of the most recent
/// `huggingface_hub` tqdm line in `log_tail`, e.g.
/// `model.safetensors: 45%|████▌     | 2.16G/4.79G [00:38<00:47, 55.2MB/s]`.
///
/// tqdm's own file-count bar (`Fetching 12 files: 100%|...`) has no byte
/// totals, and other lines may simply not match — both return `None`, which
/// callers must treat as "alive but no number to show" rather than 0%.
///
/// Searches the whole tail and keeps the *last* match, since multiple bars
/// (the file-count bar and one or more per-file bars) can interleave in the
/// log across a multi-file snapshot download.
pub(crate) fn parse_download_progress(log_tail: &str) -> Option<(u64, u64)> {
    use std::sync::OnceLock;
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(
            r"\d+%\|[^|]*\|\s*([\d.]+)\s*([KMGT]?)i?B?/\s*([\d.]+)\s*([KMGT]?)i?B?\s*\[",
        )
        .expect("static regex is valid")
    });
    let caps = re.captures_iter(log_tail).last()?;
    let (d_val, d_unit) = (caps.get(1)?.as_str(), caps.get(2)?.as_str());
    let (t_val, t_unit) = (caps.get(3)?.as_str(), caps.get(4)?.as_str());
    // The file-count bar (`Fetching N files: 45%|...| 5/12 [...it/s]`) matches
    // the same shape with plain integers and no unit — reject it here rather
    // than reporting a fabricated "5 of 12 bytes" progress. A byte-scale line
    // always has a unit suffix or a decimal point on at least the numbers
    // tqdm's `unit_scale` formatter produces.
    let looks_byte_scaled = |value: &str, unit: &str| !unit.is_empty() || value.contains('.');
    if !looks_byte_scaled(d_val, d_unit) || !looks_byte_scaled(t_val, t_unit) {
        return None;
    }
    let downloaded = parse_byte_size(d_val, d_unit)?;
    let total = parse_byte_size(t_val, t_unit)?;
    (total > 0).then_some((downloaded, total))
}

/// tqdm's `unit_scale` formatting uses 1024-based prefixes (despite printing
/// the SI-looking `K`/`M`/`G`/`T`, no `i`), so the multiplier ladder matches.
fn parse_byte_size(value: &str, unit: &str) -> Option<u64> {
    let value: f64 = value.parse().ok()?;
    let multiplier = match unit {
        "K" => 1024.0,
        "M" => 1024.0 * 1024.0,
        "G" => 1024.0 * 1024.0 * 1024.0,
        "T" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => 1.0,
    };
    Some((value * multiplier) as u64)
}

/// Best-effort read of the last `max_bytes` of the ASR server log, for
/// surfacing in errors. Never fails the caller — a log we can't read yet
/// (e.g. not flushed) just means an emptier error message, not a crash.
fn read_log_tail(max_bytes: u64) -> String {
    let Ok(mut file) = std::fs::File::open(ASR_SERVER_LOG_PATH) else {
        return String::new();
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let skip = len.saturating_sub(max_bytes);
    if skip > 0 {
        use std::io::{Seek, SeekFrom};
        let _ = file.seek(SeekFrom::Start(skip));
    }
    let mut buf = String::new();
    let _ = file.read_to_string(&mut buf);
    buf
}

/// Client for a locally-run ASR HTTP server (e.g. `wispr.asr.serve_http`,
/// wrapping the Python/MLX 4-bit code-switch dictation model). Mirrors the
/// request pattern in `llm_client.rs`, but for the transcription stage
/// itself rather than post-processing: this is the whole engine, not an
/// LLM pass over an existing transcript.
///
/// If the server isn't already up, `ensure_running` spawns it itself (see
/// `settings.http_asr_autostart_command`/`_cwd`) rather than requiring the
/// user to run `uvicorn` by hand first.
///
/// The spawned process is a Python/MLX server holding the model in unified
/// memory for as long as it runs — it is NOT freed just because Astro drops
/// this Rust struct (dropping `HttpAsrClient` only frees the `base_url`
/// string; the actual process is a separate PID Rust doesn't own by
/// default). `child` tracks the process *we* spawned so `Drop` can kill it,
/// which is what actually releases that memory when the user switches away
/// from this model or quits Astro. If the server was already running when
/// `ensure_running` was called (the user started it manually), `child` stays
/// `None` and we never touch it — only processes we spawned ourselves get
/// killed by us.
#[derive(Debug, Clone)]
pub struct HttpAsrClient {
    base_url: String,
    child: Arc<Mutex<Option<Child>>>,
    /// Shared secret for the loopback ASR server. Loopback is not an access
    /// control — every process on the machine can reach 127.0.0.1, and this
    /// endpoint carries microphone audio and its transcripts.
    token: String,
    /// Last `/config` body the server proved itself with, cached by `probe`.
    /// Read by the transcription provenance snapshot so a saved history row
    /// can say which adapter (and, when the server reports one, which model)
    /// actually produced it — rather than a string hardcoded in Rust.
    server_config: Arc<Mutex<Option<ServerConfig>>>,
}

#[derive(Deserialize)]
struct TranscribeResponse {
    text: String,
}

/// `/config`'s body. Confirms the responder is shaped like Astro's server, and
/// carries the provenance we record against each transcription.
///
/// `model` is `Option` on purpose: the server this repo ships reports it, but
/// an older `wispr-local` server (which is what a long-standing install is
/// actually talking to) answers `/config` with `backend` and `mode` only. A
/// missing model id is recorded as NULL, never guessed.
#[derive(Debug, Clone, Deserialize)]
pub struct ServerConfig {
    pub backend: String,
    #[serde(default)]
    pub model: Option<String>,
}

/// What is listening on the configured ASR port, as far as `probe` can tell.
///
/// The middle case is the whole point: "something is answering" and "our server
/// is answering" are different facts, and treating the first as the second is
/// how Astro used to adopt a stranger's server.
#[derive(Debug)]
enum ServerProbe {
    /// Answered an authenticated `/config` the way Astro's server does, with
    /// the configuration it reported.
    Ours(ServerConfig),
    /// Something is listening, but it did not prove it is ours. The payload is
    /// how it failed, for the error message.
    Foreign(String),
    /// Nothing answered at all — the transport error is in the payload.
    Unreachable(String),
}

/// The refusal. Deliberately loud and specific: the failure it replaces was a
/// bare 401 at transcription time, one recording and several seconds of model
/// load later, which reads as a broken model rather than an occupied port.
fn foreign_server_error(base_url: &str, reason: &str) -> anyhow::Error {
    anyhow!(
        "Refusing to use the server already listening at {}: {}. That is not \
         Astro's ASR server, and Astro will not send microphone audio to a \
         server it cannot authenticate. Stop whatever is holding that port, or \
         point Settings → Models at a different port.",
        base_url,
        reason
    )
}

fn unreachable_error(base_url: &str, transport_error: &str) -> anyhow::Error {
    anyhow!(
        "ASR server not reachable at {} ({}). Run ./server/setup.sh once; \
         Astro starts the server itself after that. To run it by hand, \
         from the repo root:\n  ./server/.venv/bin/python -m uvicorn \
         server.asr.serve_http:app --host 127.0.0.1 --port 8766",
        base_url,
        transport_error
    )
}

/// Header the ASR server authenticates on. Must match `TOKEN_HEADER` in
/// `wispr/asr/serve_http.py`.
const ASR_TOKEN_HEADER: &str = "x-wispr-token";

impl HttpAsrClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            child: Arc::new(Mutex::new(None)),
            token: Self::load_or_create_token().unwrap_or_default(),
            server_config: Arc::new(Mutex::new(None)),
        }
    }

    /// Path of the shared token file. Deliberately a file rather than an
    /// environment variable: a process environment is readable via `ps` on
    /// macOS, which would hand the secret to exactly the local processes the
    /// token exists to keep out.
    pub fn token_file_path() -> Result<PathBuf> {
        let home = std::env::var("HOME").map_err(|_| anyhow!("HOME is not set"))?;
        Ok(PathBuf::from(home)
            .join("Library/Application Support/com.anand.astro")
            .join("asr-token"))
    }

    /// Reads the token, creating a fresh random one on first run.
    ///
    /// Written 0600 before any content, so the secret is never briefly
    /// world-readable between `create` and `set_permissions`.
    fn load_or_create_token() -> Result<String> {
        let path = Self::token_file_path()?;
        if let Ok(existing) = std::fs::read_to_string(&path) {
            let trimmed = existing.trim().to_string();
            if !trimmed.is_empty() {
                return Ok(trimmed);
            }
        }

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        // 128 CSPRNG bits, hex, no hyphens. `uuid` is already a dependency, so
        // this needs no new crate for randomness.
        let token = uuid::Uuid::new_v4().simple().to_string();

        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)?;
        file.write_all(token.as_bytes())?;
        Ok(token)
    }

    /// Asks the server on `base_url` who it is, using `/config` — the cheapest
    /// endpoint our own server authenticates.
    ///
    /// `/health` deliberately answers without a token (it exists so a client can
    /// probe liveness before it has one), which makes it useless as an identity
    /// check: *anything* listening on the port passes it. `/config` requires the
    /// token, so it separates "our server" from "someone else's server that
    /// happens to hold this port" — which is the distinction `ensure_running`
    /// needs and, until now, did not make.
    fn probe(&self) -> ServerProbe {
        let probed = self.probe_uncached();
        if let ServerProbe::Ours(config) = &probed {
            if let Ok(mut slot) = self.server_config.lock() {
                *slot = Some(config.clone());
            }
        }
        probed
    }

    /// What the server last told us about itself, or `None` if it has never
    /// successfully answered `/config` on this client.
    pub fn server_config(&self) -> Option<ServerConfig> {
        self.server_config.lock().ok().and_then(|c| c.clone())
    }

    fn probe_uncached(&self) -> ServerProbe {
        if self.token.is_empty() {
            return ServerProbe::Foreign(format!(
                "Astro has no ASR token to authenticate with (could not read or \
                 create {}), so it cannot tell its own server apart from another one",
                Self::token_file_path()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|_| "the token file".to_string())
            ));
        }

        let base_url = self.base_url.clone();
        let token = self.token.clone();
        let result = run_off_tokio(move || {
            let url = format!("{}/config", base_url);
            let client = reqwest::blocking::Client::builder()
                .timeout(std::time::Duration::from_secs(3))
                .build()?;
            let response = client
                .get(&url)
                .header(ASR_TOKEN_HEADER, &token)
                .send()
                .map_err(|e| anyhow!("{}", e))?;

            let status = response.status();
            if status == reqwest::StatusCode::UNAUTHORIZED
                || status == reqwest::StatusCode::FORBIDDEN
            {
                return Ok(ServerProbe::Foreign(
                    "it rejected Astro's token, so it never read Astro's token file".to_string(),
                ));
            }
            if !status.is_success() {
                return Ok(ServerProbe::Foreign(format!(
                    "it answered /config with HTTP {} instead of Astro's server \
                     configuration",
                    status.as_u16()
                )));
            }
            // A blanket-200 server (a static file server, a stub, a different
            // app's API) would pass a status-only check. Astro's server answers
            // this endpoint with its backend and mode; require that shape.
            match response.json::<ServerConfig>() {
                Ok(config) if !config.backend.trim().is_empty() => Ok(ServerProbe::Ours(config)),
                _ => Ok(ServerProbe::Foreign(
                    "it answered /config with something that is not an Astro server \
                     configuration"
                        .to_string(),
                )),
            }
        });

        match result {
            Ok(probe) => probe,
            // Only a transport failure lands here — every HTTP status above is
            // an `Ok`. Nothing (of ours or anyone's) is answering.
            Err(e) => ServerProbe::Unreachable(e.to_string()),
        }
    }

    /// Confirms the server is reachable *and is Astro's own* before it's
    /// selected as the active engine, so a forgotten `uvicorn` process fails
    /// fast with a clear error instead of surfacing as a mysterious
    /// transcription failure later.
    pub fn health_check(&self) -> Result<()> {
        match self.probe() {
            ServerProbe::Ours(_) => Ok(()),
            ServerProbe::Foreign(reason) => Err(foreign_server_error(&self.base_url, &reason)),
            ServerProbe::Unreachable(e) => Err(unreachable_error(&self.base_url, &e)),
        }
    }

    /// Makes sure the server is reachable, spawning it if it isn't.
    ///
    /// `spawn_command` is run via `sh -c` in `spawn_cwd` — by default
    /// `./server/.venv/bin/python -m uvicorn server.asr.serve_http:app` in this
    /// repo, using the venv `server/setup.sh` creates. stdout/stderr
    /// are redirected to `ASR_SERVER_LOG_PATH` so a failed cold start is
    /// diagnosable instead of silently swallowed. Cold start includes
    /// loading the MLX model into memory (and, on first activation,
    /// downloading it — see `log_shows_active_download`), so this polls for
    /// up to 90s normally, or up to 30 minutes if the log shows a download
    /// still running, rather than failing fast like `health_check` does.
    pub fn ensure_running(&self, spawn_command: &str, spawn_cwd: &str) -> Result<()> {
        self.ensure_running_with_progress(spawn_command, spawn_cwd, |_| {})
    }

    /// Like [`Self::ensure_running`], but calls `on_log_tail` with the latest
    /// tail of the server log on every poll tick (~1/s) while waiting for the
    /// server to come up. This is what lets the model-download path translate
    /// the same tqdm output [`log_shows_active_download`] recognises into
    /// UI-visible progress, without teaching this module anything about Tauri
    /// events — it just hands the raw text to whoever asked for it.
    pub fn ensure_running_with_progress(
        &self,
        spawn_command: &str,
        spawn_cwd: &str,
        on_log_tail: impl Fn(&str),
    ) -> Result<()> {
        // The adopt-or-spawn decision, and the reason this is an identity check
        // rather than a liveness one: if *anything* answering the port counted
        // as "already up", Astro would attach to a stranger's server, hand it
        // microphone audio, and fail every /transcribe with a bare 401. Refuse
        // to adopt what we cannot authenticate.
        match self.probe() {
            ServerProbe::Ours(_) => return Ok(()),
            ServerProbe::Foreign(reason) => {
                return Err(foreign_server_error(&self.base_url, &reason))
            }
            ServerProbe::Unreachable(_) => {}
        }
        if spawn_command.trim().is_empty() {
            return self.health_check(); // surfaces the normal "not reachable" error
        }

        let log = std::fs::File::create(ASR_SERVER_LOG_PATH)
            .map_err(|e| anyhow!("Failed to create ASR server log file: {}", e))?;
        let log_err = log
            .try_clone()
            .map_err(|e| anyhow!("Failed to clone ASR server log handle: {}", e))?;

        // Hand the server the same token file rather than the secret itself:
        // the path is not sensitive, but a value in the child's environment
        // would be readable by any local process via `ps`.
        let token_file = Self::token_file_path()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();

        let resolved_cwd = resolve_spawn_cwd(spawn_cwd)?;

        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg(spawn_command)
            .env("WISPR_HTTP_TOKEN_FILE", &token_file)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(log_err));
        // Only set it when we have a real directory. `current_dir("")` is not
        // "leave it alone" — it is a chdir to the empty path, which fails with
        // ENOENT, so the shipped empty default made every spawn fail before the
        // command was even parsed.
        if let Some(dir) = resolved_cwd.as_ref() {
            command.current_dir(dir);
        }

        let child = command.spawn().map_err(|e| {
            anyhow!(
                "Failed to start ASR server ({}). Command: {} (working directory: {})",
                e,
                spawn_command,
                resolved_cwd
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "inherited".to_string())
            )
        })?;
        // Tracked so Drop can kill it later and actually free the model's
        // memory — see the struct doc comment.
        *self.child.lock().unwrap() = Some(child);

        // The first activation of the code-switch model downloads it
        // (~4.8GB) inside the Python process before the server can answer
        // `/health` at all, which routinely takes well past 90s on anything
        // short of a fast connection. A single fixed timeout can't tell that
        // apart from an actual crash, so: fail fast at 90s unless the log
        // shows an in-progress download, in which case keep polling (with
        // its own generous but finite cap) instead of surfacing a false
        // "broken" error for a download that was simply still running.
        let mut elapsed = 0u64;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            elapsed += 1;
            match self.probe() {
                ServerProbe::Ours(_) => return Ok(()),
                // Ours can't have won the port if someone else holds it, and no
                // amount of further waiting changes that. Say so now.
                ServerProbe::Foreign(reason) => {
                    return Err(foreign_server_error(&self.base_url, &reason))
                }
                ServerProbe::Unreachable(_) => {}
            }

            let tail = read_log_tail(4096);
            on_log_tail(&tail);
            let downloading = log_shows_active_download(&tail);
            if elapsed >= 90 && !downloading {
                break;
            }
            if elapsed >= 1800 {
                break; // even a real download doesn't get unlimited time
            }
        }

        let tail = read_log_tail(4096);
        let tail = if tail.trim().is_empty() {
            "(log is empty)".to_string()
        } else {
            tail
        };
        Err(anyhow!(
            "ASR server didn't become healthy within {}s of starting it.\n\n\
             Last output from {}:\n{}",
            elapsed,
            ASR_SERVER_LOG_PATH,
            tail
        ))
    }

    /// Encodes `audio` (mono f32 @ 16kHz) as WAV in memory and POSTs it to the
    /// server's `/transcribe` endpoint, returning the transcript text.
    pub fn transcribe(&self, audio: &[f32]) -> Result<String> {
        let wav_bytes = encode_wav_16k_mono(audio)?;
        let base_url = self.base_url.clone();
        let token = self.token.clone();
        run_off_tokio(move || {
            let url = format!("{}/transcribe", base_url);
            let client = reqwest::blocking::Client::builder()
                // Local MLX inference on a real utterance is sub-second, but give
                // generous headroom for a cold-start model load on first call.
                .timeout(std::time::Duration::from_secs(60))
                .build()?;

            let part = reqwest::blocking::multipart::Part::bytes(wav_bytes)
                .file_name("audio.wav")
                .mime_str("audio/wav")?;
            let form = reqwest::blocking::multipart::Form::new().part("audio", part);

            let response = client
                .post(&url)
                .header(ASR_TOKEN_HEADER, &token)
                .multipart(form)
                .send()
                .map_err(|e| anyhow!("ASR server request failed: {}", e))?;

            // A 401 is not a transcription failure, it is an identity one: the
            // server answering this port never read Astro's token file, so it
            // is not Astro's server. `ensure_running` now refuses to adopt such
            // a server, so reaching here means the responder changed *after*
            // that check — ours died and something else took the port, or the
            // token file was rewritten under a running server. Reported as a
            // bare HTTP 401 it reads as a broken model; say what it is.
            if response.status() == reqwest::StatusCode::UNAUTHORIZED {
                return Err(anyhow!(
                    "The ASR server at {} rejected Astro's token, so it is no longer \
                     Astro's own server — either it was replaced by another process \
                     holding that port, or the token file changed under it. Restart \
                     Astro, or point Settings → Models at a different port.",
                    base_url
                ));
            }

            let response = response
                .error_for_status()
                .map_err(|e| anyhow!("ASR server returned an error: {}", e))?;

            let parsed: TranscribeResponse = response
                .json()
                .map_err(|e| anyhow!("Failed to parse ASR server response: {}", e))?;
            Ok(parsed.text)
        })
    }
}

impl Drop for HttpAsrClient {
    /// Kills the server process *we* spawned, if any, so switching away from
    /// this model (or quitting Astro) actually frees the multi-GB MLX model
    /// from memory instead of leaving an orphaned `uvicorn` process running
    /// forever. `Arc<Mutex<..>>` means every clone of this client runs this
    /// on drop, but `.take()` guarantees only the clone that drops last (the
    /// one that actually empties the `Option`) sends the kill — the others
    /// see `None` and no-op.
    fn drop(&mut self) {
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                let pid = child.id();
                if let Err(e) = child.kill() {
                    log::warn!("Failed to kill ASR server process {}: {}", pid, e);
                } else {
                    log::info!("Killed ASR server process {} (model unloaded)", pid);
                }
                // Reap so it doesn't linger as a zombie.
                let _ = child.wait();
            }
        }
    }
}

/// Runs `f` on a fresh, plain OS thread and blocks the caller until it's done.
///
/// `reqwest::blocking` builds its own tiny tokio runtime internally; entering
/// (and later dropping) that runtime panics with "Cannot drop a runtime in a
/// context where blocking is not allowed" if the calling thread is already a
/// tokio worker thread (which it is here — Tauri's async command/event
/// machinery runs transcription inside its own runtime). A dedicated
/// `std::thread` has no tokio context at all, so the blocking client is safe
/// to construct and tear down there.
fn run_off_tokio<T, F>(f: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T> + Send + 'static,
{
    std::thread::spawn(f)
        .join()
        .map_err(|_| anyhow!("ASR HTTP request thread panicked"))?
}

fn encode_wav_16k_mono(audio: &[f32]) -> Result<Vec<u8>> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = hound::WavWriter::new(&mut cursor, spec)?;
        for &sample in audio {
            let clamped = sample.clamp(-1.0, 1.0);
            writer.write_sample((clamped * i16::MAX as f32) as i16)?;
        }
        writer.finalize()?;
    }
    Ok(cursor.into_inner())
}

/// Turns the configured working directory into one we can actually hand to
/// `Command`, or `None` meaning "inherit the app's own".
///
/// Three cases, in order:
///
/// 1. **The user set one.** `~` is expanded, and the path is checked to be a
///    directory here rather than letting `spawn` fail with a bare ENOENT that
///    names neither the setting nor the path.
/// 2. **Empty, and a checkout is findable.** Walks up from the working
///    directory looking for `server/asr/serve_http.py`. This is what makes a
///    fresh clone work with no configuration at all: the repo root is found
///    when Astro is run from it, and `bun run tauri dev` is found from
///    `src-tauri/` one level down. Bounded to a handful of levels — a marker
///    that is not close by is not this repo.
/// 3. **Empty, no checkout.** An installed `.app` has a working directory of
///    `/`, so there is nothing to find and nothing sensible to guess. Inherit,
///    and let the spawn fail with a message naming the setting.
fn resolve_spawn_cwd(configured: &str) -> Result<Option<PathBuf>> {
    let configured = configured.trim();
    if !configured.is_empty() {
        let path = expand_tilde(configured);
        if !path.is_dir() {
            return Err(anyhow!(
                "ASR server working directory does not exist: {}. \
                 Set it in Settings → Models to your Astro checkout \
                 (the path `server/setup.sh` prints).",
                path.display()
            ));
        }
        return Ok(Some(path));
    }

    let mut dir = std::env::current_dir().ok();
    for _ in 0..4 {
        let Some(candidate) = dir else { break };
        if candidate.join("server/asr/serve_http.py").is_file() {
            return Ok(Some(candidate));
        }
        dir = candidate.parent().map(|p| p.to_path_buf());
    }
    Ok(None)
}

/// `sh -c` would expand a leading `~` itself, but the path also has to be
/// stat-able here to give a useful error, and `Path` has no notion of it.
fn expand_tilde(path: &str) -> PathBuf {
    let Some(rest) = path.strip_prefix('~') else {
        return PathBuf::from(path);
    };
    // This module is already unix-only (see the `OpenOptionsExt` import), so
    // `$HOME` is the whole story — no need for a cross-platform crate.
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return PathBuf::from(path);
    };
    match rest.strip_prefix('/') {
        Some(tail) => home.join(tail),
        // `~user/...` is someone else's home, not ours to guess at.
        None if rest.is_empty() => home,
        None => PathBuf::from(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bug this whole path exists to prevent: an empty setting must mean
    /// "don't chdir", never "chdir to the empty path".
    #[test]
    fn empty_cwd_never_yields_an_empty_path() {
        let resolved = resolve_spawn_cwd("").expect("empty cwd must not be an error");
        if let Some(path) = resolved {
            assert!(
                path.is_dir(),
                "resolved {} is not a directory",
                path.display()
            );
            assert_ne!(path.as_os_str(), "");
        }
    }

    /// Walking up for the marker is what makes a fresh clone work unconfigured,
    /// including from `src-tauri/` where `bun run tauri dev` runs.
    #[test]
    fn finds_the_checkout_from_a_subdirectory() {
        let repo = std::env::current_dir()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();
        if !repo.join("server/asr/serve_http.py").is_file() {
            return; // not run from a checkout that has the server vendored
        }
        assert_eq!(resolve_spawn_cwd("").unwrap(), Some(repo));
    }

    #[test]
    fn a_missing_configured_directory_is_reported_not_silently_inherited() {
        let err = resolve_spawn_cwd("/definitely/not/a/real/astro/checkout")
            .expect_err("a nonexistent directory must fail loudly");
        let message = err.to_string();
        assert!(message.contains("/definitely/not/a/real/astro/checkout"));
        assert!(message.contains("Settings"));
    }

    /// A one-connection-at-a-time stub HTTP server, standing in for whatever
    /// else might already hold the ASR port. `config_status` is how it answers
    /// `/config`; `/health` always succeeds, because that is exactly the shape
    /// of the bug — a foreign server passing liveness while failing identity.
    fn spawn_stub_server(config_status: &'static str, config_body: &'static str) -> String {
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind an ephemeral port");
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming().take(16) {
                let Ok(mut stream) = stream else { continue };
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).to_string();
                let (status, body) = if request.starts_with("GET /config") {
                    (config_status, config_body)
                } else if request.starts_with("GET /health") {
                    ("200 OK", r#"{"status":"ok"}"#)
                } else {
                    ("404 Not Found", "")
                };
                let response = format!(
                    "HTTP/1.1 {}\r\ncontent-type: application/json\r\n\
                     content-length: {}\r\nconnection: close\r\n\r\n{}",
                    status,
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        format!("http://127.0.0.1:{}", port)
    }

    /// A spawn command that leaves a trace, so a test can assert whether
    /// `ensure_running` spawned anything at all.
    fn marker_spawn_command(tag: &str) -> (String, PathBuf) {
        let path = std::env::temp_dir().join(format!(
            "astro-asr-spawn-marker-{}-{}",
            tag,
            uuid::Uuid::new_v4().simple()
        ));
        let _ = std::fs::remove_file(&path);
        (format!("touch '{}'", path.display()), path)
    }

    /// The bug this card exists for: something else holds the port, answers
    /// `/health`, and cannot authenticate. Astro must refuse it — not adopt it,
    /// and not try to spawn over it either.
    #[test]
    fn a_foreign_server_holding_the_port_is_refused_not_adopted() {
        let base_url = spawn_stub_server("401 Unauthorized", r#"{"detail":"unauthorized"}"#);
        let (spawn_command, marker) = marker_spawn_command("foreign");

        let client = HttpAsrClient::new(&base_url);
        let err = client
            .ensure_running(&spawn_command, "")
            .expect_err("a server that fails the token challenge must not be adopted");

        let message = err.to_string();
        assert!(
            message.contains(&base_url),
            "the error must name the port that is occupied: {}",
            message
        );
        assert!(
            message.contains("Refusing") && message.contains("rejected Astro's token"),
            "the error must say why it refused: {}",
            message
        );
        assert!(
            !marker.exists(),
            "refusing must happen before spawning; spawning over an occupied port \
             would only produce a second, misleading failure"
        );
    }

    /// A blanket-200 responder (a static file server, another app's API) would
    /// pass a status-only check. Identity means answering `/config` the way
    /// Astro's server does.
    #[test]
    fn a_server_that_answers_everything_with_200_is_still_foreign() {
        let base_url = spawn_stub_server("200 OK", r#"{"hello":"world"}"#);
        let client = HttpAsrClient::new(&base_url);

        let err = client
            .health_check()
            .expect_err("a 200 that is not an Astro config must not count as ours");
        assert!(
            err.to_string()
                .contains("not an Astro server configuration"),
            "unexpected message: {}",
            err
        );
    }

    /// The other half of the contract: a server that *does* hold Astro's token
    /// is still adopted without spawning a second one.
    #[test]
    fn our_own_server_is_still_adopted_without_spawning_a_second_one() {
        let base_url = spawn_stub_server("200 OK", r#"{"backend":"gemma-e4b-4bit","mode":"off"}"#);
        let (spawn_command, marker) = marker_spawn_command("ours");

        let client = HttpAsrClient::new(&base_url);
        client
            .ensure_running(&spawn_command, "")
            .expect("a server that authenticates is Astro's own");
        assert!(
            !marker.exists(),
            "adopting our own running server must not spawn a duplicate"
        );
    }

    /// Nothing listening is not a foreign server — it is the spawn path, and
    /// must stay distinguishable from a refusal.
    #[test]
    fn an_empty_port_reads_as_unreachable_not_foreign() {
        // Bind then drop, so the port is known-free rather than guessed at.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let client = HttpAsrClient::new(format!("http://127.0.0.1:{}", port));
        assert!(matches!(client.probe(), ServerProbe::Unreachable(_)));
        // With no spawn command there is nothing to start, so this surfaces the
        // "not reachable" instruction rather than the refusal.
        let err = client.ensure_running("", "").unwrap_err();
        assert!(
            err.to_string().contains("not reachable"),
            "unexpected message: {}",
            err
        );
    }

    /// A realistic `huggingface_hub` per-file tqdm line, byte-scaled with
    /// 1024-based `G`/`M` prefixes despite the SI-looking letters.
    #[test]
    fn parses_a_byte_level_tqdm_line() {
        let tail = "model.safetensors:  45%|####5     | 2.16G/4.79G [00:38<00:47, 55.2MB/s]";
        let (downloaded, total) = parse_download_progress(tail).expect("line should parse");
        assert_eq!(total, (4.79 * 1024.0 * 1024.0 * 1024.0) as u64);
        assert_eq!(downloaded, (2.16 * 1024.0 * 1024.0 * 1024.0) as u64);
    }

    /// The file-count bar (`Fetching N files: ...`) has no byte totals to
    /// extract — callers must treat this as "alive, no number" rather than 0%.
    #[test]
    fn file_count_bar_has_no_byte_progress() {
        let tail = "Fetching 12 files: 45%|####      | 5/12 [00:30<00:37, 2.55s/it]";
        assert_eq!(parse_download_progress(tail), None);
        assert!(log_shows_active_download(tail));
    }

    /// When several bars interleave in the log, the most recent one wins.
    #[test]
    fn keeps_the_last_match_when_multiple_lines_are_present() {
        let tail = "model.safetensors: 10%|#         | 0.48G/4.79G [00:05<00:47, 55.2MB/s]\n\
                    model.safetensors: 20%|##        | 0.96G/4.79G [00:10<00:42, 55.2MB/s]";
        let (downloaded, _) = parse_download_progress(tail).expect("line should parse");
        assert_eq!(downloaded, (0.96 * 1024.0 * 1024.0 * 1024.0) as u64);
    }

    #[test]
    fn tilde_is_expanded_because_command_never_sees_it() {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        assert_eq!(expand_tilde("~"), home);
        assert_eq!(expand_tilde("~/code/astro"), home.join("code/astro"));
        // Someone else's home is not ours to guess at, and an absolute path
        // has nothing to expand.
        assert_eq!(expand_tilde("~otheruser/x"), PathBuf::from("~otheruser/x"));
        assert_eq!(expand_tilde("/tmp"), PathBuf::from("/tmp"));
    }
}
