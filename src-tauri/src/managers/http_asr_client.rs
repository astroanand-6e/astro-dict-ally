use anyhow::{anyhow, Result};
use serde::Deserialize;
use std::io::{Cursor, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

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
}

#[derive(Deserialize)]
struct TranscribeResponse {
    text: String,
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

    /// Confirms the server is reachable before it's selected as the active
    /// engine, so a forgotten `uvicorn` process fails fast with a clear error
    /// instead of surfacing as a mysterious transcription failure later.
    pub fn health_check(&self) -> Result<()> {
        let base_url = self.base_url.clone();
        let token = self.token.clone();
        run_off_tokio(move || {
            let url = format!("{}/health", base_url);
            let client = reqwest::blocking::Client::builder()
                .timeout(std::time::Duration::from_secs(3))
                .build()?;
            client
                .get(&url)
                .header(ASR_TOKEN_HEADER, &token)
                .send()
                .map_err(|e| {
                    anyhow!(
                        "ASR server not reachable at {} ({}). Run `./server/setup.sh` once, \
                         then start it from the repo root with:\n  \
                         ./server/.venv/bin/python -m uvicorn server.asr.serve_http:app \
                         --host 127.0.0.1 --port 8766",
                        base_url,
                        e
                    )
                })?
                .error_for_status()
                .map_err(|e| anyhow!("ASR server health check failed: {}", e))?;
            Ok(())
        })
    }

    /// Makes sure the server is reachable, spawning it if it isn't.
    ///
    /// `spawn_command` is run via `sh -c` in `spawn_cwd` (e.g. `./server/.venv/bin/python
    /// -m uvicorn server.asr.serve_http:app --host 127.0.0.1 --port 8766` with the
    /// repo root as the cwd). stdout/stderr
    /// are redirected to `/tmp/wispr_asr_server.log` so a failed cold start
    /// is diagnosable instead of silently swallowed. Cold start includes
    /// loading the MLX model into memory, so this polls for up to 90s rather
    /// than failing fast like `health_check` does.
    pub fn ensure_running(&self, spawn_command: &str, spawn_cwd: &str) -> Result<()> {
        if self.health_check().is_ok() {
            return Ok(());
        }
        if spawn_command.trim().is_empty() {
            return self.health_check(); // surfaces the normal "not reachable" error
        }

        let log = std::fs::File::create("/tmp/wispr_asr_server.log")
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

        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg(spawn_command)
            .env("WISPR_HTTP_TOKEN_FILE", &token_file)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(log_err));
        // An unset working directory means "inherit Astro's own cwd". Passing
        // the empty string to `current_dir` is not that — it's an invalid path,
        // and the spawn fails with a bare ENOENT that reads as if the *command*
        // were missing.
        if !spawn_cwd.trim().is_empty() {
            command.current_dir(spawn_cwd);
        }
        let child = command.spawn().map_err(|e| {
            anyhow!(
                "Failed to start ASR server ({}). Command: {} (working directory: {})",
                e,
                spawn_command,
                if spawn_cwd.trim().is_empty() {
                    "<Astro's own>"
                } else {
                    spawn_cwd
                }
            )
        })?;
        // Tracked so Drop can kill it later and actually free the model's
        // memory — see the struct doc comment.
        *self.child.lock().unwrap() = Some(child);

        for _ in 0..90 {
            std::thread::sleep(Duration::from_secs(1));
            if self.health_check().is_ok() {
                return Ok(());
            }
        }
        Err(anyhow!(
            "ASR server didn't become healthy within 90s of starting it. \
             Check /tmp/wispr_asr_server.log for details."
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
                .map_err(|e| anyhow!("ASR server request failed: {}", e))?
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
