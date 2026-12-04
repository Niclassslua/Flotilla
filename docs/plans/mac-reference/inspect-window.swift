import AppKit
import ApplicationServices
import CoreGraphics

// L1 inspection companion. The shared fleet gallery still uses Scripts/rune-gallery-mac.swift.
let bundleID = "com.niclassslua.flotilla.ephemeral"
let args = Array(CommandLine.arguments.dropFirst())

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(1)
}

func attribute(_ element: AXUIElement, _ name: String) -> CFTypeRef? {
    var value: CFTypeRef?
    return AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success ? value : nil
}

func elements(_ element: AXUIElement, _ name: String) -> [AXUIElement] {
    attribute(element, name) as? [AXUIElement] ?? []
}

func axis(_ element: AXUIElement, _ name: String, _ type: AXValueType) -> [CGFloat]? {
    guard let value = attribute(element, name), CFGetTypeID(value) == AXValueGetTypeID() else { return nil }
    let axValue = value as! AXValue
    if type == .cgPoint {
        var point = CGPoint.zero
        return AXValueGetValue(axValue, type, &point) ? [point.x, point.y] : nil
    }
    var size = CGSize.zero
    return AXValueGetValue(axValue, type, &size) ? [size.width, size.height] : nil
}

func tree(_ root: AXUIElement) -> [AXUIElement] {
    [root] + elements(root, kAXChildrenAttribute).flatMap(tree)
}

guard let action = args.first else {
    fail("Use launch APP SUPPORT FIXTURE-or--, resize W H, list, capture STEM, press ID, focus ID, value ID TEXT, click X Y, activate, key CODE [cmd|shift|ctrl|alt], text STRING, or close.")
}

if action == "launch" {
    guard args.count == 4 else { fail("Specify APP SUPPORT FIXTURE-or--.") }
    let url = URL(fileURLWithPath: args[1])
    guard Bundle(url: url)?.bundleIdentifier == bundleID else { fail("Expected the Ephemeral app.") }
    let configuration = NSWorkspace.OpenConfiguration()
    configuration.createsNewApplicationInstance = true
    var environment = [
        "FLOTILLA_SUPPORT_DIR": args[2],
        "FLOTILLA_TMUX_SOCKET": "flotilla-ephemeral-\(UUID().uuidString)"
    ]
    if let path = ProcessInfo.processInfo.environment["FLOTILLA_L1_PROVIDER_PATH"] {
        environment["PATH"] = path
    }
    if args[3] != "-" { environment["FLOTILLA_DEMO_DATA"] = args[3] }
    configuration.environment = environment
    let app: NSRunningApplication = try await NSWorkspace.shared.openApplication(at: url, configuration: configuration)
    print(app.processIdentifier)
    exit(0)
}

guard let target = ProcessInfo.processInfo.environment["FLOTILLA_L1_PID"].flatMap(Int32.init),
      let running = NSRunningApplication(processIdentifier: target),
      running.bundleIdentifier == bundleID else {
    fail("Set FLOTILLA_L1_PID to the PID printed when launching your Ephemeral instance.")
}
if action == "close" {
    guard running.terminate() else { fail("Ephemeral refused termination.") }
    exit(0)
}
guard AXIsProcessTrusted() else { fail("Accessibility access required.") }
let pid = running.processIdentifier
let app = AXUIElementCreateApplication(pid)
guard let window = elements(app, kAXWindowsAttribute).first,
      let origin = axis(window, kAXPositionAttribute, .cgPoint),
      let size = axis(window, kAXSizeAttribute, .cgSize) else { fail("Ephemeral window unavailable.") }

switch action {
case "press", "focus", "value":
    guard args.count >= 2,
          let element = elements(app, kAXWindowsAttribute).flatMap(tree).first(where: {
              (attribute($0, kAXIdentifierAttribute) as? String) == args[1]
          }) else { fail("AX identifier not found.") }
    let result: AXError
    if action == "press" {
        result = AXUIElementPerformAction(element, kAXPressAction as CFString)
    } else if action == "focus" {
        result = AXUIElementSetAttributeValue(element, kAXFocusedAttribute as CFString, kCFBooleanTrue)
    } else {
        guard args.count == 3 else { fail("Specify the text value.") }
        result = AXUIElementSetAttributeValue(element, kAXValueAttribute as CFString, args[2] as CFString)
    }
    guard result == .success else { fail("AX action failed (\(result.rawValue)).") }
case "resize":
    guard args.count == 3, let width = Double(args[1]), let height = Double(args[2]) else { fail("Specify W H.") }
    var requested = CGSize(width: width, height: height)
    let result = AXUIElementSetAttributeValue(window, kAXSizeAttribute as CFString, AXValueCreate(.cgSize, &requested)!)
    guard result == .success else { fail("Resize failed (\(result.rawValue)).") }
case "click":
    guard args.count == 3, let x = Double(args[1]), let y = Double(args[2]) else { fail("Specify local X Y.") }
    let point = CGPoint(x: origin[0] + x, y: origin[1] + y)
    for eventType in [CGEventType.leftMouseDown, .leftMouseUp] {
        CGEvent(mouseEventSource: nil, mouseType: eventType, mouseCursorPosition: point, mouseButton: .left)?.postToPid(pid)
    }
case "activate":
    if NSWorkspace.shared.frontmostApplication?.processIdentifier != pid {
        _ = running.activate()
    }
    _ = AXUIElementPerformAction(window, kAXRaiseAction as CFString)
case "key", "text":
    guard args.count >= 2 else { fail("Specify a key code or text.") }
    let code: CGKeyCode
    var flags: CGEventFlags = []
    var string: [UInt16] = []
    if action == "key" {
        guard let parsed = CGKeyCode(args[1]) else { fail("Expected a numeric macOS key code.") }
        code = parsed
        let modifiers: [String: CGEventFlags] = ["cmd": .maskCommand, "shift": .maskShift, "ctrl": .maskControl, "alt": .maskAlternate]
        for name in args.dropFirst(2) {
            guard let modifier = modifiers[name] else { fail("Unknown modifier.") }
            flags.insert(modifier)
        }
    } else {
        code = 0
        string = Array(args[1].utf16)
    }
    for down in [true, false] {
        guard let event = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down) else { fail("Cannot create event.") }
        event.flags = flags
        if !string.isEmpty { event.keyboardSetUnicodeString(stringLength: string.count, unicodeString: string) }
        guard NSWorkspace.shared.frontmostApplication?.processIdentifier == pid else {
            fail("Activate this Ephemeral instance before sending keyboard events.")
        }
        event.post(tap: .cghidEventTap)
    }
case "list", "capture":
    if action == "capture", args.count != 2 { fail("Specify capture stem.") }
    func describe(_ element: AXUIElement) -> [String: Any] {
        var result: [String: Any] = [:]
        for name in [kAXIdentifierAttribute, kAXRoleAttribute, kAXSubroleAttribute, kAXTitleAttribute, kAXDescriptionAttribute, kAXEnabledAttribute] {
            result[name] = attribute(element, name)
        }
        if let position = axis(element, kAXPositionAttribute, .cgPoint),
           let extent = axis(element, kAXSizeAttribute, .cgSize) {
            result["bounds"] = [position[0] - origin[0], position[1] - origin[1]] + extent
        }
        return result
    }
    var report: [String: Any] = ["windowSize": size, "elements": tree(window).map(describe)]
    if let focus = elements(app, kAXFocusedUIElementAttribute).first {
        report["focus"] = describe(focus)
    } else if let value = attribute(app, kAXFocusedUIElementAttribute), CFGetTypeID(value) == AXUIElementGetTypeID() {
        report["focus"] = describe(value as! AXUIElement)
    }
    let data = try JSONSerialization.data(withJSONObject: report, options: [.prettyPrinted, .sortedKeys])
    if action == "list" {
        print(String(decoding: data, as: UTF8.self))
        break
    }
    let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
    guard let info = windows.first(where: {
        ($0[kCGWindowOwnerPID as String] as? Int32) == pid && ($0[kCGWindowLayer as String] as? Int) == 0
    }), let number = info[kCGWindowNumber as String] as? Int else { fail("No visible Ephemeral window.") }
    let capture = Process()
    capture.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
    capture.arguments = ["-x", "-o", "-l", String(number), args[1] + ".png"]
    try capture.run()
    capture.waitUntilExit()
    guard capture.terminationStatus == 0 else { fail("screencapture failed.") }
    try data.write(to: URL(fileURLWithPath: args[1] + ".json"))
default:
    fail("Unknown action.")
}
