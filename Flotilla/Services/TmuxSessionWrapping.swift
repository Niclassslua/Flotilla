import Foundation
import ProcessKit

/// Wraps an agent launch in `tmux new-session -A`, which creates the named
/// session if it doesn't exist or attaches to it if it already does.
///
/// The tmux *server* is started by `TmuxServerSupervisor` as a non-daemon
/// child of Flotilla (`tmux -D`) so macOS can attribute TCC folder prompts to
/// the app. That server ends when Flotilla quits; `AppStore.restoreSessions()`
/// starts agents again on relaunch. Client commands here only attach.
enum TmuxSessionWrapping {
    private static var usesTestConfiguration: Bool {
        ProcessInfo.processInfo.environment["FLOTILLA_TMUX_TEST_MODE"] == "1"
    }

    static func defaultConfiguration(
        supportDirectory: URL = defaultSupportDirectory(),
        socketName: String = TmuxSessionWrapping.socketName,
        fallbackIfUnavailable: Bool = TmuxSessionWrapping.usesTestConfiguration
    ) -> RustCoreTmuxConfig {
        RustCoreTmuxConfig(
            socketName: socketName,
            supportDir: supportDirectory.path,
            lifetime: .ownedChild,
            fallbackIfUnavailable: fallbackIfUnavailable,
            tmuxTmpDir: nil
        )
    }

    /// Dedicated per-app socket name so Flotilla never attaches to the machine's
    /// shared `default` server.
    static var socketName: String {
        if FleetFixtureLoader.fixtureName != nil {
            return "flotilla-gallery-\(ProcessInfo.processInfo.processIdentifier)"
        }
        let override = ProcessInfo.processInfo.environment["FLOTILLA_TMUX_SOCKET"]
        #if FLOTILLA_EPHEMERAL
        // Never let an isolated preview opt into the live server.
        if let override, override.hasPrefix("flotilla-ephemeral-") { return override }
        return "flotilla-ephemeral"
        #else
        if let override { return override }
        if usesTestConfiguration {
            return "flotilla-test-\(ProcessInfo.processInfo.processIdentifier)"
        }
        // The demo fleet reaps every `flotilla-<UUID>` session it doesn't
        // know at launch; on the shared socket that is the user's real fleet.
        if FleetFixtureLoader.isDemo {
            return "flotilla-demo"
        }
        return "flotilla"
        #endif
    }

    /// Client flags (`-L <socket>`) that must precede the tmux command.
    static func socketArguments() -> [String] {
        ["-L", socketName]
    }

    static func sessionName(for sessionID: UUID) -> String {
        RustCoreTmux.sessionName(for: sessionID)
    }

    static let globalOptions: [[String]] = RustCoreTmux.globalOptions()

    static let deadPaneBanner = RustCoreTmux.deadPaneBanner

    static func configurationFileContents() -> String {
        RustCoreTmux.configurationContents(lifetime: .ownedChild)
    }

    static func writeConfigurationFile(
        in supportDirectory: URL = defaultSupportDirectory()
    ) -> URL? {
        RustCoreTmux.writeConfigurationFile(supportDirectory: supportDirectory, lifetime: .ownedChild)
    }

    static func defaultSupportDirectory() -> URL {
        #if FLOTILLA_EPHEMERAL
        if socketName != "flotilla-ephemeral",
           let custom = ProcessInfo.processInfo.environment["FLOTILLA_SUPPORT_DIR"] {
            return URL(fileURLWithPath: custom, isDirectory: true)
        }
        let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support")
        return appSupport.appendingPathComponent("Flotilla Ephemeral", isDirectory: true)
        #else
        if let custom = ProcessInfo.processInfo.environment["FLOTILLA_SUPPORT_DIR"] {
            return URL(fileURLWithPath: custom, isDirectory: true)
        }
        if usesTestConfiguration {
            return FileManager.default.temporaryDirectory
                .appendingPathComponent("flotilla-test-\(ProcessInfo.processInfo.processIdentifier)", isDirectory: true)
        }
        let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support")
        return appSupport.appendingPathComponent("Flotilla", isDirectory: true)
        #endif
    }

    /// Returns the agent launch unchanged when tmux is unavailable.
    static func wrap(
        agentExecutable: URL,
        arguments: [String],
        environment: [String: String],
        workingDirectory: URL,
        sessionID: UUID,
        tmuxExecutable: URL?,
        configurationFile: URL? = nil,
        environmentKeysToUnset: Set<String> = [],
        supportDirectory: URL = defaultSupportDirectory(),
        socketName: String = TmuxSessionWrapping.socketName
    ) -> (executable: URL, arguments: [String], environment: [String: String]) {
        let plan = RustCoreTmux.wrap(
            agentExecutable: agentExecutable,
            arguments: arguments,
            environment: environment,
            workingDirectory: workingDirectory,
            sessionID: sessionID,
            tmuxExecutable: tmuxExecutable,
            configurationFile: configurationFile,
            environmentKeysToUnset: environmentKeysToUnset.sorted(),
            supportDirectory: supportDirectory,
            socketName: socketName,
            bundleIdentifier: Bundle.main.bundleIdentifier
        )
        return (plan.executable, plan.arguments, plan.environment)
    }
}

/// Seam for asking tmux how it currently sizes a session's client.
protocol TmuxClientProbing: Sendable {
    func clientSize(sessionNamed name: String, tmuxExecutable: URL) -> PTYSize?
    func refreshClient(sessionNamed name: String, tmuxExecutable: URL)
}

struct ProcessTmuxClientProbe: TmuxClientProbing {
    private let config: RustCoreTmuxConfig

    init(config: RustCoreTmuxConfig = TmuxSessionWrapping.defaultConfiguration()) {
        self.config = config
    }

    func clientSize(sessionNamed name: String, tmuxExecutable: URL) -> PTYSize? {
        RustCoreTmux.clientSize(tmuxExecutable: tmuxExecutable, config: config, sessionName: name)
            .map { PTYSize(cols: $0.cols, rows: $0.rows) }
    }

    func refreshClient(sessionNamed name: String, tmuxExecutable: URL) {
        RustCoreTmux.refreshClient(tmuxExecutable: tmuxExecutable, config: config, sessionName: name)
    }
}

/// How the agent inside a dead tmux pane ended.
enum TmuxPaneExit: Equatable, Sendable {
    case status(Int32)
    /// tmux reports the signal by name (`kill`) in current releases and by
    /// number in older ones; either is kept as reported.
    case signal(String)

    var succeeded: Bool { self == .status(0) }

    /// "exit code 1", "signal SIGKILL" — for the exit screen and the trace.
    var summary: String {
        switch self {
        case .status(let code):
            return "exit code \(code)"
        case .signal(let signal):
            return Int(signal) == nil ? "signal SIG\(signal.uppercased())" : "signal \(signal)"
        }
    }

    /// Parses `#{pane_dead} #{pane_dead_status} #{pane_dead_signal}`.
    /// Returns `nil` for a live pane or output it does not recognise.
    init?(paneStateLine line: String) {
        guard let parsed = RustCoreTmux.parsePaneExit(line) else { return nil }
        switch parsed {
        case let .status(code): self = .status(code)
        case let .signal(sig): self = .signal(sig)
        }
    }
}

/// Seam for asking tmux whether a session's pane has died.
protocol TmuxPaneProbing: Sendable {
    func deadPaneExit(sessionNamed name: String, tmuxExecutable: URL) -> TmuxPaneExit?
}

struct ProcessTmuxPaneProbe: TmuxPaneProbing {
    private let config: RustCoreTmuxConfig

    init(config: RustCoreTmuxConfig = TmuxSessionWrapping.defaultConfiguration()) {
        self.config = config
    }

    func deadPaneExit(sessionNamed name: String, tmuxExecutable: URL) -> TmuxPaneExit? {
        guard let exit = RustCoreTmux.deadPaneExit(tmuxExecutable: tmuxExecutable, config: config, sessionName: name) else {
            return nil
        }
        switch exit {
        case let .status(code): return .status(code)
        case let .signal(sig): return .signal(sig)
        }
    }
}

/// Seam for killing and listing tmux sessions when a Flotilla session is closed or deleted.
protocol TmuxSessionTerminating: Sendable {
    func killSession(named name: String, tmuxExecutable: URL) -> Bool
    func listSessions(tmuxExecutable: URL) -> [String]
}

/// Seam for checking whether Flotilla's dedicated tmux server is responsive
/// before launching a session through it.
protocol TmuxServerProbing: Sendable {
    func serverIsUsable(tmuxExecutable: URL) -> Bool
}

struct ProcessTmuxServerProbe: TmuxServerProbing {
    private let config: RustCoreTmuxConfig

    init(config: RustCoreTmuxConfig = TmuxSessionWrapping.defaultConfiguration()) {
        self.config = config
    }

    func serverIsUsable(tmuxExecutable: URL) -> Bool {
        RustCoreTmux.serverIsUsable(tmuxExecutable: tmuxExecutable, config: config)
    }
}

struct ProcessTmuxSessionTerminator: TmuxSessionTerminating {
    private let config: RustCoreTmuxConfig

    init(config: RustCoreTmuxConfig = TmuxSessionWrapping.defaultConfiguration()) {
        self.config = config
    }

    func killSession(named name: String, tmuxExecutable: URL) -> Bool {
        RustCoreTmux.killSession(tmuxExecutable: tmuxExecutable, config: config, sessionName: name)
    }

    func listSessions(tmuxExecutable: URL) -> [String] {
        RustCoreTmux.listSessions(tmuxExecutable: tmuxExecutable, config: config)
    }
}

/// Seam for submitting the initial goal or a follow-up prompt to a live tmux session.
protocol TmuxGoalDelivering: Sendable {
    func deliverGoal(_ goal: String, toSessionNamed name: String, tmuxExecutable: URL) throws
    func deliverGoalAsync(_ goal: String, toSessionNamed name: String, tmuxExecutable: URL) async throws
}

extension TmuxGoalDelivering {
    func deliverGoalAsync(_ goal: String, toSessionNamed name: String, tmuxExecutable: URL) async throws {
        try deliverGoal(goal, toSessionNamed: name, tmuxExecutable: tmuxExecutable)
    }
}

struct ProcessTmuxGoalDeliverer: TmuxGoalDelivering {
    static let submitSettleDelay: TimeInterval = 0.25

    private let config: RustCoreTmuxConfig

    init(config: RustCoreTmuxConfig = TmuxSessionWrapping.defaultConfiguration()) {
        self.config = config
    }

    func deliverGoal(_ goal: String, toSessionNamed name: String, tmuxExecutable: URL) throws {
        try RustCoreTmux.deliverGoal(tmuxExecutable: tmuxExecutable, config: config, sessionName: name, goal: goal)
    }

    func deliverGoalAsync(_ goal: String, toSessionNamed name: String, tmuxExecutable: URL) async throws {
        try await RustCoreTmux.deliverGoalAsync(tmuxExecutable: tmuxExecutable, config: config, sessionName: name, goal: goal)
    }
}
