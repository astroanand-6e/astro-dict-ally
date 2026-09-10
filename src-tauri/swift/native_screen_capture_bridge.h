#ifndef native_screen_capture_bridge_h
#define native_screen_capture_bridge_h

// C-compatible declarations for the ScreenCaptureKit + Accessibility bridge.
// See `native_screen_capture.swift` (real) / `native_screen_capture_stub.swift`
// (stub) and `docs/SCREEN-CONTEXT.md` §5 for the contract this implements.

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    // Raw PNG bytes of the captured screenshot. NULL when `success == 0`.
    unsigned char* png_data;
    long png_len;
    // JSON: `{"windows": [...], "applications": [...]}` from SCShareableContent
    // — free structured context (titles, bounds, owning pid) alongside the
    // pixels. NULL when `success == 0`.
    char* shareable_content_json;
    // JSON: `{"target_pid": <pid>, "root": {...}, "truncation": {...}?}` — the
    // AXUIElement tree of the frontmost app, walked under an AXTraversalBudget
    // (see native_screen_capture.swift). NULL when Accessibility permission is
    // not granted (accessibility_permission_granted == 0) — this does NOT fail
    // the whole capture; the screenshot above can still succeed independently.
    char* ax_tree_json;
    // 1 if Screen Recording permission was already granted (checked via
    // CGPreflightScreenCaptureAccess — never requested/prompted from here).
    int screen_permission_granted;
    // 1 if Accessibility permission was already granted (checked via
    // AXIsProcessTrusted — never requested/prompted from here).
    int accessibility_permission_granted;
    // 1 if the screenshot capture succeeded. The AX tree is best-effort and
    // does not affect this flag (see ax_tree_json above).
    int success;
    // 0 = none (success), 1 = permission_denied (Screen Recording not
    // granted), 2 = unavailable (macOS version too old for ScreenCaptureKit's
    // captureImage, i.e. < 14.0), 3 = other capture failure.
    int error_code;
    // Non-NULL when success == 0.
    char* error_message;
} NativeScreenCaptureResponse;

// Pure version/availability check — does not touch TCC in any way. Callers
// MUST check this before calling native_capture_screen on macOS < 14.
int native_screen_capture_available(void);

// Captures a screenshot via ScreenCaptureKit plus (best-effort) an
// Accessibility element tree of the frontmost app. NEVER requests or
// triggers a TCC permission prompt: both Screen Recording and Accessibility
// are checked with preflight-only APIs, and a missing grant is reported via
// the typed fields above, never via a crash or a silent empty frame.
NativeScreenCaptureResponse* native_capture_screen(
    int max_ax_depth, int max_ax_elements, int max_children_per_node, int ax_deadline_ms);

// Free memory allocated by native_capture_screen's response.
void free_native_screen_capture_response(NativeScreenCaptureResponse* response);

// Query frontmost window bounds and title (e.g. for windowless avatar tracking)
int get_frontmost_window_bounds(
    double* out_x, double* out_y, double* out_w, double* out_h,
    char** out_title, char** out_app_name);

void free_c_string(char* str);

#ifdef __cplusplus
}
#endif

#endif /* native_screen_capture_bridge_h */
