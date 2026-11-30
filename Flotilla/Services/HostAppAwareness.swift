import Foundation
import SessionKit

/// Tells an agent that it runs inside Flotilla, so it does not quit the app
/// hosting it.
///
/// Agents restarting "the app" — to load a fresh build, or to unstick
/// something — reach for `killall`, `pkill`, or `osascript … quit`, and
/// nothing told them that the process they were about to kill hosts their
/// own session and every other one. Two channels close that gap:
///
/// - **Environment**: `FLOTILLA_HOST_APP` carries the host's bundle
///   identifier, so scripts can tell they run under Flotilla (the repo's
///   `make install` uses it to skip quitting the app).
/// - **Instructions**: appended to the agent's system prompt where the CLI
///   has a flag for it — every launch, resumes included, without touching
///   the user's goal. OpenCode, Antigravity, and Cursor Agent have no such
///   flag and only get the environment variable.
enum HostAppAwareness {
    static let environmentKey = "FLOTILLA_HOST_APP"

    struct Host: Equatable {
        let name: String
        let bundleIdentifier: String

        static var current: Host {
            Host(
                name: ProcessInfo.processInfo.processName,
                bundleIdentifier: Bundle.main.bundleIdentifier ?? "com.niclassslua.flotilla"
            )
        }
    }

    static func instructions(for host: Host) -> String {
        RustCoreAgents.hostAwarenessInstructions(hostName: host.name, bundleIdentifier: host.bundleIdentifier)
    }

    static func launchArguments(for agent: AgentKind, host: Host = .current) -> [String] {
        RustCoreAgents.hostAwarenessLaunchArguments(
            for: agent,
            hostName: host.name,
            bundleIdentifier: host.bundleIdentifier
        )
    }
}
