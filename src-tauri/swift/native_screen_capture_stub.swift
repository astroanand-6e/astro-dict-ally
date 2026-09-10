import Foundation

// Stub implementation, selected by build.rs whenever the active toolchain
// can't build native_screen_capture.swift's real ScreenCaptureKit path (e.g.
// a Command-Line-Tools-only toolchain, or HANDY_FORCE_AI_STUB=1) — mirrors
// apple_intelligence_stub.swift's role for the AI bridge exactly, and is
// what keeps `cargo check`/`cargo test --lib` working without a full Xcode
// install. Always reports "unavailable"; Rust's screen_capture.rs falls
// back to the `screencapture` shell-out when this is what's linked in.

@_cdecl("native_screen_capture_available")
public func nativeScreenCaptureAvailable() -> Int32 {
    return 0
}

@_cdecl("native_capture_screen")
public func nativeCaptureScreen(
    maxAxDepth: Int32, maxAxElements: Int32, maxChildrenPerNode: Int32, axDeadlineMs: Int32
) -> UnsafeMutablePointer<NativeScreenCaptureResponse> {
    let ptr = UnsafeMutablePointer<NativeScreenCaptureResponse>.allocate(capacity: 1)
    let msg = "Native screen capture is not available in this build (SDK/toolchain requirement not met)."
    ptr.initialize(
        to: NativeScreenCaptureResponse(
            png_data: nil, png_len: 0,
            shareable_content_json: nil, ax_tree_json: nil,
            screen_permission_granted: 0,
            accessibility_permission_granted: 0,
            success: 0, error_code: 2,
            error_message: strdup(msg)
        ))
    return ptr
}

@_cdecl("free_native_screen_capture_response")
public func freeNativeScreenCaptureResponse(
    _ response: UnsafeMutablePointer<NativeScreenCaptureResponse>?
) {
    guard let response = response else { return }
    if let png = response.pointee.png_data { free(png) }
    if let json = response.pointee.shareable_content_json {
        free(UnsafeMutablePointer(mutating: json))
    }
    if let axJson = response.pointee.ax_tree_json { free(UnsafeMutablePointer(mutating: axJson)) }
    if let err = response.pointee.error_message { free(UnsafeMutablePointer(mutating: err)) }
    response.deallocate()
}

@_cdecl("get_frontmost_window_bounds")
public func getFrontmostWindowBounds(
    outX: UnsafeMutablePointer<Double>,
    outY: UnsafeMutablePointer<Double>,
    outW: UnsafeMutablePointer<Double>,
    outH: UnsafeMutablePointer<Double>,
    outTitle: UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>,
    outAppName: UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>
) -> Int32 {
    return 0
}

@_cdecl("free_c_string")
public func freeCString(_ str: UnsafeMutablePointer<CChar>?) {
    if let str = str { free(str) }
}
