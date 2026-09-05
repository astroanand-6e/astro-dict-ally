//! FFI bridge to `src-tauri/swift/native_screen_capture.swift` (T-059) —
//! ScreenCaptureKit screenshot + free structured window/app context, plus a
//! best-effort `AXUIElement` tree of the frontmost app. Mirrors
//! `apple_intelligence.rs`'s role for `apple_intelligence.swift` exactly:
//! this is the thin, unsafe FFI layer; `managers::screen_capture` is the
//! safe caller that decides when to use it (see that module's doc comment
//! for the fixture -> native -> shell-out priority order).
//!
//! PERMISSIONS: nothing in this file, nor in the Swift it calls, ever
//! requests or triggers a Screen Recording or Accessibility TCC prompt —
//! both are checked with preflight-only APIs on the Swift side
//! (`CGPreflightScreenCaptureAccess`, `AXIsProcessTrusted`). A missing grant
//! comes back here as `NativeCaptureError::PermissionDenied`, never a panic,
//! never a silently empty image.

use std::ffi::{c_char, c_int, c_long, CStr};

/// Mirrors `NativeScreenCaptureResponse` in
/// `swift/native_screen_capture_bridge.h` field-for-field.
#[repr(C)]
struct NativeScreenCaptureResponse {
    png_data: *mut u8,
    png_len: c_long,
    shareable_content_json: *mut c_char,
    ax_tree_json: *mut c_char,
    screen_permission_granted: c_int,
    accessibility_permission_granted: c_int,
    success: c_int,
    error_code: c_int,
    error_message: *mut c_char,
}

extern "C" {
    fn native_screen_capture_available() -> c_int;
    fn native_capture_screen(
        max_ax_depth: c_int,
        max_ax_elements: c_int,
        max_children_per_node: c_int,
        ax_deadline_ms: c_int,
    ) -> *mut NativeScreenCaptureResponse;
    fn free_native_screen_capture_response(response: *mut NativeScreenCaptureResponse);
}

/// Bounds on the `AXUIElement` walk — the same four axes
/// `docs/PEEKABOO-PERCEPTION.md` §2 documents (depth / total element count /
/// per-node fan-out / wall-clock deadline). Mirrors `AXTraversalBudget` in
/// `native_screen_capture.swift`.
#[derive(Debug, Clone, Copy)]
pub struct AxTraversalBudget {
    pub max_depth: i32,
    pub max_elements: i32,
    pub max_children_per_node: i32,
    pub deadline_ms: i32,
}

impl Default for AxTraversalBudget {
    /// Conservative defaults, chosen to bound the walk without a specific
    /// caller's needs in mind yet — nothing here has been tuned against a
    /// real AX tree (that requires the Accessibility TCC grant this task
    /// cannot trigger). Deliberately in the same ballpark as Peekaboo's
    /// documented technique (bounded on all four axes, none unlimited).
    fn default() -> Self {
        Self {
            max_depth: 20,
            max_elements: 500,
            max_children_per_node: 50,
            deadline_ms: 2000,
        }
    }
}

/// A successful native capture: the screenshot plus whatever structured
/// context came back with it.
#[derive(Debug, Clone)]
pub struct NativeCaptureResult {
    /// Raw PNG bytes — same shape `capture_screen_png` in
    /// `managers::screen_capture` already returns from the shell-out path.
    pub png: Vec<u8>,
    /// Raw JSON string: `{"windows": [...], "applications": [...]}` from
    /// `SCShareableContent` — every on-screen window and running
    /// application, with title/bounds/owning pid. This is the free
    /// structured context the `screencapture` shell-out could never
    /// provide; left as an opaque JSON string here (not parsed into a Rust
    /// struct) because no caller consumes it yet — see
    /// `docs/SCREEN-CONTEXT.md`'s native-path section for why that's
    /// deliberate, same reasoning as `vlm_client.rs` not yet being wired
    /// into `lib.rs`.
    pub shareable_content_json: String,
    /// Raw JSON string: `{"target_pid": ..., "root": {...}, "truncation":
    /// {...}?}` — `None` when Accessibility permission was not granted.
    /// This does NOT indicate a failed capture; the screenshot above still
    /// succeeded independently (see `accessibility_permission_granted`).
    pub ax_tree_json: Option<String>,
    pub accessibility_permission_granted: bool,
}

/// Why a native capture attempt did not produce a result. The caller
/// (`managers::screen_capture`) uses this to decide whether to fall back to
/// the `screencapture` shell-out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeCaptureError {
    /// Screen Recording has not been granted. Checked via
    /// `CGPreflightScreenCaptureAccess` only — this is never the result of
    /// this code requesting or prompting for the permission.
    PermissionDenied(String),
    /// The active macOS version predates `SCScreenshotManager.captureImage`
    /// (macOS 14), or this build was linked against the stub (no
    /// ScreenCaptureKit SDK at build time / `HANDY_FORCE_AI_STUB=1`).
    Unavailable(String),
    /// Any other capture failure (e.g. `SCShareableContent` reported no
    /// displays, or the async capture itself threw).
    Other(String),
}

impl std::fmt::Display for NativeCaptureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NativeCaptureError::PermissionDenied(msg) => write!(f, "{msg}"),
            NativeCaptureError::Unavailable(msg) => write!(f, "{msg}"),
            NativeCaptureError::Other(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for NativeCaptureError {}

/// Pure version/capability check — does NOT touch Screen Recording or
/// Accessibility TCC state in any way (see `native_screen_capture_available`
/// in the Swift bridge). Callers should check this before calling
/// `capture_screen_native` if they want to skip straight to a fallback on an
/// unsupported system, though `capture_screen_native` also degrades cleanly
/// on its own.
pub fn native_capture_available() -> bool {
    unsafe { native_screen_capture_available() == 1 }
}

/// Captures a screenshot via ScreenCaptureKit, plus (best-effort) the
/// frontmost app's Accessibility element tree, bounded by `budget`.
///
/// Never requests or triggers a TCC prompt: a missing Screen Recording grant
/// comes back as `NativeCaptureError::PermissionDenied` before any
/// ScreenCaptureKit API is touched. A missing Accessibility grant does not
/// fail the call — it degrades `ax_tree_json` to `None` while the screenshot
/// still succeeds, since the two permissions are independent.
pub fn capture_screen_native(
    budget: AxTraversalBudget,
) -> Result<NativeCaptureResult, NativeCaptureError> {
    if !native_capture_available() {
        return Err(NativeCaptureError::Unavailable(
            "Native screen capture is unavailable on this build/OS (requires macOS 14+ and a \
             ScreenCaptureKit-capable build; falling back to the screencapture shell-out)."
                .to_string(),
        ));
    }

    let response_ptr = unsafe {
        native_capture_screen(
            budget.max_depth,
            budget.max_elements,
            budget.max_children_per_node,
            budget.deadline_ms,
        )
    };

    if response_ptr.is_null() {
        return Err(NativeCaptureError::Other(
            "Null response from native screen capture bridge".to_string(),
        ));
    }

    let response = unsafe { &*response_ptr };
    let result = extract_result(response);

    unsafe { free_native_screen_capture_response(response_ptr) };

    result
}

fn extract_result(
    response: &NativeScreenCaptureResponse,
) -> Result<NativeCaptureResult, NativeCaptureError> {
    if response.success != 1 {
        let message = c_str_to_string(response.error_message)
            .unwrap_or_else(|| "Unknown native screen capture failure".to_string());
        return Err(match response.error_code {
            1 => NativeCaptureError::PermissionDenied(message),
            2 => NativeCaptureError::Unavailable(message),
            _ => NativeCaptureError::Other(message),
        });
    }

    if response.png_data.is_null() || response.png_len <= 0 {
        return Err(NativeCaptureError::Other(
            "Native screen capture reported success but returned no image bytes".to_string(),
        ));
    }
    let png = unsafe { std::slice::from_raw_parts(response.png_data, response.png_len as usize) }
        .to_vec();

    let shareable_content_json = c_str_to_string(response.shareable_content_json)
        .unwrap_or_else(|| "{\"windows\":[],\"applications\":[]}".to_string());
    let ax_tree_json = c_str_to_string(response.ax_tree_json);

    Ok(NativeCaptureResult {
        png,
        shareable_content_json,
        ax_tree_json,
        accessibility_permission_granted: response.accessibility_permission_granted == 1,
    })
}

fn c_str_to_string(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    Some(
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The stub (linked whenever `HANDY_FORCE_AI_STUB=1`, which is what this
    /// dev machine's `cargo check`/`cargo test` recipe requires per
    /// `AGENTS.md`) always reports unavailable — proving that side of the
    /// contract needs no TCC, no live ScreenCaptureKit, and no real build.
    /// When linked against the real Swift file on a capable SDK this simply
    /// documents behavior (may be true or false depending on the running
    /// macOS version) rather than asserting a specific value.
    #[test]
    fn availability_check_does_not_panic() {
        let _ = native_capture_available();
    }

    /// Whether this is the real or stub bridge, calling into it must return
    /// a typed `Result`, never panic and never block indefinitely (the
    /// stub returns immediately; the real bridge's semaphore-guarded async
    /// call is bounded by ScreenCaptureKit's own timeouts).
    #[test]
    fn capture_returns_typed_result_not_panic() {
        let result = capture_screen_native(AxTraversalBudget::default());
        match result {
            Ok(captured) => {
                assert!(!captured.png.is_empty());
            }
            Err(NativeCaptureError::Unavailable(_)) => {
                // Expected in this dev environment: stub bridge (no SDK /
                // HANDY_FORCE_AI_STUB=1) or a pre-macOS-14 host.
            }
            Err(NativeCaptureError::PermissionDenied(_)) => {
                // Expected if Screen Recording has not been granted — exactly
                // the "detect and report, never crash" contract this task
                // requires.
            }
            Err(NativeCaptureError::Other(msg)) => {
                panic!("unexpected native capture failure: {msg}");
            }
        }
    }
}
