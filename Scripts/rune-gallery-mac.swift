import AppKit
import ApplicationServices
import CoreGraphics
import Foundation
import ImageIO

@MainActor
func capture() async throws {
    let args = CommandLine.arguments
    guard args.count == 6 || args.count == 9 else {
        throw GalleryError("Usage: rune-gallery-mac.swift APP FIXTURE SUPPORT SCREENSHOT BOUNDS [WIDTH HEIGHT SCALE]")
    }
    let wholeWindow = args.count == 9
    let dimensions = wholeWindow ? args[6...8].compactMap { Int($0) } : [1280, 820, 1]
    guard dimensions.count == 3, dimensions.allSatisfy({ (1...16384).contains($0) }) else {
        throw GalleryError("Expected positive logical width, height, and scale")
    }
    let width = dimensions[0], height = dimensions[1], scale = dimensions[2]
    guard !wholeWindow || AXIsProcessTrusted() else {
        throw GalleryError("Accessibility access is required for whole-window capture")
    }
    guard Bundle(path: args[1])?.bundleIdentifier == "com.niclassslua.flotilla.ephemeral" else {
        throw GalleryError("Expected a Flotilla Ephemeral app bundle")
    }
    let configuration = NSWorkspace.OpenConfiguration()
    configuration.createsNewApplicationInstance = true
    var environment = ["FLOTILLA_DEMO_DATA": args[2], "FLOTILLA_SUPPORT_DIR": args[3]]
    if let appearance = ProcessInfo.processInfo.environment["FLOTILLA_FIXTURE_APPEARANCE"] {
        environment["FLOTILLA_FIXTURE_APPEARANCE"] = appearance
    }
    configuration.environment = environment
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
        if wholeWindow, let skip = descendant(frontWindow, id: "Onboarding.SkipButton") {
            guard AXUIElementPerformAction(skip, kAXPressAction as CFString) == .success else {
                throw GalleryError("Unable to dismiss fixture onboarding")
            }
            try await Task.sleep(for: .milliseconds(500))
        }
        var requested = CGSize(width: width, height: height)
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
    if frame["Width"] != Double(width) || frame["Height"] != Double(height) {
        let message = "Mac window measured \(frame["Width"] ?? 0)×\(frame["Height"] ?? 0) points"
        if wholeWindow { throw GalleryError(message) }
        FileHandle.standardError.write(Data((message + "\n").utf8))
    }

    let screenshot = Process()
    screenshot.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
    screenshot.arguments = ["-x", "-o", "-l", String(id), args[4]]
    try screenshot.run()
    screenshot.waitUntilExit()
    guard screenshot.terminationStatus == 0 else { throw GalleryError("screencapture failed") }

    var bounds: [String: [Double]] = [:]
    if wholeWindow {
        let imageURL = URL(fileURLWithPath: args[4])
        guard let source = CGImageSourceCreateWithURL(imageURL as CFURL, nil),
              let info = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let pixelsWide = info[kCGImagePropertyPixelWidth] as? Int,
              let pixelsHigh = info[kCGImagePropertyPixelHeight] as? Int,
              pixelsWide % width == 0, pixelsHigh % height == 0,
              pixelsWide / width == pixelsHigh / height
        else { throw GalleryError("Screenshot dimensions do not match the logical window aspect and scale") }
        let backingScale = pixelsWide / width
        guard backingScale >= scale else {
            throw GalleryError("Requested scale \(scale)× exceeds the captured backing scale \(backingScale)×")
        }
        if backingScale != scale {
            let resize = Process()
            resize.executableURL = URL(fileURLWithPath: "/usr/bin/sips")
            resize.arguments = ["-z", String(height * scale), String(width * scale), args[4]]
            try resize.run()
            resize.waitUntilExit()
            guard resize.terminationStatus == 0 else { throw GalleryError("Screenshot resampling failed") }
        }
        print("\(args[2]) macOS \(width)×\(height) pt, captured at \(backingScale)×, saved at \(scale)×")
        bounds["Gallery.Window"] = [0, 0, Double(width), Double(height)]
    }
    if AXIsProcessTrusted() {
        func record(_ element: AXUIElement, as key: String) {
            if let rect = elementRect(element) {
                bounds[key] = [rect.minX - x, rect.minY - y, rect.width, rect.height]
            }
        }
        func visit(_ element: AXUIElement) {
            if let key = attribute(element, kAXIdentifierAttribute) as? String {
                record(element, as: key)
            }
            if wholeWindow, attribute(element, kAXRoleAttribute) as? String == kAXToolbarRole {
                record(element, as: "Gallery.NativeToolbar")
            }
            for child in attribute(element, kAXChildrenAttribute) as? [AXUIElement] ?? [] {
                visit(child)
            }
        }
        let axWindows = attribute(app, kAXWindowsAttribute) as? [AXUIElement] ?? []
        if wholeWindow {
            guard let window = axWindows.first(where: {
                guard let rect = elementRect($0) else { return false }
                return abs(rect.minX - x) <= 1 && abs(rect.minY - y) <= 1
                    && abs(rect.width - CGFloat(width)) <= 1 && abs(rect.height - CGFloat(height)) <= 1
            }) else {
                throw GalleryError("No AX window matches the captured window frame")
            }
            visit(window)
            guard bounds["Onboarding.Sheet"] == nil else { throw GalleryError("Onboarding obscures the fixture") }
            for (name, key) in [("Close", kAXCloseButtonAttribute), ("Minimize", kAXMinimizeButtonAttribute), ("Zoom", kAXZoomButtonAttribute)] {
                if let button = attribute(window, key), CFGetTypeID(button) == AXUIElementGetTypeID() {
                    record(button as! AXUIElement, as: "Gallery.Native.\(name)")
                }
            }
        } else {
            for window in axWindows { visit(window) }
        }
    } else {
        FileHandle.standardError.write(Data("Accessibility access is required to capture AXID bounds\n".utf8))
    }
    try JSONSerialization.data(withJSONObject: bounds, options: [.prettyPrinted, .sortedKeys])
        .write(to: URL(fileURLWithPath: args[5]))
}

func descendant(_ element: AXUIElement, id: String) -> AXUIElement? {
    if attribute(element, kAXIdentifierAttribute) as? String == id { return element }
    for child in attribute(element, kAXChildrenAttribute) as? [AXUIElement] ?? [] {
        if let match = descendant(child, id: id) { return match }
    }
    return nil
}

func elementRect(_ element: AXUIElement) -> CGRect? {
    guard let position = attribute(element, kAXPositionAttribute),
          let size = attribute(element, kAXSizeAttribute),
          CFGetTypeID(position) == AXValueGetTypeID(), CFGetTypeID(size) == AXValueGetTypeID()
    else { return nil }
    var point = CGPoint.zero
    var extent = CGSize.zero
    guard AXValueGetValue(position as! AXValue, .cgPoint, &point),
          AXValueGetValue(size as! AXValue, .cgSize, &extent)
    else { return nil }
    return CGRect(origin: point, size: extent)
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
