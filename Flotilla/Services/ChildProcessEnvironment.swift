import Foundation

/// Produces environments for commands launched outside Flotilla.
///
/// Xcode injects debugger, preview, view-hierarchy, and GPU-capture settings
/// into the app process. Those settings belong to Flotilla itself: forwarding
/// them to tmux or an agent can make unrelated executables load Xcode-only
/// dylibs, and a long-lived tmux server can retain that poisoned environment
/// after the debugging session ends.
enum ChildProcessEnvironment {
    static func sanitized(_ environment: [String: String]) -> [String: String] {
        RustCoreTmux.sanitizedEnvironment(environment, bundleIdentifier: Bundle.main.bundleIdentifier)
    }

    static func blockedVariableNames(in environment: [String: String]) -> Set<String> {
        RustCoreTmux.blockedEnvironmentKeys(in: environment)
    }

    /// Foundation `Process` otherwise inherits Flotilla's complete environment
    /// and current working directory at `run()`. Spawning helper commands with
    /// `currentDirectoryURL = /` prevents a daemon (such as the tmux server)
    /// from inheriting a deletable worktree directory as its working directory.
    static func makeProcess() -> Process {
        let process = Process()
        process.environment = sanitized(ProcessInfo.processInfo.environment)
        process.currentDirectoryURL = URL(fileURLWithPath: "/")
        return process
    }
}
