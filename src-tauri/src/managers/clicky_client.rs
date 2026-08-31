use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Snapshot of Clicky's `/state` endpoint. Screen Recording is actually two
/// separate macOS grants: `has_screen_recording_permission` is the CGPreflight
/// check, while `has_screen_content_permission` is whether ScreenCaptureKit
/// will actually return displays. The former can be `true` while the latter
/// is `false` — that's the state where screen capture silently fails with
/// "the user declined TCC" and no system prompt appears. After approving the
/// ScreenCaptureKit prompt, Clicky must be restarted before it takes effect.
#[derive(Serialize, Deserialize, Type, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ClickyState {
    pub voice_state: String,
    pub has_accessibility_permission: bool,
    pub has_screen_recording_permission: bool,
    pub has_screen_content_permission: bool,
    pub has_microphone_permission: bool,
}

/// Client for the headless Clicky helper — a small local HTTP server that
/// exposes screen state/capture/point/ask endpoints for an agentic overlay.
/// Mirrors `HttpAsrClient`'s adopt-or-spawn pattern, but Clicky's lifetime is
/// app-scoped rather than tied to a selected model: it's registered once in
/// Tauri state during `initialize_core_logic` and lives for the whole run of
/// Astro, instead of being constructed per-engine inside
/// `TranscriptionManager` the way `HttpAsrClient` is.
///
/// If Clicky isn't already up, `ensure_running` spawns it itself (see
/// `settings.clicky_autostart_command`/`_cwd`) rather than requiring the user
/// to start it by hand first.
///
/// The spawned process is a separate PID Rust doesn't own by default —
/// dropping `ClickyClient` only frees the `base_url` string, not the actual
/// process. `child` tracks the process *we* spawned so `Drop` can kill it,
/// which is what actually stops Clicky when Astro quits. If Clicky was
/// already running when `ensure_running` was called (the user started it
/// manually), `child` stays `None` and we never touch it — only processes we
/// spawned ourselves get killed by us.
#[derive(Debug, Clone)]
pub struct ClickyClient {
    base_url: String,
    child: Arc<Mutex<Option<Child>>>,
}

impl ClickyClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            child: Arc::new(Mutex::new(None)),
        }
    }

    /// Confirms Clicky is reachable, so callers get a clear "not running"
    /// error instead of a mysterious failure later when they try to use it.
    pub fn health_check(&self) -> Result<()> {
        let base_url = self.base_url.clone();
        run_off_tokio(move || {
            let url = format!("{}/health", base_url);
            let client = reqwest::blocking::Client::builder()
                .timeout(std::time::Duration::from_secs(3))
                .build()?;
            client
                .get(&url)
                .send()
                .map_err(|e| {
                    anyhow!(
                        "Clicky not reachable at {} ({}). Start it first or enable autostart in settings.",
                        base_url,
                        e
                    )
                })?
                .error_for_status()
                .map_err(|e| anyhow!("Clicky health check failed: {}", e))?;
            Ok(())
        })
    }

    /// Fetches Clicky's current state — voice state plus the four macOS
    /// permission flags — so the UI can show live pass/fail status.
    pub fn fetch_state(&self) -> Result<ClickyState> {
        let base_url = self.base_url.clone();
        run_off_tokio(move || {
            let url = format!("{}/state", base_url);
            let client = reqwest::blocking::Client::builder()
                .timeout(std::time::Duration::from_secs(3))
                .build()?;
            let state = client
                .get(&url)
                .send()
                .map_err(|e| anyhow!("Clicky not reachable at {} ({}).", base_url, e))?
                .error_for_status()
                .map_err(|e| anyhow!("Clicky state request failed: {}", e))?
                .json::<ClickyState>()
                .map_err(|e| anyhow!("Failed to parse Clicky state response: {}", e))?;
            Ok(state)
        })
    }

    /// Triggers the macOS ScreenCaptureKit permission prompt via Clicky.
    /// Note: Clicky must be restarted after the user approves for
    /// ScreenCaptureKit to actually pick up the grant.
    pub fn request_permissions(&self) -> Result<()> {
        let base_url = self.base_url.clone();
        run_off_tokio(move || {
            let url = format!("{}/permissions/request", base_url);
            let client = reqwest::blocking::Client::builder()
                .timeout(std::time::Duration::from_secs(3))
                .build()?;
            client
                .post(&url)
                .send()
                .map_err(|e| anyhow!("Clicky not reachable at {} ({}).", base_url, e))?
                .error_for_status()
                .map_err(|e| anyhow!("Clicky permission request failed: {}", e))?;
            Ok(())
        })
    }

    /// Makes sure Clicky is reachable, spawning it if it isn't.
    ///
    /// `spawn_command` is run via `sh -c` in `spawn_cwd`. stdout/stderr are
    /// redirected to `/tmp/clicky_server.log` so a failed cold start is
    /// diagnosable instead of silently swallowed. Polls for up to 90s before
    /// giving up, in case Clicky has its own slow startup work to do.
    pub fn ensure_running(&self, spawn_command: &str, spawn_cwd: &str) -> Result<()> {
        if self.health_check().is_ok() {
            return Ok(());
        }
        if spawn_command.trim().is_empty() {
            return self.health_check(); // surfaces the normal "not reachable" error
        }

        let log = std::fs::File::create("/tmp/clicky_server.log")
            .map_err(|e| anyhow!("Failed to create Clicky log file: {}", e))?;
        let log_err = log
            .try_clone()
            .map_err(|e| anyhow!("Failed to clone Clicky log handle: {}", e))?;

        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg(spawn_command)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(log_err));
        // Empty means "inherit Astro's own cwd" — see the equivalent note in
        // `HttpAsrClient::ensure_running` for why this can't just be passed
        // straight to `current_dir`.
        if !spawn_cwd.trim().is_empty() {
            command.current_dir(spawn_cwd);
        }
        let child = command
            .spawn()
            .map_err(|e| anyhow!("Failed to start Clicky ({}). Command: {}", e, spawn_command))?;
        // Tracked so Drop can kill it later — see the struct doc comment.
        *self.child.lock().unwrap() = Some(child);

        for _ in 0..90 {
            std::thread::sleep(Duration::from_secs(1));
            if self.health_check().is_ok() {
                return Ok(());
            }
        }
        Err(anyhow!(
            "Clicky didn't become healthy within 90s of starting it. \
             Check /tmp/clicky_server.log for details."
        ))
    }
}

impl Drop for ClickyClient {
    /// Kills the Clicky process *we* spawned, if any, so quitting Astro
    /// doesn't leave an orphaned helper process running forever.
    /// `Arc<Mutex<..>>` means every clone of this client runs this on drop,
    /// but `.take()` guarantees only the clone that drops last (the one that
    /// actually empties the `Option`) sends the kill — the others see `None`
    /// and no-op.
    fn drop(&mut self) {
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                let pid = child.id();
                if let Err(e) = child.kill() {
                    log::warn!("Failed to kill Clicky process {}: {}", pid, e);
                } else {
                    log::info!("Killed Clicky process {}", pid);
                }
                // Reap so it doesn't linger as a zombie.
                let _ = child.wait();
            }
        }
    }
}

/// Runs `f` on a fresh, plain OS thread and blocks the caller until it's
/// done. `reqwest::blocking` builds its own tiny tokio runtime internally;
/// entering (and later dropping) that runtime panics with "Cannot drop a
/// runtime in a context where blocking is not allowed" if the calling thread
/// is already a tokio worker thread (which it is here — Tauri's async
/// command/event machinery runs on its own runtime). A dedicated
/// `std::thread` has no tokio context at all, so the blocking client is safe
/// to construct and tear down there.
fn run_off_tokio<T, F>(f: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T> + Send + 'static,
{
    std::thread::spawn(f)
        .join()
        .map_err(|_| anyhow!("Clicky HTTP request thread panicked"))?
}
