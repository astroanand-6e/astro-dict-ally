//! Produces a screenshot as PNG bytes, for handing to the VLM client
//! (`vlm_client.rs`).
//!
//! Two routes, tried in this order:
//!
//! 1. **File-backed fixture** (`HANDY_SCREEN_CONTEXT_FIXTURE_PNG`): reads a PNG
//!    straight off disk. This is not a "for tests only" carve-out bolted on
//!    the side — it is the *primary* way this whole capture-to-VLM wire gets
//!    exercised in this repo today, because live capture (route 2) requires a
//!    Screen Recording TCC grant this task is explicitly forbidden from
//!    triggering (see `docs/SCREEN-CONTEXT.md`). Any caller — a test, a CLI
//!    smoke run, a future settings override — that wants a deterministic,
//!    zero-permission-prompt image gets one by pointing this env var at a
//!    PNG on disk.
//! 2. **Live capture** via macOS's own `/usr/sbin/screencapture` binary,
//!    invoked to a temp file and read back. Deliberately *not* a
//!    ScreenCaptureKit/CGWindowListCreateImage crate dependency and not a
//!    Swift bridge: `screencapture` is already present on every Mac Astro
//!    runs on, needs no new dependency, and — critically — does not depend
//!    on `cua-driver` being installed or `cua_driver_enabled` being true
//!    (which defaults to `false`, see `settings.rs`). Screen context must be
//!    obtainable whether or not the agent runtime is turned on; making it
//!    depend on `cua-driver`'s own `screenshot` MCP tool would silently break
//!    for the (default) majority of installs where that runtime is off.
//!
//! Neither route is invoked automatically by anything in this module — it is
//! a plain function, called by whatever wants a screenshot. Calling
//! `capture_screen_png` with no fixture env var set WILL invoke
//! `screencapture` and WILL prompt macOS for Screen Recording permission the
//! first time a process does so; per this task's boundaries, nothing in this
//! codebase calls that path yet.

use anyhow::{anyhow, Context, Result};
use std::path::PathBuf;
use std::process::Command;

/// When set, `capture_screen_png` reads this file instead of invoking
/// `screencapture`. This is the whole reason the wire is testable with ZERO
/// TCC: no permission dialog is possible when the bytes come off disk.
pub const FIXTURE_PNG_ENV: &str = "HANDY_SCREEN_CONTEXT_FIXTURE_PNG";

/// Returns a screenshot as PNG bytes.
///
/// Checks [`FIXTURE_PNG_ENV`] first (see module docs for why that is not a
/// second-class path). Falls back to live capture via `screencapture` only
/// when the env var is unset — a set-but-unreadable fixture path is a hard
/// error, not a silent fall-through to live capture, since a caller who set
/// the env var deliberately wants the fixture, not a surprise TCC prompt.
pub fn capture_screen_png() -> Result<Vec<u8>> {
    if let Ok(fixture_path) = std::env::var(FIXTURE_PNG_ENV) {
        return std::fs::read(&fixture_path).with_context(|| {
            format!(
                "{} is set to {:?} but that file could not be read",
                FIXTURE_PNG_ENV, fixture_path
            )
        });
    }
    capture_screen_png_live()
}

/// Live capture via the system `screencapture` binary: `-x` (no sound, no UI
/// interaction — capture the whole main display immediately) `-t png`
/// (format) to a temp file, then read the bytes back and delete it.
///
/// This is the call that requires Screen Recording permission. macOS handles
/// the TCC prompt/denial itself — a denial surfaces here as `screencapture`
/// exiting non-zero (or occasionally writing an empty/missing file), which we
/// turn into a plain error rather than a panic.
fn capture_screen_png_live() -> Result<Vec<u8>> {
    let tmp_path = temp_png_path();
    let status = Command::new("/usr/sbin/screencapture")
        .arg("-x") // no sound, don't wait for a UI interaction
        .arg("-t")
        .arg("png")
        .arg(&tmp_path)
        .status()
        .context("Failed to run /usr/sbin/screencapture")?;

    if !status.success() {
        return Err(anyhow!(
            "screencapture exited with {} — this usually means Astro has not \
             been granted Screen Recording permission (System Settings → \
             Privacy & Security → Screen Recording)",
            status
        ));
    }

    let bytes = std::fs::read(&tmp_path).with_context(|| {
        format!(
            "screencapture reported success but {:?} could not be read back",
            tmp_path
        )
    })?;
    let _ = std::fs::remove_file(&tmp_path);

    if bytes.is_empty() {
        return Err(anyhow!(
            "screencapture wrote an empty file — likely a denied or not-yet-granted \
             Screen Recording permission"
        ));
    }
    Ok(bytes)
}

fn temp_png_path() -> PathBuf {
    std::env::temp_dir().join(format!("astro_screen_capture_{}.png", uuid::Uuid::new_v4()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    // `capture_screen_png` reads a process-wide env var, so tests touching it
    // must not run concurrently with each other (they may run concurrently
    // with unrelated tests, which is fine).
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn fixture_env_var_is_read_with_zero_tcc() {
        let _guard = ENV_LOCK.lock().unwrap();
        let dir = std::env::temp_dir();
        let fixture_path = dir.join(format!(
            "astro_screen_capture_test_{}.png",
            uuid::Uuid::new_v4()
        ));
        // Not a real PNG — capture_screen_png does no decoding, it only moves
        // bytes, so any content proves the fixture route works.
        let fake_png_bytes = b"\x89PNG\r\n\x1a\nnot-a-real-png-but-thats-fine";
        std::fs::write(&fixture_path, fake_png_bytes).unwrap();

        std::env::set_var(FIXTURE_PNG_ENV, &fixture_path);
        let result = capture_screen_png();
        std::env::remove_var(FIXTURE_PNG_ENV);
        let _ = std::fs::remove_file(&fixture_path);

        assert_eq!(result.unwrap(), fake_png_bytes.to_vec());
    }

    #[test]
    fn fixture_env_var_set_to_missing_file_is_a_hard_error() {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::set_var(FIXTURE_PNG_ENV, "/nonexistent/path/does-not-exist.png");
        let result = capture_screen_png();
        std::env::remove_var(FIXTURE_PNG_ENV);

        assert!(
            result.is_err(),
            "a deliberately-set but unreadable fixture path must error, not silently fall \
             back to live capture"
        );
    }
}
