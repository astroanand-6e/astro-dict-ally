//! Client for a locally-run VLM HTTP server — the sibling of
//! `http_asr_client.rs`, for screen context instead of speech.
//!
//! Same shape, same reasoning, deliberately: `HttpAsrClient` already proved
//! this pattern (Rust talking to a local Python/MLX process over loopback
//! HTTP with a shared-secret token file) for the ASR stage. T-056's brief was
//! to reuse that pattern rather than invent a second mechanism for screen
//! context, and this module is that reuse — a second server
//! (`server/vlm/serve_http.py`, not yet written; Jim/T-055 owns proving the
//! Python side loads LFM2.5-VL-3B and can emit a tool call at all) fronting a
//! different model, addressed the same way.
//!
//! What is intentionally NOT duplicated from `http_asr_client.rs`: process
//! lifecycle (`ensure_running`/spawn/kill-on-drop) and the model-download
//! progress plumbing. Both are real work but orthogonal to the wire contract
//! this task is about, and cloning ~250 lines of spawn/poll/kill machinery
//! into a second file before the Python server they'd manage even exists
//! would be speculative. `probe`/`health_check` (is *our* server answering)
//! and `describe_screen` (the actual request) are what the wire contract in
//! `docs/SCREEN-CONTEXT.md` needs proven; lifecycle management is a
//! follow-up once `server/vlm/serve_http.py` is real.
//!
//! ## Wire contract (agreed with Jim/T-055 — see `docs/SCREEN-CONTEXT.md`)
//!
//! - `GET /health` — unauthenticated, `{"status": "ok"}`.
//! - `GET /config` — authenticated, `{"backend": ..., "model": ...}` (`model`
//!   optional), used by `probe` exactly the way `HttpAsrClient::probe` uses
//!   ASR's `/config`: proving "this is our server", not just "something
//!   answered this port".
//! - `POST /describe` — authenticated, `multipart/form-data`: an `image`
//!   file part (raw PNG bytes, `image/png`) and a `prompt` text field.
//!   Multipart (not base64-in-JSON) to match `/transcribe`'s existing shape
//!   and avoid ~33% overhead on image bytes. Response JSON:
//!   `{"text": string, "tool_call": object | null, "raw": string}}` —
//!   `tool_call` is `null` when the server has not parsed the model's raw
//!   tool-call text into structured JSON (acceptable per the agreed
//!   contract; `raw` always carries what the model actually emitted).

use anyhow::{anyhow, Result};
use serde::Deserialize;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::Mutex;

/// Header the VLM server authenticates on. Must match `TOKEN_HEADER` in
/// `server/vlm/serve_http.py` once it exists. Named distinctly from ASR's
/// `x-wispr-token` because these are two different servers with two
/// different token files — a shared header name inviting a client to send
/// the wrong token to the wrong server is exactly the confusion
/// `HttpAsrClient`'s own `ServerProbe::Foreign` case exists to catch, so it's
/// avoided here at the naming level too.
const VLM_TOKEN_HEADER: &str = "x-astro-vlm-token";

/// Client for a locally-run VLM HTTP server (e.g. LFM2.5-VL-3B served via
/// `server/vlm/serve_http.py`). See module docs for the agreed wire
/// contract and what this deliberately does not (yet) duplicate from
/// `HttpAsrClient`.
#[derive(Debug, Clone)]
pub struct HttpVlmClient {
    base_url: String,
    token: String,
    server_config: std::sync::Arc<Mutex<Option<VlmServerConfig>>>,
}

/// `/config`'s body — mirrors `http_asr_client::ServerConfig`.
#[derive(Debug, Clone, Deserialize)]
pub struct VlmServerConfig {
    pub backend: String,
    #[serde(default)]
    pub model: Option<String>,
}

/// `/describe`'s response body.
#[derive(Debug, Clone, Deserialize)]
pub struct DescribeResponse {
    /// The model's plain-text output.
    pub text: String,
    /// A structured tool call, if the server parsed one out of the model's
    /// raw output. `None` is an accepted, non-error outcome — Jim's smoke
    /// test may ship `raw`-only before a Pythonic-call parser exists.
    #[serde(default)]
    pub tool_call: Option<serde_json::Value>,
    /// The model's raw wire-format output verbatim (e.g. LFM's Pythonic
    /// call text), for provenance/debugging regardless of whether
    /// `tool_call` was parseable.
    pub raw: String,
}

/// What is listening on the configured port, mirroring
/// `http_asr_client::ServerProbe` exactly — same three-way distinction, same
/// reason: "something answered" and "our server answered" are different
/// facts, and only the second is safe to send screen captures to.
#[derive(Debug)]
enum ServerProbe {
    Ours(VlmServerConfig),
    Foreign(String),
    Unreachable(String),
}

fn foreign_server_error(base_url: &str, reason: &str) -> anyhow::Error {
    anyhow!(
        "Refusing to use the server already listening at {}: {}. That is not \
         Astro's VLM server, and Astro will not send screen captures to a \
         server it cannot authenticate.",
        base_url,
        reason
    )
}

fn unreachable_error(base_url: &str, transport_error: &str) -> anyhow::Error {
    anyhow!(
        "VLM server not reachable at {} ({}). Start it with: \
         ./server/.venv/bin/python -m uvicorn server.vlm.serve_http:app \
         --host 127.0.0.1 --port 8767",
        base_url,
        transport_error
    )
}

impl HttpVlmClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            token: Self::load_or_create_token().unwrap_or_default(),
            server_config: std::sync::Arc::new(Mutex::new(None)),
        }
    }

    /// Deliberately a separate token file from ASR's — see
    /// `VLM_TOKEN_HEADER`'s doc comment. Same 0600-before-any-content
    /// reasoning as `HttpAsrClient::load_or_create_token`: never briefly
    /// world-readable between `create` and `set_permissions`.
    pub fn token_file_path() -> Result<PathBuf> {
        let home = std::env::var("HOME").map_err(|_| anyhow!("HOME is not set"))?;
        Ok(PathBuf::from(home)
            .join("Library/Application Support/com.anand.astro")
            .join("vlm-token"))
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

    pub fn server_config(&self) -> Option<VlmServerConfig> {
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
                "Astro has no VLM token to authenticate with (could not read or \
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
                .header(VLM_TOKEN_HEADER, &token)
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
                    "it answered /config with HTTP {} instead of Astro's VLM server \
                     configuration",
                    status.as_u16()
                )));
            }
            match response.json::<VlmServerConfig>() {
                Ok(config) if !config.backend.trim().is_empty() => Ok(ServerProbe::Ours(config)),
                _ => Ok(ServerProbe::Foreign(
                    "it answered /config with something that is not an Astro VLM server \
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

    /// Confirms the server is reachable *and is Astro's own*, mirroring
    /// `HttpAsrClient::health_check`.
    pub fn health_check(&self) -> Result<()> {
        match self.probe() {
            ServerProbe::Ours(_) => Ok(()),
            ServerProbe::Foreign(reason) => Err(foreign_server_error(&self.base_url, &reason)),
            ServerProbe::Unreachable(e) => Err(unreachable_error(&self.base_url, &e)),
        }
    }

    /// Sends a screenshot and a prompt to `/describe`, returning the model's
    /// text/tool-call/raw output. `image_png` is raw PNG bytes — the caller
    /// is expected to have gotten these from
    /// `screen_capture::capture_screen_png` (fixture or live), not to encode
    /// them itself; this function does no format conversion, it only ships
    /// bytes.
    pub fn describe_screen(&self, image_png: &[u8], prompt: &str) -> Result<DescribeResponse> {
        // Fail before spending a network round trip on a server we've never
        // confirmed is ours — same ordering `HttpAsrClient::transcribe`
        // relies on `ensure_running`/`health_check` for, made explicit here
        // since this module has no `ensure_running` yet (see module docs).
        self.health_check()?;

        let base_url = self.base_url.clone();
        let token = self.token.clone();
        let image_png = image_png.to_vec();
        let prompt = prompt.to_string();
        run_off_tokio(move || {
            let url = format!("{}/describe", base_url);
            let client = reqwest::blocking::Client::builder()
                // Vision-model inference is slower than ASR's sub-second
                // transcription and slower than the ASR client's own 60s
                // cap; generous headroom for a cold model load plus a
                // multi-hundred-token generation on CPU/MLX contention.
                .timeout(std::time::Duration::from_secs(120))
                .build()?;

            let image_part = reqwest::blocking::multipart::Part::bytes(image_png)
                .file_name("screen.png")
                .mime_str("image/png")?;
            let form = reqwest::blocking::multipart::Form::new()
                .part("image", image_part)
                .text("prompt", prompt);

            let response = client
                .post(&url)
                .header(VLM_TOKEN_HEADER, &token)
                .multipart(form)
                .send()
                .map_err(|e| anyhow!("VLM server request failed: {}", e))?;

            if response.status() == reqwest::StatusCode::UNAUTHORIZED {
                return Err(anyhow!(
                    "The VLM server at {} rejected Astro's token, so it is no longer \
                     Astro's own server.",
                    base_url
                ));
            }

            let response = response
                .error_for_status()
                .map_err(|e| anyhow!("VLM server returned an error: {}", e))?;

            response
                .json::<DescribeResponse>()
                .map_err(|e| anyhow!("Failed to parse VLM server response: {}", e))
        })
    }
}

/// Runs `f` on a fresh, plain OS thread and blocks the caller until it's
/// done — identical rationale to `http_asr_client::run_off_tokio`:
/// `reqwest::blocking` cannot be entered from a thread already inside a
/// tokio runtime (Tauri's command/event machinery), so this hops to a plain
/// `std::thread` first.
fn run_off_tokio<T, F>(f: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T> + Send + 'static,
{
    std::thread::spawn(f)
        .join()
        .map_err(|_| anyhow!("VLM HTTP request thread panicked"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describe_response_deserializes_with_null_tool_call() {
        // Exercises the exact "raw-only, no parsed tool_call yet" shape the
        // agreed contract explicitly allows Jim's smoke test to ship first.
        let body = r#"{"text": "a login button", "tool_call": null, "raw": "click(button)"}"#;
        let parsed: DescribeResponse = serde_json::from_str(body).unwrap();
        assert_eq!(parsed.text, "a login button");
        assert!(parsed.tool_call.is_none());
        assert_eq!(parsed.raw, "click(button)");
    }

    #[test]
    fn describe_response_deserializes_with_structured_tool_call() {
        let body = r#"{"text": "clicking it", "tool_call": {"name": "click", "args": {"element_index": 3}}, "raw": "click(3)"}"#;
        let parsed: DescribeResponse = serde_json::from_str(body).unwrap();
        assert_eq!(
            parsed.tool_call.unwrap()["name"],
            serde_json::json!("click")
        );
    }

    #[test]
    fn token_file_path_is_distinct_from_asr_token_file() {
        let vlm_path = HttpVlmClient::token_file_path().unwrap();
        let asr_path = super::super::http_asr_client::HttpAsrClient::token_file_path().unwrap();
        assert_ne!(
            vlm_path, asr_path,
            "VLM and ASR must use separate token files — sharing one would let a \
             process holding one server's token authenticate to the other"
        );
    }
}
