//! Client for a locally-run TTS HTTP server — the third sibling of
//! `http_asr_client.rs` (speech in) and `vlm_client.rs` (screen in). This one
//! is speech *out*.
//!
//! Same shape and same reasoning as the other two, deliberately: Rust talking
//! to a local Python/MLX process over loopback HTTP with a shared-secret token
//! file, adopt-or-spawn lifecycle, kill-on-drop for processes we started
//! ourselves. Three servers with three different mechanisms would be three
//! things to get wrong; this is the same thing three times.
//!
//! ## Wire contract (see `server/tts/serve_http.py`)
//!
//! - `GET /health` — unauthenticated, `{"status": "ok"}`.
//! - `GET /config` — authenticated, `{"languages": [...], "engines": {...},
//!   "fallback": string, "allow_hindi_voices": bool}`. Used by `probe` the
//!   same way the other two clients use theirs: proving "this is our server",
//!   not merely "something answered this port".
//! - `POST /synthesize` — authenticated, JSON `{"text": string}`. Response
//!   JSON carries base64 PCM plus word timings.
//!
//! ## Why audio comes back base64 in JSON
//!
//! Word timings are a first-class synthesizer output (see
//! `server/tts/base.py::WordTiming`), not something a caller should re-derive
//! with a forced aligner. Returning raw audio as the body would mean a second
//! request for the timings, and two requests can disagree. The ~33% base64
//! overhead is paid on loopback, against a few seconds of 24 kHz mono PCM —
//! cheap next to letting audio and timings drift apart.
//!
//! ## What this deliberately does not do
//!
//! It does not play audio. `synthesize` returns bytes; whoever wants sound
//! hands them to the existing playback path (`audio_feedback`/rodio). Keeping
//! synthesis and playback separate is what lets the same call feed a file, a
//! test assertion, or a speaker without the client growing a device concept.

use anyhow::{anyhow, Result};
use base64::Engine as _;
use serde::Deserialize;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// stdout/stderr of the spawned Python/MLX server land here — a distinct path
/// from ASR's and VLM's so three concurrently-running servers never clobber
/// each other's logs.
const TTS_SERVER_LOG_PATH: &str = "/tmp/astro_tts_server.log";

/// Header the TTS server authenticates on. Must match `TOKEN_HEADER` in
/// `server/tts/serve_http.py`. Named distinctly from ASR's `x-wispr-token`
/// and VLM's `x-astro-vlm-token` for the same reason those two differ from
/// each other: a shared header name invites sending the wrong token to the
/// wrong server.
const TTS_TOKEN_HEADER: &str = "x-astro-tts-token";

/// How long to wait for the server to come up. Kokoro-82M is ~86 MB on disk
/// (`server/tts/engines/kokoro_mlx.py`), an order of magnitude under the VLM
/// weights, but the first run may still fetch it from HuggingFace — hence the
/// same 90 s ceiling the VLM client uses rather than a tighter one.
const STARTUP_TIMEOUT_SECS: u64 = 90;

#[derive(Debug, Clone)]
pub struct HttpTtsClient {
    base_url: String,
    token: String,
    server_config: Arc<Mutex<Option<TtsServerConfig>>>,
    /// Set only when `ensure_running` actually spawned the server itself —
    /// mirrors `HttpVlmClient::child`, including the "only kill what we
    /// started" reasoning in `Drop`.
    child: Arc<Mutex<Option<Child>>>,
}

/// One language's engine, as reported by `/config`.
#[derive(Debug, Clone, Deserialize, serde::Serialize, specta::Type)]
pub struct TtsEngineInfo {
    pub name: String,
    #[serde(default)]
    pub voice: Option<String>,
    #[serde(default = "default_sample_rate")]
    pub sample_rate: u32,
    #[serde(default)]
    pub model_disk_size_mb: Option<f64>,
}

fn default_sample_rate() -> u32 {
    24000
}

/// `/config`'s body — mirrors `vlm_client::VlmServerConfig`.
///
/// `languages` lists only what has a real engine behind it. Anything else
/// routes to `fallback`, which produces a failed span rather than audio, so
/// the settings pane uses this to mark a language unavailable instead of
/// letting the user select silence.
#[derive(Debug, Clone, Deserialize, serde::Serialize, specta::Type)]
pub struct TtsServerConfig {
    pub languages: Vec<String>,
    #[serde(default)]
    pub engines: HashMap<String, TtsEngineInfo>,
    #[serde(default)]
    pub fallback: String,
    #[serde(default)]
    pub allow_hindi_voices: bool,
}

/// One word's on/off time within the synthesized audio, in milliseconds.
#[derive(Debug, Clone, Deserialize, serde::Serialize, specta::Type)]
pub struct WordTiming {
    pub word: String,
    pub start_ms: f64,
    pub end_ms: f64,
}

/// `/synthesize`'s response, with the base64 already decoded.
#[derive(Debug, Clone)]
pub struct Synthesis {
    /// 16-bit signed PCM, mono, at `sample_rate`.
    pub audio: Vec<u8>,
    pub sample_rate: u32,
    pub word_timings: Vec<WordTiming>,
    /// True when the timings were divided up rather than read from the
    /// synthesizer. Surfaced rather than hidden — a caller doing karaoke
    /// highlighting needs to know it is working from an estimate.
    pub timings_are_estimated: bool,
    /// Languages whose spans failed. Non-empty here is still an overall
    /// success: partial speech beats no speech.
    pub failed_languages: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct SynthesizeResponse {
    audio_base64: String,
    #[serde(default = "default_sample_rate")]
    sample_rate: u32,
    #[serde(default)]
    word_timings: Vec<WordTiming>,
    #[serde(default)]
    timings_are_estimated: bool,
    #[serde(default)]
    failed_languages: Vec<String>,
}

/// What is listening on the configured port — same three-way distinction as
/// the other two clients, for the same reason: "something answered" and "our
/// server answered" are different facts.
#[derive(Debug)]
enum ServerProbe {
    Ours(TtsServerConfig),
    Foreign(String),
    Unreachable(String),
}

fn foreign_server_error(base_url: &str, reason: &str) -> anyhow::Error {
    anyhow!(
        "Refusing to use the server already listening at {}: {}. That is not \
         Astro's TTS server, and Astro will not send model output to a server \
         it cannot authenticate.",
        base_url,
        reason
    )
}

fn unreachable_error(base_url: &str, transport_error: &str) -> anyhow::Error {
    anyhow!(
        "TTS server not reachable at {} ({}). Start it with: \
         ./server/.venv/bin/python -m uvicorn server.tts.serve_http:app \
         --host 127.0.0.1 --port 8768",
        base_url,
        transport_error
    )
}

impl HttpTtsClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            token: Self::load_or_create_token().unwrap_or_default(),
            server_config: Arc::new(Mutex::new(None)),
            child: Arc::new(Mutex::new(None)),
        }
    }

    /// Deliberately a separate token file from ASR's and VLM's — see
    /// `TTS_TOKEN_HEADER`. Same 0600-before-any-content reasoning: the file is
    /// created with its final mode, never briefly world-readable between
    /// `create` and a later `set_permissions`.
    pub fn token_file_path() -> Result<PathBuf> {
        let home = std::env::var("HOME").map_err(|_| anyhow!("HOME is not set"))?;
        Ok(PathBuf::from(home)
            .join("Library/Application Support/com.anand.astro")
            .join("tts-token"))
    }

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

    /// The last `/config` this client saw, or `None` if it has never reached
    /// its server. Drives the settings pane's language/engine list, so the
    /// pane reports what the running process can actually speak rather than a
    /// list hardcoded in the frontend.
    pub fn server_config(&self) -> Option<TtsServerConfig> {
        self.server_config.lock().ok().and_then(|c| c.clone())
    }

    fn probe(&self) -> ServerProbe {
        let probed = self.probe_uncached();
        if let ServerProbe::Ours(config) = &probed {
            if let Ok(mut slot) = self.server_config.lock() {
                *slot = Some(config.clone());
            }
        }
        probed
    }

    fn probe_uncached(&self) -> ServerProbe {
        if self.token.is_empty() {
            return ServerProbe::Foreign(format!(
                "Astro has no TTS token to authenticate with (could not read or \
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
                .timeout(Duration::from_secs(3))
                .build()?;
            let response = client
                .get(&url)
                .header(TTS_TOKEN_HEADER, &token)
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
                    "it answered /config with HTTP {} instead of Astro's TTS server \
                     configuration",
                    status.as_u16()
                )));
            }
            match response.json::<TtsServerConfig>() {
                // An empty `languages` list is a legitimate answer from our own
                // server (every engine disabled), so identity keys on the
                // `fallback` field being present instead — that is the one key
                // only this server's `/config` emits.
                Ok(config) if !config.fallback.trim().is_empty() => Ok(ServerProbe::Ours(config)),
                _ => Ok(ServerProbe::Foreign(
                    "it answered /config with something that is not an Astro TTS server \
                     configuration"
                        .to_string(),
                )),
            }
        });

        match result {
            Ok(probe) => probe,
            Err(e) => ServerProbe::Unreachable(e.to_string()),
        }
    }

    /// Confirms the server is reachable *and is Astro's own*.
    pub fn health_check(&self) -> Result<()> {
        match self.probe() {
            ServerProbe::Ours(_) => Ok(()),
            ServerProbe::Foreign(reason) => Err(foreign_server_error(&self.base_url, &reason)),
            ServerProbe::Unreachable(e) => Err(unreachable_error(&self.base_url, &e)),
        }
    }

    /// Adopts an already-running server if it's ours, otherwise spawns
    /// `spawn_command` (via `sh -c` in `spawn_cwd`) and polls `/config` until
    /// it answers.
    pub fn ensure_running_with_progress(
        &self,
        spawn_command: &str,
        spawn_cwd: &str,
        on_log_tail: impl Fn(&str),
    ) -> Result<()> {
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

        let log = std::fs::File::create(TTS_SERVER_LOG_PATH)
            .map_err(|e| anyhow!("Failed to create TTS server log file: {}", e))?;
        let log_err = log
            .try_clone()
            .map_err(|e| anyhow!("Failed to clone TTS server log handle: {}", e))?;

        let token_file = Self::token_file_path()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();

        let resolved_cwd = resolve_spawn_cwd(spawn_cwd)?;

        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg(spawn_command)
            .env("TTS_HTTP_TOKEN_FILE", &token_file)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(log_err));
        if let Some(dir) = resolved_cwd.as_ref() {
            command.current_dir(dir);
        }

        let child = command.spawn().map_err(|e| {
            anyhow!(
                "Failed to start TTS server ({}). Command: {} (working directory: {})",
                e,
                spawn_command,
                resolved_cwd
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "inherited".to_string())
            )
        })?;
        *self.child.lock().unwrap() = Some(child);

        let mut elapsed = 0u64;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            elapsed += 1;
            match self.probe() {
                ServerProbe::Ours(_) => return Ok(()),
                ServerProbe::Foreign(reason) => {
                    return Err(foreign_server_error(&self.base_url, &reason))
                }
                ServerProbe::Unreachable(_) => {}
            }
            on_log_tail(&read_log_tail(4096));
            if elapsed >= STARTUP_TIMEOUT_SECS {
                break;
            }
        }

        let tail = read_log_tail(4096);
        let tail = if tail.trim().is_empty() {
            "(log is empty)".to_string()
        } else {
            tail
        };
        Err(anyhow!(
            "TTS server didn't become healthy within {}s of starting it.\n\n\
             Last output from {}:\n{}",
            elapsed,
            TTS_SERVER_LOG_PATH,
            tail
        ))
    }

    /// See [`Self::ensure_running_with_progress`] — that, with no progress
    /// callback.
    pub fn ensure_running(&self, spawn_command: &str, spawn_cwd: &str) -> Result<()> {
        self.ensure_running_with_progress(spawn_command, spawn_cwd, |_| {})
    }

    /// Synthesizes `text`, returning PCM and word timings.
    ///
    /// The server segments `text` into language spans itself, so callers pass
    /// ordinary prose — mixed-script Hinglish included — and never have to
    /// know what a span is.
    pub fn synthesize(&self, text: &str) -> Result<Synthesis> {
        // Fail before spending a round trip on a server we have never
        // confirmed is ours.
        self.health_check()?;

        let base_url = self.base_url.clone();
        let token = self.token.clone();
        let text = text.to_string();

        let response: SynthesizeResponse = run_off_tokio(move || {
            let url = format!("{}/synthesize", base_url);
            let client = reqwest::blocking::Client::builder()
                // Synthesis is roughly realtime on Metal, so this scales with
                // reply length rather than being a fixed small number. 120s
                // covers a reply far longer than anything the turn loop emits.
                .timeout(Duration::from_secs(120))
                .build()?;
            let response = client
                .post(&url)
                .header(TTS_TOKEN_HEADER, &token)
                .json(&serde_json::json!({ "text": text }))
                .send()
                .map_err(|e| anyhow!("{}", e))?;

            let status = response.status();
            if !status.is_success() {
                let detail = response
                    .text()
                    .unwrap_or_else(|_| "(no response body)".to_string());
                return Err(anyhow!("TTS server returned HTTP {}: {}", status, detail));
            }
            response
                .json::<SynthesizeResponse>()
                .map_err(|e| anyhow!("TTS server returned an unreadable body: {}", e))
        })?;

        let audio = base64::engine::general_purpose::STANDARD
            .decode(response.audio_base64.as_bytes())
            .map_err(|e| anyhow!("TTS server returned undecodable audio: {}", e))?;

        Ok(Synthesis {
            audio,
            sample_rate: response.sample_rate,
            word_timings: response.word_timings,
            timings_are_estimated: response.timings_are_estimated,
            failed_languages: response.failed_languages,
        })
    }
}

impl Drop for HttpTtsClient {
    /// Kills the server process *we* spawned, if any. A server the user
    /// started by hand has `child == None` and is left alone.
    fn drop(&mut self) {
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                let pid = child.id();
                if let Err(e) = child.kill() {
                    log::warn!("Failed to kill TTS server process {}: {}", pid, e);
                } else {
                    log::info!("Killed TTS server process {}", pid);
                }
                let _ = child.wait();
            }
        }
    }
}

/// Best-effort read of the last `max_bytes` of the TTS server log, for
/// surfacing in errors.
fn read_log_tail(max_bytes: u64) -> String {
    let Ok(mut file) = std::fs::File::open(TTS_SERVER_LOG_PATH) else {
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

/// Turns the configured working directory into one to hand to `Command`, or
/// `None` meaning "inherit the app's own" — mirrors
/// `vlm_client::resolve_spawn_cwd`, with the marker file changed to this
/// server's own module path.
fn resolve_spawn_cwd(configured: &str) -> Result<Option<PathBuf>> {
    let configured = configured.trim();
    if !configured.is_empty() {
        let path = expand_tilde(configured);
        if !path.is_dir() {
            return Err(anyhow!(
                "TTS server working directory does not exist: {}. \
                 Set it in Settings to your Astro checkout \
                 (the path `server/setup.sh` prints).",
                path.display()
            ));
        }
        return Ok(Some(path));
    }

    let mut dir = std::env::current_dir().ok();
    for _ in 0..4 {
        let Some(candidate) = dir else { break };
        if candidate.join("server/tts/serve_http.py").is_file() {
            return Ok(Some(candidate));
        }
        dir = candidate.parent().map(|p| p.to_path_buf());
    }
    Ok(None)
}

/// `sh -c` would expand a leading `~` itself, but the path also has to be
/// stat-able here to give a useful error.
fn expand_tilde(path: &str) -> PathBuf {
    let Some(rest) = path.strip_prefix('~') else {
        return PathBuf::from(path);
    };
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return PathBuf::from(path);
    };
    match rest.strip_prefix('/') {
        Some(tail) => home.join(tail),
        None if rest.is_empty() => home,
        None => PathBuf::from(path),
    }
}

/// Runs `f` on a fresh, plain OS thread and blocks the caller until it's
/// done — `reqwest::blocking` cannot be entered from a thread already inside
/// a tokio runtime (Tauri's command/event machinery), so this hops to a plain
/// `std::thread` first.
fn run_off_tokio<T, F>(f: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T> + Send + 'static,
{
    std::thread::spawn(f)
        .join()
        .map_err(|_| anyhow!("TTS HTTP request thread panicked"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_spawn_cwd_never_yields_an_empty_path_for_an_empty_setting() {
        // `Command::current_dir("")` fails to spawn, so an unset working
        // directory must resolve to `None` (inherit) or a real directory —
        // never `Some("")`. Same guarantee the ASR and VLM clients assert.
        let resolved = resolve_spawn_cwd("").expect("empty cwd must not be an error");
        if let Some(path) = resolved {
            assert!(path.is_dir(), "resolved cwd must be a real directory");
        }
    }

    #[test]
    fn resolve_spawn_cwd_rejects_a_configured_path_that_does_not_exist() {
        let err = resolve_spawn_cwd("/this/path/does/not/exist/at/all").unwrap_err();
        assert!(
            err.to_string().contains("does not exist"),
            "error should name the missing directory, got: {err}"
        );
    }

    // The two tests below pin these structs against JSON captured from a real
    // `server/tts/serve_http.py` run (Kokoro-82M via mlx-audio 0.5.1), not
    // against what this file wishes the server sent. A rename on either side
    // — `sample_rate` to `sampleRate`, `failed_languages` to `failed` — is a
    // silent runtime failure otherwise, since serde would just fill in
    // defaults for the fields it could not find.

    #[test]
    fn config_deserializes_the_servers_real_response() {
        let captured = r#"{"languages":["en"],"engines":{"en":{"name":"kokoro-82m-mlx","voice":"bm_george","sample_rate":24000,"model_disk_size_mb":86}},"fallback":"unimplemented","allow_hindi_voices":false}"#;
        let config: TtsServerConfig =
            serde_json::from_str(captured).expect("captured /config must parse");
        assert_eq!(config.languages, vec!["en"]);
        assert_eq!(config.fallback, "unimplemented");
        assert!(!config.allow_hindi_voices);
        let english = config.engines.get("en").expect("en engine present");
        assert_eq!(english.name, "kokoro-82m-mlx");
        assert_eq!(english.voice.as_deref(), Some("bm_george"));
        assert_eq!(english.sample_rate, 24000);
    }

    #[test]
    fn synthesize_response_deserializes_the_servers_real_response() {
        // Audio and timings truncated; every field name is verbatim.
        let captured = r#"{"audio_base64":"AAAAAAAA","sample_rate":24000,"word_timings":[{"word":"Hello,","start_ms":0.0,"end_ms":514.2857142857143}],"timings_are_estimated":true,"failed_languages":[]}"#;
        let response: SynthesizeResponse =
            serde_json::from_str(captured).expect("captured /synthesize must parse");
        assert_eq!(response.sample_rate, 24000);
        assert!(response.timings_are_estimated);
        assert!(response.failed_languages.is_empty());
        assert_eq!(response.word_timings.len(), 1);
        assert_eq!(response.word_timings[0].word, "Hello,");
        assert_eq!(response.word_timings[0].start_ms, 0.0);
    }

    #[test]
    fn expand_tilde_resolves_home_relative_paths() {
        let home = std::env::var("HOME").expect("HOME must be set for this test");
        assert_eq!(expand_tilde("~"), PathBuf::from(&home));
        assert_eq!(expand_tilde("~/astro"), PathBuf::from(&home).join("astro"));
        // A bare `~name` is another user's home, which this does not resolve —
        // it must be passed through untouched rather than silently joined to
        // the current user's home.
        assert_eq!(expand_tilde("~other"), PathBuf::from("~other"));
    }
}
