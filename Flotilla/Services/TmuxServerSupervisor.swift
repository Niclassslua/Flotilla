import Foundation

/// Owns Flotilla's tmux server as a direct, non-daemon child (`tmux -D`),
/// delegating process supervision, socket checks, and PID queries to `FlotillaCore`.
@MainActor
final class TmuxServerSupervisor {
    private let core: RustCoreTmuxSupervisor

    /// Set when an existing server on Flotilla's socket is not our child
    /// (typically a daemon left by an older Flotilla). Reused rather than
    /// killed — killing would destroy live agent sessions.
    private(set) var orphanWarning: String?

    enum Status: Equatable {
        case runningUnderFlotilla
        case reusingOrphanedServer
        case unavailable

        init(_ coreStatus: RustCoreTmuxEnsureStatus) {
            switch coreStatus {
            case .runningUnderFlotilla: self = .runningUnderFlotilla
            case .reusingOrphanedServer: self = .reusingOrphanedServer
            case .unavailable: self = .unavailable
            }
        }
    }

    init(config: RustCoreTmuxConfig = TmuxSessionWrapping.defaultConfiguration()) {
        self.core = RustCoreTmuxSupervisor(config: config)
    }

    /// Ensures a server is listening on Flotilla's socket before clients run
    /// `new-session`. Safe to call repeatedly.
    @discardableResult
    func ensureRunning(tmuxExecutable: URL) async -> Status {
        let core = self.core
        let result = await Task.detached(priority: .utility) {
            core.ensureRunning(tmuxExecutable: tmuxExecutable)
        }.value
        orphanWarning = result.orphanWarning
        return Status(result.status)
    }

    /// Stops the server we started. Orphaned/daemonized servers are left alone.
    func shutdown() {
        core.shutdownSync()
    }

    /// Async off-main-actor shutdown (B5).
    func shutdownAsync() async {
        await core.shutdownAsync()
    }

    /// Server PID via `display-message '#{pid}'`, or `nil` if nothing answers.
    static func serverPID(
        tmuxExecutable: URL,
        config: RustCoreTmuxConfig = TmuxSessionWrapping.defaultConfiguration()
    ) -> pid_t? {
        RustCoreTmux.serverPID(tmuxExecutable: tmuxExecutable, config: config)
    }

    static func parentPID(of pid: pid_t) -> pid_t? {
        RustCoreTmux.parentPID(of: pid)
    }
}
