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
fn log_shows_active_download(log_tail: &str) -> bool {
    (log_tail.contains("Fetching") && log_tail.contains('%'))
        || log_tail.contains("it/s]")
        || log_tail.contains("B/s]")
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
                        "ASR server not reachable at {} ({}). Run ./server/setup.sh once; \
                         Astro starts the server itself after that. To run it by hand, \
                         from the repo root:\n  ./server/.venv/bin/python -m uvicorn \
                         server.asr.serve_http:app --host 127.0.0.1 --port 8766",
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
        if self.health_check().is_ok() {
            return Ok(());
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
            if self.health_check().is_ok() {
                return Ok(());
            }

            let downloading = log_shows_active_download(&read_log_tail(4096));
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
            // server answering this port is not the one Astro started, so it
            // never read our token file. That happens whenever something else
            // already holds the port — an ASR server left over from another
            // checkout, say — because `ensure_running` treats a healthy
            // `/health` as "already up" and never spawns ours. Reported as a
            // bare HTTP 401 it reads as a broken model; say what it is.
            if response.status() == reqwest::StatusCode::UNAUTHORIZED {
                return Err(anyhow!(
                    "The ASR server at {} rejected Astro's token. Another server is \
                     already listening on that port, so Astro attached to it instead \
                     of starting its own. Stop it, or point Settings → Models at a \
                     different port.",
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
