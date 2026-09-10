//! Client for the local streamed-reply server — Surface B's brain, and the
//! fourth sibling of `http_asr_client.rs` (speech in), `vlm_client.rs`
//! (screen in) and `tts_client.rs` (speech out).
//!
//! Token file, adopt-or-spawn lifecycle, probe-before-use and kill-on-drop are
//! all deliberately identical to those three. The one real difference is the
//! unit of work: this server answers with a **stream** of Server-Sent Events,
//! not a single JSON body, because the brain takes seconds per turn and a
//! conversational window that shows nothing until it finishes reads as broken.
//!
//! ## Wire contract (see `server/s2s/serve_http.py`)
//!
//! - `GET /health` — unauthenticated, `{"status": "ok"}`.
//! - `GET /config` — authenticated; `surface == "s2s"` is the identity key.
//! - `POST /reply/stream` — authenticated, JSON `{"text", "image_path",
//!   "max_tokens"}`. Responds `text/event-stream`, one `data: {...}` frame per
//!   event, each carrying a `kind` of `status`, `thought`, `reply`,
//!   `tool_call`, `visual_target`, `done` or `error`.
//!
//! ## Why `thought` and `reply` are separate kinds all the way through
//!
//! Only `reply` deltas are safe to speak or to show as the assistant's words.
//! `thought` is the model's private deliberation. Collapsing the two anywhere
//! on this path — server, client, or UI — is how a user ends up hearing the
//! model reason about them out loud, so the distinction is carried as a typed
//! variant rather than as a formatting convention.
//!
//! ## Cancellation
//!
//! `cancel()` flips a flag the read loop checks between frames; the loop then
//! drops the response, which closes the socket. The server notices the
//! disconnect and stops forwarding. That is deliberately the *only*
//! cancellation mechanism — an explicit `/cancel` endpoint would need its own
//! turn-identity concept to avoid cancelling the wrong turn, and a dropped
//! connection cannot cancel the wrong one.

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// stdout/stderr of the spawned server land here — a distinct path from the
/// other three servers' logs so four concurrent processes never clobber each
/// other's output.
const CHAT_SERVER_LOG_PATH: &str = "/tmp/astro_s2s_server.log";

/// Must match `TOKEN_HEADER` in `server/s2s/serve_http.py`. Named distinctly
/// from the other three headers for the same reason those differ from each
/// other: a shared header name invites sending the wrong token to the wrong
/// server.
const CHAT_TOKEN_HEADER: &str = "x-astro-s2s-token";

/// The server binds its port before loading any weights (the brain is lazy by
/// default, see `S2S_EAGER_WARMUP`), so this covers process startup only, not
/// a 12B model load. The model's own cold start is reported in-stream as a
/// `loading` status instead of being hidden inside a connect timeout.
const STARTUP_TIMEOUT_SECS: u64 = 90;

/// Ceiling on one turn. Generous because it covers a cold model load on the
/// 16 GB tier (`docs/MEMORY-BUDGET.md` §4) plus generation; the user-facing
/// escape from a slow turn is `cancel()`, not this.
const STREAM_TIMEOUT_SECS: u64 = 600;

#[derive(Debug, Clone)]
pub struct HttpChatClient {
    base_url: String,
    token: String,
    server_config: Arc<Mutex<Option<ChatServerConfig>>>,
    /// Set only when `ensure_running` actually spawned the server itself —
    /// mirrors the other clients, including "only kill what we started".
    child: Arc<Mutex<Option<Child>>>,
    /// Flipped by `cancel`, cleared at the start of each turn.
    cancelled: Arc<AtomicBool>,
}

/// `/config`'s body. `surface` is what proves identity.
#[derive(Debug, Clone, Deserialize, Serialize, specta::Type)]
pub struct ChatServerConfig {
    #[serde(default)]
    pub surface: String,
    #[serde(default)]
    pub asr_backend: String,
    #[serde(default)]
    pub tts_engine: String,
    #[serde(default)]
    pub streaming: bool,
    #[serde(default)]
    pub brain_loaded: bool,
}

/// One frame off the wire, already classified.
///
/// `Unknown` exists so a server that grows a new event kind degrades to
/// "ignored" rather than to "the whole turn failed to parse" — the frontend
/// and the server are versioned together but not deployed atomically.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChatStreamEvent {
    /// Lifecycle text: `loading`, `thinking`.
    Status { text: String },
    /// A delta of the model's private deliberation. Never speak this.
    Thought { text: String },
    /// A delta of the spoken reply. This is the only speakable channel.
    Reply { text: String },
    /// A completed, parsed tool call, or `{"error", "raw"}` if it did not parse.
    ToolCall { payload: serde_json::Value },
    /// A point/rect the avatar should indicate.
    VisualTarget { payload: serde_json::Value },
    /// Terminal success: the assembled reply plus latencies.
    Done { payload: serde_json::Value },
    /// Terminal failure. Arrives in-band because the HTTP status is already
    /// 200 by the time generation starts.
    Error { text: String },
    /// A frame this build does not know about.
    Unknown,
}

/// What is listening on the configured port — same three-way distinction the
/// other three clients draw, for the same reason: "something answered" and
/// "our server answered" are different facts.
#[derive(Debug)]
enum ServerProbe {
    Ours(ChatServerConfig),
    Foreign(String),
    Unreachable(String),
}

fn foreign_server_error(base_url: &str, reason: &str) -> anyhow::Error {
    anyhow!(
        "Refusing to use the server already listening at {}: {}. That is not \
         Astro's reply server, and Astro will not send what you said to a \
         server it cannot authenticate.",
        base_url,
        reason
    )
}

fn unreachable_error(base_url: &str, transport_error: &str) -> anyhow::Error {
    anyhow!(
        "Reply server not reachable at {} ({}). Start it with: \
         ./server/.venv/bin/python -m uvicorn server.s2s.serve_http:app \
         --host 127.0.0.1 --port 8769",
        base_url,
        transport_error
    )
}

impl HttpChatClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            token: Self::load_or_create_token().unwrap_or_default(),
            server_config: Arc::new(Mutex::new(None)),
            child: Arc::new(Mutex::new(None)),
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    /// A separate token file from the other three servers' — see
    /// `CHAT_TOKEN_HEADER`. Created with its final 0600 mode rather than
    /// chmod'ed afterwards, so it is never briefly world-readable.
    pub fn token_file_path() -> Result<PathBuf> {
        let home = std::env::var("HOME").map_err(|_| anyhow!("HOME is not set"))?;
        Ok(PathBuf::from(home)
            .join("Library/Application Support/com.anand.astro")
            .join("s2s-token"))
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
    /// its server.
    pub fn server_config(&self) -> Option<ChatServerConfig> {
        self.server_config.lock().ok().and_then(|c| c.clone())
    }

    /// Asks the in-flight turn to stop. Safe to call when nothing is running.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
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
                "Astro has no reply-server token to authenticate with (could not \
                 read or create {}), so it cannot tell its own server apart from \
                 another one",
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
                .header(CHAT_TOKEN_HEADER, &token)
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
                    "it answered /config with HTTP {} instead of Astro's reply server \
                     configuration",
                    status.as_u16()
                )));
            }
            match response.json::<ChatServerConfig>() {
                Ok(config) if config.surface == "s2s" => Ok(ServerProbe::Ours(config)),
                _ => Ok(ServerProbe::Foreign(
                    "it answered /config with something that is not an Astro reply server \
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
    /// `spawn_command` (via `sh -c` in `spawn_cwd`) and polls `/config`.
    pub fn ensure_running(&self, spawn_command: &str, spawn_cwd: &str) -> Result<()> {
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

        let log = std::fs::File::create(CHAT_SERVER_LOG_PATH)
            .map_err(|e| anyhow!("Failed to create reply server log file: {}", e))?;
        let log_err = log
            .try_clone()
            .map_err(|e| anyhow!("Failed to clone reply server log handle: {}", e))?;

        let token_file = Self::token_file_path()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();

        let resolved_cwd = resolve_spawn_cwd(spawn_cwd)?;

        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg(spawn_command)
            .env("S2S_HTTP_TOKEN_FILE", &token_file)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(log_err));
        if let Some(dir) = resolved_cwd.as_ref() {
            command.current_dir(dir);
        }

        let child = command.spawn().map_err(|e| {
            anyhow!(
                "Failed to start reply server ({}). Command: {} (working directory: {})",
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
            "Reply server didn't become healthy within {}s of starting it.\n\n\
             Last output from {}:\n{}",
            elapsed,
            CHAT_SERVER_LOG_PATH,
            tail
        ))
    }

    /// Streams one reply, calling `on_event` for every frame as it arrives.
    ///
    /// Blocking, and intentionally so: it is driven from a worker thread (the
    /// chat commands use `spawn_blocking`), and `on_event` is where the Tauri
    /// event emit happens.
    pub fn stream_reply(
        &self,
        text: &str,
        image_path: Option<&str>,
        max_tokens: u32,
        mut on_event: impl FnMut(ChatStreamEvent),
    ) -> Result<()> {
        self.health_check()?;
        self.cancelled.store(false, Ordering::SeqCst);

        let url = format!("{}/reply/stream", self.base_url);
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(STREAM_TIMEOUT_SECS))
            .build()?;

        let response = client
            .post(&url)
            .header(CHAT_TOKEN_HEADER, &self.token)
            .json(&serde_json::json!({
                "text": text,
                "image_path": image_path,
                "max_tokens": max_tokens,
            }))
            .send()
            .map_err(|e| anyhow!("Reply server request failed: {}", e))?;

        let status = response.status();
        if !status.is_success() {
            let detail = response
                .text()
                .unwrap_or_else(|_| "(no response body)".to_string());
            return Err(anyhow!("Reply server returned HTTP {}: {}", status, detail));
        }

        read_sse(response, &self.cancelled, &mut on_event);
        Ok(())
    }
}

impl Drop for HttpChatClient {
    /// Kills the server process *we* spawned, if any. A server the user
    /// started by hand has `child == None` and is left alone.
    fn drop(&mut self) {
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                let pid = child.id();
                if let Err(e) = child.kill() {
                    log::warn!("Failed to kill reply server process {}: {}", pid, e);
                } else {
                    log::info!("Killed reply server process {}", pid);
                }
                let _ = child.wait();
            }
        }
    }
}

/// Reads an SSE body, handing each frame to `on_event` *as it arrives* and
/// stopping early if `cancelled` is set.
///
/// Streaming into a callback rather than collecting into a `Vec` is the whole
/// point: buffering the frames and returning them at the end would reproduce
/// exactly the non-streaming latency this path exists to remove.
fn read_sse(reader: impl Read, cancelled: &AtomicBool, on_event: &mut impl FnMut(ChatStreamEvent)) {
    let buffered = BufReader::new(reader);
    for line in buffered.lines() {
        if cancelled.load(Ordering::SeqCst) {
            break;
        }
        let Ok(line) = line else { break };
        let Some(payload) = line.strip_prefix("data: ") else {
            // Blank separators and any comment/keepalive lines. Skipped rather
            // than treated as an error: they are valid SSE framing.
            continue;
        };
        on_event(parse_event(payload));
    }
}

/// One `data:` payload into a typed event.
///
/// An unparseable frame becomes `Unknown` rather than aborting the turn: one
/// bad frame in the middle of a working reply should cost that frame, not the
/// whole conversation.
fn parse_event(payload: &str) -> ChatStreamEvent {
    serde_json::from_str::<ChatStreamEvent>(payload).unwrap_or(ChatStreamEvent::Unknown)
}

/// Best-effort read of the last `max_bytes` of the server log, for errors.
fn read_log_tail(max_bytes: u64) -> String {
    let Ok(mut file) = std::fs::File::open(CHAT_SERVER_LOG_PATH) else {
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
/// `None` meaning "inherit the app's own" — mirrors the other three clients,
/// with the marker file changed to this server's own module path.
fn resolve_spawn_cwd(configured: &str) -> Result<Option<PathBuf>> {
    let configured = configured.trim();
    if !configured.is_empty() {
        let path = expand_tilde(configured);
        if !path.is_dir() {
            return Err(anyhow!(
                "Reply server working directory does not exist: {}. \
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
        if candidate.join("server/s2s/serve_http.py").is_file() {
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

/// Runs `f` on a fresh, plain OS thread and blocks the caller until it's done —
/// `reqwest::blocking` cannot be entered from a thread already inside a tokio
/// runtime (Tauri's command/event machinery).
fn run_off_tokio<T, F>(f: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T> + Send + 'static,
{
    std::thread::spawn(f)
        .join()
        .map_err(|_| anyhow!("Reply-server HTTP request thread panicked"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(stream: &str, cancelled: bool) -> Vec<ChatStreamEvent> {
        let flag = AtomicBool::new(cancelled);
        let mut events = Vec::new();
        read_sse(stream.as_bytes(), &flag, &mut |e| events.push(e));
        events
    }

    /// The exact frames `server/s2s/serve_http.py` emits, captured verbatim.
    /// A rename on either side is a silent runtime failure otherwise, because
    /// serde would fall through to `Unknown` and the UI would show nothing
    /// rather than erroring.
    const CAPTURED_STREAM: &str = concat!(
        "data: {\"kind\": \"status\", \"text\": \"thinking\"}\n",
        "\n",
        "data: {\"kind\": \"thought\", \"text\": \"user wants Safari\"}\n",
        "\n",
        "data: {\"kind\": \"reply\", \"text\": \"Safari khol diya\"}\n",
        "\n",
        "data: {\"kind\": \"tool_call\", \"payload\": {\"name\": \"launch_app\"}}\n",
        "\n",
        "data: {\"kind\": \"done\", \"payload\": {\"reply\": \"Safari khol diya\"}}\n",
        "\n",
    );

    #[test]
    fn reads_every_kind_the_server_actually_emits() {
        let events = collect(CAPTURED_STREAM, false);

        assert_eq!(events.len(), 5, "one event per data frame, blanks skipped");
        assert!(matches!(&events[0], ChatStreamEvent::Status { text } if text == "thinking"));
        assert!(matches!(&events[1], ChatStreamEvent::Thought { .. }));
        assert!(
            matches!(&events[2], ChatStreamEvent::Reply { text } if text == "Safari khol diya")
        );
        assert!(matches!(&events[3], ChatStreamEvent::ToolCall { .. }));
        assert!(matches!(&events[4], ChatStreamEvent::Done { .. }));
    }

    #[test]
    fn keeps_thought_and_reply_on_separate_variants() {
        // The one distinction that must never collapse: only `Reply` is
        // speakable. If a `thought` frame ever deserialized as `Reply`, the
        // model's private deliberation would be spoken aloud.
        let events = collect(CAPTURED_STREAM, false);
        let spoken: Vec<String> = events
            .iter()
            .filter_map(|e| match e {
                ChatStreamEvent::Reply { text } => Some(text.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(spoken, vec!["Safari khol diya".to_string()]);
    }

    #[test]
    fn an_unknown_kind_costs_one_frame_not_the_whole_turn() {
        let stream = "data: {\"kind\": \"telemetry\", \"text\": \"x\"}\n\ndata: {\"kind\": \"reply\", \"text\": \"hi\"}\n\n";
        let events = collect(stream, false);
        assert!(matches!(events[0], ChatStreamEvent::Unknown));
        assert!(matches!(&events[1], ChatStreamEvent::Reply { text } if text == "hi"));
    }

    #[test]
    fn a_malformed_frame_does_not_panic_or_abort_the_stream() {
        let stream = "data: not json at all\n\ndata: {\"kind\": \"done\", \"payload\": {}}\n\n";
        let events = collect(stream, false);
        assert_eq!(events.len(), 2);
        assert!(matches!(events[0], ChatStreamEvent::Unknown));
        assert!(matches!(events[1], ChatStreamEvent::Done { .. }));
    }

    #[test]
    fn cancelling_stops_the_read_before_the_stream_ends() {
        assert!(
            collect(CAPTURED_STREAM, true).is_empty(),
            "an already-cancelled turn must not deliver frames"
        );
    }

    #[test]
    fn config_deserializes_the_servers_real_response() {
        let captured = r#"{"surface":"s2s","asr_backend":"astro","tts_engine":"kokoro","streaming":true,"brain_loaded":false,"system_prompt_chars":912}"#;
        let config: ChatServerConfig =
            serde_json::from_str(captured).expect("captured /config must parse");
        assert_eq!(config.surface, "s2s");
        assert_eq!(config.asr_backend, "astro");
        assert!(config.streaming);
        assert!(!config.brain_loaded);
    }

    #[test]
    fn resolve_spawn_cwd_never_yields_an_empty_path_for_an_empty_setting() {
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

    #[test]
    fn expand_tilde_resolves_home_relative_paths() {
        let home = std::env::var("HOME").expect("HOME must be set for this test");
        assert_eq!(expand_tilde("~"), PathBuf::from(&home));
        assert_eq!(expand_tilde("~/astro"), PathBuf::from(&home).join("astro"));
        assert_eq!(expand_tilde("~other"), PathBuf::from("~other"));
    }
}
