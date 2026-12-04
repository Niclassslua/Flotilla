import AppKit
import ApplicationServices
import CoreGraphics
import Foundation

@MainActor
func capture() async throws {
    let args = CommandLine.arguments
    guard args.count == 6 else {
        throw GalleryError("Usage: rune-gallery-mac.swift APP FIXTURE SUPPORT SCREENSHOT BOUNDS")
    }
    let configuration = NSWorkspace.OpenConfiguration()
    configuration.createsNewApplicationInstance = true
    configuration.environment = ["FLOTILLA_DEMO_DATA": args[2], "FLOTILLA_SUPPORT_DIR": args[3]]
    let application = try await NSWorkspace.shared.openApplication(
        at: URL(fileURLWithPath: args[1]),
        configuration: configuration
    )
    defer { application.terminate() }
    let pid = application.processIdentifier
    let app = AXUIElementCreateApplication(pid)

    func windows() -> [[String: Any]] {
        (CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
            as? [[String: Any]] ?? []).filter {
            ($0[kCGWindowOwnerPID as String] as? Int32) == pid && ($0[kCGWindowLayer as String] as? Int) == 0
        }
    }

    var visibleWindows = windows()
    for _ in 0..<60 where visibleWindows.isEmpty {
        if application.isTerminated { throw GalleryError("Flotilla exited before opening a window") }
        try await Task.sleep(for: .milliseconds(250))
        visibleWindows = windows()
    }
    try await Task.sleep(for: .milliseconds(750))
    if AXIsProcessTrusted(),
       let frontWindow = (attribute(app, kAXWindowsAttribute) as? [AXUIElement])?.first {
        var requested = CGSize(width: 1280, height: 820)
        if let size = AXValueCreate(.cgSize, &requested) {
            AXUIElementSetAttributeValue(frontWindow, kAXSizeAttribute as CFString, size)
            try await Task.sleep(for: .milliseconds(500))
        }
    }

    guard let info = windows().max(by: { windowArea($0) < windowArea($1) }),
          let id = info[kCGWindowNumber as String] as? Int,
          let frame = info[kCGWindowBounds as String] as? [String: Double],
          let x = frame["X"], let y = frame["Y"]
    else { throw GalleryError("Flotilla window did not appear") }
    if frame["Width"] != 1280 || frame["Height"] != 820 {
        FileHandle.standardError.write(Data("Mac window measured \(frame["Width"] ?? 0)×\(frame["Height"] ?? 0) points\n".utf8))
    }

    let screenshot = Process()
    screenshot.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
    screenshot.arguments = ["-x", "-o", "-l", String(id), args[4]]
    try screenshot.run()
    screenshot.waitUntilExit()
    guard screenshot.terminationStatus == 0 else { throw GalleryError("screencapture failed") }

    var bounds: [String: [Double]] = [:]
    if AXIsProcessTrusted() {
        func visit(_ element: AXUIElement) {
            if let key = attribute(element, kAXIdentifierAttribute) as? String,
               let position = attribute(element, kAXPositionAttribute),
               let size = attribute(element, kAXSizeAttribute),
               CFGetTypeID(position) == AXValueGetTypeID(), CFGetTypeID(size) == AXValueGetTypeID() {
                var point = CGPoint.zero
                var extent = CGSize.zero
                if AXValueGetValue(position as! AXValue, .cgPoint, &point),
                   AXValueGetValue(size as! AXValue, .cgSize, &extent) {
                    bounds[key] = [point.x - x, point.y - y, extent.width, extent.height]
                }
            }
            for child in attribute(element, kAXChildrenAttribute) as? [AXUIElement] ?? [] {
                visit(child)
            }
        }
        for window in attribute(app, kAXWindowsAttribute) as? [AXUIElement] ?? [] {
            visit(window)
        }
    } else {
        FileHandle.standardError.write(Data("Accessibility access is required to capture AXID bounds\n".utf8))
    }
    try JSONSerialization.data(withJSONObject: bounds, options: [.prettyPrinted, .sortedKeys])
        .write(to: URL(fileURLWithPath: args[5]))
}

func attribute(_ element: AXUIElement, _ name: String) -> CFTypeRef? {
    var value: CFTypeRef?
    return AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success ? value : nil
}

func windowArea(_ window: [String: Any]) -> Double {
    let rect = window[kCGWindowBounds as String] as? [String: Double] ?? [:]
    return (rect["Width"] ?? 0) * (rect["Height"] ?? 0)
}

struct GalleryError: Error, CustomStringConvertible {
    let description: String
    init(_ description: String) { self.description = description }
}

do {
    try await capture()
} catch {
    FileHandle.standardError.write(Data("\(error)\n".utf8))
    exit(1)
}
