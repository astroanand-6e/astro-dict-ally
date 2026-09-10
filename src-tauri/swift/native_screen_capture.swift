import AppKit
import ApplicationServices
import CoreGraphics
import Foundation
import ImageIO
import ScreenCaptureKit
import UniformTypeIdentifiers

// MARK: - Native screen + accessibility capture (T-059)
//
// This file replaces the `/usr/sbin/screencapture` shell-out
// (`src-tauri/src/managers/screen_capture.rs`) with two native Apple APIs:
//
// 1. **ScreenCaptureKit** (`SCShareableContent` + `SCScreenshotManager`) for
//    the screenshot itself. Beyond pixels, `SCShareableContent` enumerates
//    every on-screen window and running application with titles, bounds and
//    owning pid — free structured context a shell-out to `screencapture`
//    cannot provide, returned here as `shareable_content_json`.
// 2. **`AXUIElement`** for the frontmost app's accessibility element tree,
//    walked under a four-axis `AXTraversalBudget` (depth / total-element
//    count / per-node fan-out / wall-clock deadline) with cycle detection —
//    the technique documented in `docs/PEEKABOO-PERCEPTION.md` §2, reused
//    here (Peekaboo's implementation is Swift/AXKit and MIT-licensed but the
//    license only covers copying source, and Peekaboo's is Swift while ours
//    needed C-ABI `@_cdecl` entry points anyway — the walk below is a fresh
//    implementation of the same idea, not a port of Peekaboo's file).
//
// Compiled via the same swiftc-through-cargo-build-script seam as
// `apple_intelligence.swift` (see `build.rs`), with `native_screen_capture_stub.swift`
// standing in whenever the real file can't build (older Xcode/SDK) — never
// `xcodebuild`, which would invalidate the human's Screen Recording/Accessibility
// TCC grants.
//
// PERMISSIONS: this file NEVER requests a TCC grant. Screen Recording is
// checked with `CGPreflightScreenCaptureAccess()` (preflight, not
// `CGRequestScreenCaptureAccess()`) and Accessibility with
// `AXIsProcessTrusted()` (also preflight-only — there is no "request" call
// for Accessibility; the user grants it via System Settings). When either is
// absent this returns a typed "permission not granted" field, never a crash
// and never a silently empty frame. `native_capture_screen` is gated on
// `@available(macOS 14.0, *)` because `SCScreenshotManager.captureImage` was
// introduced in macOS 14 — `native_screen_capture_available()` is a pure
// version check callers must consult first (see the Rust side,
// `screen_capture.rs`) so an older system (e.g. a pre-Sequoia install) gets a
// clean "unavailable" degrade to the `screencapture` shell-out rather than a
// crash from calling an unresolvable symbol.

// MARK: - AX traversal budget (ports docs/PEEKABOO-PERCEPTION.md §2)

private struct AXTraversalBudget {
    let maxDepth: Int
    let maxElementCount: Int
    let maxChildrenPerNode: Int
    let deadline: Date
}

private struct TruncationFlags {
    var maxDepthReached = false
    var maxElementCountReached = false
    var maxChildrenPerNodeReached = false
    var deadlineReached = false
    var incompleteAccessibilityRead = false

    var isEmpty: Bool {
        !maxDepthReached && !maxElementCountReached && !maxChildrenPerNodeReached
            && !deadlineReached && !incompleteAccessibilityRead
    }
}

private final class AXWalkState {
    var elementCount = 0
    var visited = Set<AXUIElement>()
    var truncation = TruncationFlags()
}

private func axStringAttr(_ element: AXUIElement, _ attribute: String) -> String? {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, attribute as CFString, &value) == .success else {
        return nil
    }
    return value as? String
}

private func axFrame(_ element: AXUIElement) -> CGRect? {
    var posRef: CFTypeRef?
    var sizeRef: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, kAXPositionAttribute as CFString, &posRef) == .success,
        AXUIElementCopyAttributeValue(element, kAXSizeAttribute as CFString, &sizeRef) == .success,
        let posValue = posRef, CFGetTypeID(posValue) == AXValueGetTypeID(),
        let sizeValue = sizeRef, CFGetTypeID(sizeValue) == AXValueGetTypeID()
    else {
        return nil
    }
    var point = CGPoint.zero
    var size = CGSize.zero
    guard AXValueGetValue(posValue as! AXValue, .cgPoint, &point),
        AXValueGetValue(sizeValue as! AXValue, .cgSize, &size)
    else {
        return nil
    }
    return CGRect(origin: point, size: size)
}

/// `nil` distinguishes "this node's children could not be read at all" (a
/// failed AX call — see `incompleteAccessibilityRead` below) from "this node
/// legitimately has zero children" (an empty array).
private func axChildren(_ element: AXUIElement) -> [AXUIElement]? {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, kAXChildrenAttribute as CFString, &value) == .success
    else {
        return nil
    }
    return (value as? [AXUIElement]) ?? []
}

/// Recursive AX walk bounded on four independent axes, mirroring
/// `AXTreeCollector.processElement` per `docs/PEEKABOO-PERCEPTION.md` §2:
/// depth cap, total-element-count cap, per-node fan-out cap, and a
/// wall-clock deadline, plus cycle detection via `state.visited`. Every trip
/// sets the corresponding `TruncationFlags` bit so the caller is told when
/// and how the tree was cut, rather than silently trusting a partial result.
private func walkAX(
    _ element: AXUIElement, depth: Int, budget: AXTraversalBudget, state: AXWalkState
) -> [String: Any] {
    var node: [String: Any] = [:]
    node["role"] = axStringAttr(element, kAXRoleAttribute as String) ?? "unknown"
    if let title = axStringAttr(element, kAXTitleAttribute as String) { node["title"] = title }
    if let value = axStringAttr(element, kAXValueAttribute as String) { node["value"] = value }
    if let frame = axFrame(element) {
        node["x"] = frame.origin.x
        node["y"] = frame.origin.y
        node["width"] = frame.size.width
        node["height"] = frame.size.height
    }

    guard state.elementCount < budget.maxElementCount else {
        state.truncation.maxElementCountReached = true
        return node
    }
    guard Date() < budget.deadline else {
        state.truncation.deadlineReached = true
        return node
    }
    guard depth < budget.maxDepth else {
        state.truncation.maxDepthReached = true
        return node
    }
    // AX trees can legitimately contain reference cycles (e.g. menu-bar
    // extras cross-linking to their owning app) — `visited` catches what
    // depth/count alone would not.
    guard state.visited.insert(element).inserted else {
        return node
    }
    state.elementCount += 1

    guard let allChildren = axChildren(element) else {
        // A failed read on this specific container: keep the node itself
        // (already built above) and just omit its subtree, rather than
        // dropping the whole branch.
        state.truncation.incompleteAccessibilityRead = true
        return node
    }

    let clippedChildren: [AXUIElement]
    if allChildren.count > budget.maxChildrenPerNode {
        state.truncation.maxChildrenPerNodeReached = true
        clippedChildren = Array(allChildren.prefix(budget.maxChildrenPerNode))
    } else {
        clippedChildren = allChildren
    }

    if !clippedChildren.isEmpty {
        node["children"] = clippedChildren.map {
            walkAX($0, depth: depth + 1, budget: budget, state: state)
        }
    }
    return node
}

// MARK: - C bridge plumbing

private func duplicateCString(_ text: String) -> UnsafeMutablePointer<CChar>? {
    text.withCString { strdup($0) }
}

private func cgImageToPNG(_ image: CGImage) -> Data? {
    let data = NSMutableData()
    guard let dest = CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil)
    else {
        return nil
    }
    CGImageDestinationAddImage(dest, image, nil)
    guard CGImageDestinationFinalize(dest) else { return nil }
    return data as Data
}

private func makeErrorResponse(
    code: Int32, message: String, screenGranted: Bool, axGranted: Bool
) -> UnsafeMutablePointer<NativeScreenCaptureResponse> {
    let ptr = UnsafeMutablePointer<NativeScreenCaptureResponse>.allocate(capacity: 1)
    ptr.initialize(
        to: NativeScreenCaptureResponse(
            png_data: nil, png_len: 0,
            shareable_content_json: nil, ax_tree_json: nil,
            screen_permission_granted: screenGranted ? 1 : 0,
            accessibility_permission_granted: axGranted ? 1 : 0,
            success: 0, error_code: code,
            error_message: duplicateCString(message)
        ))
    return ptr
}

/// Pure version check — never touches Screen Recording or Accessibility TCC
/// state. Rust MUST call this before `native_capture_screen`; calling the
/// capture entry point on macOS < 14 references a symbol
/// (`SCScreenshotManager.captureImage`) that does not exist there.
@_cdecl("native_screen_capture_available")
public func nativeScreenCaptureAvailable() -> Int32 {
    guard #available(macOS 14.0, *) else { return 0 }
    return 1
}

@available(macOS 14.0, *)
@_cdecl("native_capture_screen")
public func nativeCaptureScreen(
    maxAxDepth: Int32, maxAxElements: Int32, maxChildrenPerNode: Int32, axDeadlineMs: Int32
) -> UnsafeMutablePointer<NativeScreenCaptureResponse> {
    // Both checks below are preflight-only (`CGPreflightScreenCaptureAccess`,
    // `AXIsProcessTrusted`) — NEITHER can trigger a TCC prompt. The
    // corresponding *request* APIs (`CGRequestScreenCaptureAccess`, and there
    // is no programmatic "request" for Accessibility at all — only System
    // Settings) are never called anywhere in this file.
    let axGranted = AXIsProcessTrusted()
    let screenGranted = CGPreflightScreenCaptureAccess()
    guard screenGranted else {
        return makeErrorResponse(
            code: 1,
            message:
                "Screen Recording permission has not been granted (System Settings -> Privacy & Security -> Screen Recording).",
            screenGranted: false, axGranted: axGranted)
    }

    // SCShareableContent/SCScreenshotManager are async APIs; `@_cdecl` entry
    // points must be synchronous for the Rust FFI caller, so bridge with a
    // semaphore — the same pattern `apple_intelligence.swift`'s
    // `process_text_with_system_prompt_apple` already uses for its own
    // async `LanguageModelSession.respond` call.
    final class ResultBox: @unchecked Sendable {
        var pngData: Data?
        var shareableJson: String?
        var errorMessage: String?
    }
    let box = ResultBox()
    let semaphore = DispatchSemaphore(value: 0)

    Task.detached(priority: .userInitiated) {
        defer { semaphore.signal() }
        do {
            let content = try await SCShareableContent.excludingDesktopWindows(
                false, onScreenWindowsOnly: true)
            guard let display = content.displays.first else {
                box.errorMessage = "No displays reported by SCShareableContent."
                return
            }
            let filter = SCContentFilter(
                display: display, excludingApplications: [], exceptingWindows: [])
            let config = SCStreamConfiguration()
            config.width = display.width
            config.height = display.height
            config.showsCursor = false

            let image = try await SCScreenshotManager.captureImage(
                contentFilter: filter, configuration: config)
            box.pngData = cgImageToPNG(image)

            // Free structured context, beyond pixels: every on-screen window
            // and running application, with title/bounds/owning pid. This is
            // the concrete thing the shell-out to `screencapture` could never
            // give us.
            var windowsJson: [[String: Any]] = []
            for window in content.windows {
                var w: [String: Any] = [:]
                w["window_id"] = window.windowID
                w["title"] = window.title ?? ""
                w["is_on_screen"] = window.isOnScreen
                w["layer"] = window.windowLayer
                w["x"] = window.frame.origin.x
                w["y"] = window.frame.origin.y
                w["width"] = window.frame.size.width
                w["height"] = window.frame.size.height
                if let app = window.owningApplication {
                    w["owner_pid"] = app.processID
                    w["owner_name"] = app.applicationName
                    w["owner_bundle_id"] = app.bundleIdentifier
                }
                windowsJson.append(w)
            }
            var appsJson: [[String: Any]] = []
            for app in content.applications {
                appsJson.append([
                    "pid": app.processID,
                    "name": app.applicationName,
                    "bundle_id": app.bundleIdentifier,
                ])
            }
            let payload: [String: Any] = ["windows": windowsJson, "applications": appsJson]
            if let data = try? JSONSerialization.data(withJSONObject: payload),
                let str = String(data: data, encoding: .utf8)
            {
                box.shareableJson = str
            }
        } catch {
            box.errorMessage = "ScreenCaptureKit capture failed: \(error.localizedDescription)"
        }
    }
    semaphore.wait()

    guard box.errorMessage == nil, let pngData = box.pngData else {
        return makeErrorResponse(
            code: 3, message: box.errorMessage ?? "Unknown ScreenCaptureKit failure",
            screenGranted: true, axGranted: axGranted)
    }

    // Accessibility tree: an INDEPENDENT permission domain from Screen
    // Recording. A missing AX grant degrades this to `ax_tree_json: nil`
    // (with `accessibility_permission_granted == 0` reported honestly) — it
    // does not fail the whole capture, since the screenshot above already
    // succeeded on its own permission.
    var axTreeJson: String? = nil
    if axGranted {
        if let pid = NSWorkspace.shared.frontmostApplication?.processIdentifier {
            let appElement = AXUIElementCreateApplication(pid)
            let budget = AXTraversalBudget(
                maxDepth: max(1, Int(maxAxDepth)),
                maxElementCount: max(1, Int(maxAxElements)),
                maxChildrenPerNode: max(1, Int(maxChildrenPerNode)),
                deadline: Date().addingTimeInterval(Double(max(1, axDeadlineMs)) / 1000.0)
            )
            let state = AXWalkState()
            let tree = walkAX(appElement, depth: 0, budget: budget, state: state)
            var payload: [String: Any] = ["target_pid": pid, "root": tree]
            if !state.truncation.isEmpty {
                payload["truncation"] = [
                    "max_depth_reached": state.truncation.maxDepthReached,
                    "max_element_count_reached": state.truncation.maxElementCountReached,
                    "max_children_per_node_reached": state.truncation.maxChildrenPerNodeReached,
                    "deadline_reached": state.truncation.deadlineReached,
                    "incomplete_accessibility_read": state.truncation.incompleteAccessibilityRead,
                ]
            }
            if let data = try? JSONSerialization.data(withJSONObject: payload),
                let str = String(data: data, encoding: .utf8)
            {
                axTreeJson = str
            }
        }
    }

    let ptr = UnsafeMutablePointer<NativeScreenCaptureResponse>.allocate(capacity: 1)
    let count = pngData.count
    let buffer = UnsafeMutablePointer<UInt8>.allocate(capacity: count)
    pngData.copyBytes(to: buffer, count: count)
    ptr.initialize(
        to: NativeScreenCaptureResponse(
            png_data: buffer, png_len: count,
            shareable_content_json: box.shareableJson.flatMap(duplicateCString),
            ax_tree_json: axTreeJson.flatMap(duplicateCString),
            screen_permission_granted: 1,
            accessibility_permission_granted: axGranted ? 1 : 0,
            success: 1, error_code: 0, error_message: nil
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
    guard let frontApp = NSWorkspace.shared.frontmostApplication else {
        return 0
    }
    let pid = frontApp.processIdentifier
    let appName = frontApp.localizedName ?? ""

    // First try AXUIElement focused window for precise user focus
    let appElement = AXUIElementCreateApplication(pid)
    var focusedWindowRef: CFTypeRef?
    if AXUIElementCopyAttributeValue(appElement, kAXFocusedWindowAttribute as CFString, &focusedWindowRef) == .success,
       let win = focusedWindowRef, CFGetTypeID(win) == AXUIElementGetTypeID() {
        let winElement = win as! AXUIElement
        var titleRef: CFTypeRef?
        var title = ""
        if AXUIElementCopyAttributeValue(winElement, kAXTitleAttribute as CFString, &titleRef) == .success,
           let t = titleRef as? String {
            title = t
        }
        if let frame = axFrame(winElement) {
            outX.pointee = Double(frame.origin.x)
            outY.pointee = Double(frame.origin.y)
            outW.pointee = Double(frame.size.width)
            outH.pointee = Double(frame.size.height)
            outTitle.pointee = duplicateCString(title)
            outAppName.pointee = duplicateCString(appName)
            return 1
        }
    }

    // Fallback: CGWindowListCopyWindowInfo
    guard let windowList = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] else {
        return 0
    }
    for w in windowList {
        let ownerPID = w[kCGWindowOwnerPID as String] as? pid_t ?? 0
        let layer = w[kCGWindowLayer as String] as? Int ?? -1
        if ownerPID == pid && layer == 0 {
            if let bounds = w[kCGWindowBounds as String] as? [String: Any],
               let x = bounds["X"] as? Double,
               let y = bounds["Y"] as? Double,
               let width = bounds["Width"] as? Double,
               let height = bounds["Height"] as? Double {
                let winName = (w[kCGWindowName as String] as? String) ?? ""
                outX.pointee = x
                outY.pointee = y
                outW.pointee = width
                outH.pointee = height
                outTitle.pointee = duplicateCString(winName)
                outAppName.pointee = duplicateCString(appName)
                return 1
            }
        }
    }

    return 0
}

@_cdecl("free_c_string")
public func freeCString(_ str: UnsafeMutablePointer<CChar>?) {
    if let str = str { free(str) }
}
