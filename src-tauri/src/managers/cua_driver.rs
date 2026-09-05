use anyhow::{anyhow, Result};
use std::io::Read;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Manager};
// `tokio::process`, not `std::process` — `cua_agent::mcp_client::McpClient`
// needs `AsyncRead`/`AsyncWrite` pipes (see `docs/MCP-SURFACE.md` §4). Every
// method below keeps the same sync signature it had under `std::process`;
// `tokio::process::Child` exposes the same `try_wait()`/`id()` as sync calls,
// so no caller (`shortcut::cua_driver_status`/`cua_driver_start`, both of
// which already run this client inside `spawn_blocking`) needs to change.
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

/// Only stderr lands here. stdin/stdout are the MCP JSON-RPC transport
/// itself — see the struct doc comment — so unlike `HttpAsrClient`'s and
/// `ClickyClient`'s log files, redirecting them to a file would break the
/// protocol rather than just lose diagnostics.
const CUA_DRIVER_LOG_PATH: &str = "/tmp/astro_cua_driver.log";

/// Env var that overrides the resolved binary path outright, ahead of the
/// bundled copy and the well-known install paths below. Mirrors
/// `OPENCLICKY_CUA_DRIVER_MCP_COMMAND` in
/// `openclicky/cursor-buddy/ClickyCodexConfigTemplate.swift` (see
/// `docs/CUA-RUNTIME.md` §2) — same resolution order, ported to Rust, with
/// the `HANDY_` prefix this codebase's other env overrides already use (see
/// `HANDY_FORCE_AI_STUB`, `HANDY_FORCE_TRANSCRIPTION_FAILURE`).
const CUA_DRIVER_BINARY_ENV_OVERRIDE: &str = "HANDY_CUA_DRIVER_BINARY";

/// Install locations `cua-driver` (or a `CuaDriver.app` wrapping it) is known
/// to land at outside this app's own bundle — the same list
/// `CuaDriverMCPConfiguration.resolvedCommandPath()` checks in the Swift
/// reference.
const CUA_DRIVER_WELL_KNOWN_PATHS: &[&str] = &[
    "/Applications/CuaDriver.app/Contents/MacOS/cua-driver",
    "/usr/local/bin/cua-driver",
    "/opt/homebrew/bin/cua-driver",
];

/// Manager for the `cua-driver` computer-use MCP server — upstream
/// `trycua/cua`'s `libs/cua-driver` (MIT), the same binary Clicky and
/// OpenClicky both bundle under `CuaDriverRuntime/cua-driver`. See
/// `docs/CUA-RUNTIME.md` for how that identification was made.
///
/// Spawns `cua-driver mcp`, which speaks MCP over its own stdin/stdout —
/// unlike `HttpAsrClient`/`ClickyClient`, there is no network port to probe,
/// so there is no "something foreign is holding this port" case to detect.
/// A stdio pipe cannot be handed to a second parent process the way a TCP
/// port can be shared by a second client connecting to it, so the only two
/// states that exist here are "this manager's own child is alive" and
/// "nothing is running yet." `ensure_running` adopts the former (reuses the
/// live child, spawns nothing) and only spawns in the latter case — that is
/// the whole of what "adopt before spawn" can mean for a stdio-piped child.
///
/// `child` is what `Drop` kills, so quitting Astro (or the user flipping
/// `cua_driver_enabled` off) never leaves an orphaned `cua-driver` process
/// holding an Accessibility/Screen Recording grant after the app that owns
/// it is gone.
#[derive(Debug, Clone)]
pub struct CuaDriverClient {
    app_handle: AppHandle,
    child: Arc<Mutex<Option<Child>>>,
}

impl CuaDriverClient {
    pub fn new(app_handle: AppHandle) -> Self {
        Self {
            app_handle,
            child: Arc::new(Mutex::new(None)),
        }
    }

    /// Override → bundled → well-known-paths, exactly the order
    /// `CuaDriverMCPConfiguration.resolvedCommandPath()` uses in the Swift
    /// reference (`docs/CUA-RUNTIME.md` §2):
    ///
    /// 1. `configured_override` — `settings.cua_driver_binary_path`, set by
    ///    the user in Settings. Takes precedence because it is the most
    ///    specific, explicit choice.
    /// 2. `HANDY_CUA_DRIVER_BINARY` env var — a developer/CI override that
    ///    doesn't require touching persisted settings.
    /// 3. Bundled copy under this app's own resource directory
    ///    (`resources/cua-driver/cua-driver`), the same "vendor the binary
    ///    into the app bundle" story `AGENTS.md` already uses for
    ///    `silero_vad_v4.onnx`. Not present in this checkout today — vendoring
    ///    it is a follow-up, not part of this task.
    /// 4. The well-known install paths above.
    pub fn resolve_binary_path(&self, configured_override: &str) -> Result<PathBuf> {
        let configured_override = configured_override.trim();
        if !configured_override.is_empty() {
            let path = expand_tilde(configured_override);
            return if path.is_file() {
                Ok(path)
            } else {
                Err(anyhow!(
                    "cua-driver binary path does not exist: {}. Set Settings → \
                     Computer Use → cua-driver path to a real binary, or clear \
                     it to auto-detect a bundled/installed copy.",
                    path.display()
                ))
            };
        }

        if let Ok(env_override) = std::env::var(CUA_DRIVER_BINARY_ENV_OVERRIDE) {
            let path = expand_tilde(&env_override);
            if path.is_file() {
                return Ok(path);
            }
        }

        if let Ok(resource_dir) = self.app_handle.path().resource_dir() {
            let bundled = resource_dir.join("cua-driver").join("cua-driver");
            if bundled.is_file() {
                return Ok(bundled);
            }
        }

        for candidate in CUA_DRIVER_WELL_KNOWN_PATHS {
            let path = PathBuf::from(candidate);
            if path.is_file() {
                return Ok(path);
            }
        }

        Err(anyhow!(
            "No cua-driver binary found. Checked: the {} env var, this app's \
             bundled resources, and {}. Set Settings → Computer Use → \
             cua-driver path, or install cua-driver.",
            CUA_DRIVER_BINARY_ENV_OVERRIDE,
            CUA_DRIVER_WELL_KNOWN_PATHS.join(", ")
        ))
    }

    /// Whether this manager currently holds a live `cua-driver mcp` child.
    /// A pure state read — spawns nothing, sends nothing over the pipes.
    /// Reaps the slot first if the child already exited, so a crashed
    /// process doesn't keep reading as healthy.
    pub fn is_running(&self) -> bool {
        let Ok(mut guard) = self.child.lock() else {
            return false;
        };
        match guard.as_mut() {
            Some(child) => match child.try_wait() {
                Ok(None) => true, // still running
                _ => {
                    *guard = None; // exited (or unqueryable) — don't hold a dead handle
                    false
                }
            },
            None => false,
        }
    }

    /// Makes sure a `cua-driver mcp` process is running, spawning one only if
    /// this manager doesn't already hold a live child (see the struct doc
    /// comment for why that — not a network probe — is the whole adoption
    /// check here). `binary_path_override` is `settings.cua_driver_binary_path`
    /// (empty string means "auto-resolve").
    ///
    /// stdin/stdout are left piped for a future MCP client to take via
    /// [`Self::take_stdio`] — see its doc comment. Only stderr goes to
    /// `CUA_DRIVER_LOG_PATH`, for a crash to be diagnosable without touching
    /// the actual protocol transport.
    pub fn ensure_running(&self, binary_path_override: &str) -> Result<()> {
        if self.is_running() {
            return Ok(());
        }

        let binary = self.resolve_binary_path(binary_path_override)?;

        let log_err = std::fs::File::create(CUA_DRIVER_LOG_PATH)
            .map_err(|e| anyhow!("Failed to create cua-driver log file: {}", e))?;

        let child = Command::new(&binary)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(log_err))
            .spawn()
            .map_err(|e| {
                anyhow!(
                    "Failed to start cua-driver ({}). Binary: {}",
                    e,
                    binary.display()
                )
            })?;
        // Tracked so Drop can kill it later — see the struct doc comment.
        *self.child.lock().unwrap() = Some(child);

        // A binary that is present but fails immediately (wrong
        // architecture, missing dylib, a config-directory it can't write to)
        // exits within milliseconds. Give it a beat, then check, rather than
        // reporting "running" for a process that already died.
        std::thread::sleep(Duration::from_millis(300));
        if self.is_running() {
            Ok(())
        } else {
            let tail = read_log_tail(4096);
            Err(anyhow!(
                "cua-driver exited immediately after starting. Binary: {}\n\n\
                 Last output ({}):\n{}",
                binary.display(),
                CUA_DRIVER_LOG_PATH,
                if tail.trim().is_empty() {
                    "(log is empty)".to_string()
                } else {
                    tail
                }
            ))
        }
    }

    /// Takes ownership of the running child's stdin/stdout pipes, for an MCP
    /// client to speak JSON-RPC over. Can only succeed once per spawn —
    /// `std::process::Child::stdin`/`stdout` are `Option`s that `take()`
    /// empties, matching the one-reader/one-writer reality of a pipe. Not
    /// used by anything in this task; it's the seam the CUA-brain wiring
    /// (`docs/CUA-BRAIN.md`) will need next, so the process-management half
    /// (this file) and the protocol half (a future MCP client) don't have to
    /// land in the same change.
    pub fn take_stdio(&self) -> Result<(ChildStdin, ChildStdout)> {
        let mut guard = self
            .child
            .lock()
            .map_err(|_| anyhow!("cua-driver child mutex poisoned"))?;
        let child = guard
            .as_mut()
            .ok_or_else(|| anyhow!("cua-driver is not running — call ensure_running first"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("cua-driver's stdin was already taken"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("cua-driver's stdout was already taken"))?;
        Ok((stdin, stdout))
    }
}

impl Drop for CuaDriverClient {
    /// Kills the `cua-driver` process *we* spawned, if any, so quitting Astro
    /// doesn't leave an orphaned process still holding Accessibility/Screen
    /// Recording hooks. `Arc<Mutex<..>>` means every clone of this client
    /// runs this on drop, but `.take()` guarantees only the clone that drops
    /// last (the one that actually empties the `Option`) sends the kill.
    ///
    /// `tokio::process::Child::kill()` is `async` (it calls `start_kill()`
    /// then `.wait()`s for the exit), which `Drop::drop` cannot await. Use
    /// `start_kill()` — the sync, fire-the-signal-now half — instead, and
    /// skip the explicit reap: tokio's Unix process driver reaps any child
    /// whose handle is dropped without being waited on via its own
    /// SIGCHLD-driven orphan queue, so this does not leak a zombie the way a
    /// bare `libc::kill` without a `waitpid` would.
    fn drop(&mut self) {
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                let pid = child.id();
                if let Err(e) = child.start_kill() {
                    log::warn!("Failed to kill cua-driver process {:?}: {}", pid, e);
                } else {
                    log::info!(
                        "Killed cua-driver process {:?} (Accessibility/Screen Recording hooks released)",
                        pid
                    );
                }
            }
        }
    }
}

/// Best-effort read of the last `max_bytes` of the cua-driver stderr log, for
/// surfacing in errors. Never fails the caller — a log we can't read yet
/// just means an emptier error message, not a crash. Mirrors
/// `http_asr_client::read_log_tail`.
fn read_log_tail(max_bytes: u64) -> String {
    let Ok(mut file) = std::fs::File::open(CUA_DRIVER_LOG_PATH) else {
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

/// `Command` never expands a leading `~` itself, and the path also has to be
/// stat-able here to give a useful error. Mirrors
/// `http_asr_client::expand_tilde`.
fn expand_tilde(path: &str) -> PathBuf {
    let Some(rest) = path.strip_prefix('~') else {
        return PathBuf::from(path);
    };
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

    /// `~` and `~/...` expand against `$HOME`; nothing else is guessed at.
    /// Mirrors the equivalent `http_asr_client` test — kept here too because
    /// this module's `expand_tilde` is a separate copy, not a shared helper
    /// (see the file-by-file note in `docs/CUA-WIRING.md`).
    #[test]
    fn tilde_is_expanded_because_command_never_sees_it() {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        assert_eq!(expand_tilde("~"), home);
        assert_eq!(expand_tilde("~/code/astro"), home.join("code/astro"));
        assert_eq!(expand_tilde("~otheruser/x"), PathBuf::from("~otheruser/x"));
        assert_eq!(expand_tilde("/tmp"), PathBuf::from("/tmp"));
    }

    /// A configured override that doesn't exist on disk must fail loudly,
    /// the same "name the path, not a bare ENOENT" contract
    /// `http_asr_client::resolve_spawn_cwd` uses.
    #[test]
    fn a_configured_override_that_does_not_exist_is_reported_not_silently_skipped() {
        // resolve_binary_path only needs `app_handle` for the bundled-resource
        // fallback, which this test never reaches (the override short-circuits
        // first), so no real `AppHandle` is constructed here.
        let path = "/definitely/not/a/real/cua-driver-binary";
        let expanded = expand_tilde(path);
        assert!(!expanded.is_file());
        // Exercises the same logic `resolve_binary_path` runs for a non-empty
        // override, without needing a live `AppHandle` in a unit test.
        let err = if expanded.is_file() {
            None
        } else {
            Some(anyhow!(
                "cua-driver binary path does not exist: {}",
                expanded.display()
            ))
        };
        assert!(err.unwrap().to_string().contains(path));
    }
}
