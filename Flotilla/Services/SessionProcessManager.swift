import Foundation
import os
import SessionKit
import ProcessKit
import SettingsKit
import HooksKit
import GitKit

/// Owns the live `PTYProcessProtocol` for every session that has been
/// started, keyed by session id. Sessions keep running here across sidebar
/// selection changes — Phase 7's terminal view just attaches to whatever
/// is already running rather than owning process lifecycle itself.
@MainActor
final class SessionProcessManager {
    private var processes: [UUID: PTYProcessProtocol] = [:]
    private var activeSessions: [UUID: Session] = [:]
    private var tmuxWrappedSessions: [UUID: URL] = [:]
    private var reattachTimestamps: [UUID: [Date]] = [:]
    private var verifyResizeTasks: [UUID: Task<Void, Never>] = [:]
    /// In-flight tmux send-keys (initial goal or `deliverMessage`). Stored as
    /// the detached task itself so `cancel()` reaches the deliverer.
    private var goalDeliveryTasks: [UUID: Task<Void, Error>] = [:]
    private let gitService: any GitServiceProtocol
    private let locator: ExecutableLocating
    private let processFactory: any PTYProcessCreating
    private let settingsProvider: () -> AppSettings
    private let environmentProvider: () -> [String: String]
    private let tmuxTerminator: any TmuxSessionTerminating
    private let tmuxGoalDeliverer: any TmuxGoalDelivering
    private let tmuxServerProbe: any TmuxServerProbing
    private let tmuxClientProbe: any TmuxClientProbing
    private let tmuxPaneProbe: any TmuxPaneProbing
    private let conversationOwnershipChecker: any AgentConversationOwnershipChecking
    private let hookGlobalPaths: RustHookGlobalConfigPaths
    private let hookSupportDirectory: URL
    private(set) var hookTailStarts: [UUID: RustHookTailStart] = [:]
    var onHooksPrepared: ((UUID, RustHookTailStart) -> Void)?
    private let antigravityWorkspaceTruster: (@Sendable (URL) throws -> Void)?
    private var intentionallyTerminating = Set<UUID>()
    private let resizeVerification: ResizeVerificationPolicy
    private var tmuxProbeCache: (usable: Bool, probedAt: Date)?
    private var tmuxPreparation: Task<Bool, Never>?
    private var starting: [UUID: UUID] = [:]
    private var stopping: [UUID: Task<Bool, Never>] = [:]
    private var shuttingDown = false
    private static let tmuxProbeCacheLifetime: TimeInterval = 5
    private let tmuxConfig: RustCoreTmuxConfig
    private let tmuxSupervisor: TmuxServerSupervisor
    private let tmuxScrollbackCapturer: @Sendable (UUID, URL, RustCoreTmuxConfig) -> Data?
    var eventHandler: ((SessionProcessEvent) -> Void)?
    /// Extends a launching agent's environment so its git records commit
    /// attribution. Set by `AppStore`, which owns the attribution service;
    /// `nil` leaves the environment unchanged.
    var commitAttributionEnvironment: (@MainActor (Session, [String: String]) -> [String: String]?)?
    /// Launches Codex, OpenCode and Antigravity with the control endpoint the
    /// iPhone companion answers through (`CompanionRuntimeLaunch`). Off in
    /// tests and UI testing, where launch arguments are asserted verbatim.
    var preparesCompanionRuntimes = false

    /// Non-nil when an older daemonized tmux server was reused (TCC attribution
    /// still broken until the user kills that server and relaunches).
    var tmuxServerOrphanWarning: String? { tmuxSupervisor.orphanWarning }

    enum SessionProcessEvent: Equatable {
        case terminated(sessionID: UUID, exitCode: Int32)
        /// The tmux server did not answer clients, so the session was
        /// launched directly in the PTY instead. Prefer fixing tmux; direct
        /// launch keeps the session usable.
        case launchedWithoutTmux(sessionID: UUID)
        /// Hook install failed for a hook-capable agent. The session still
        /// launches; status falls back to the screen heuristic alone.
        case hooksConfigurationFailed(sessionID: UUID)
    }

    enum LaunchError: LocalizedError, Equatable {
        case executableNotFound(agent: AgentKind, binary: String, configuredPath: String)
        case conversationAlreadyActive(agent: AgentKind, conversationID: String)
        case failedToStart(agent: AgentKind, message: String)
        case folderAccessDenied(folderName: String)

        var errorDescription: String? {
            switch self {
            case let .executableNotFound(agent, binary, configuredPath):
                if configuredPath.isEmpty {
                    return "\(agent.displayName) was not found. Install ‘\(binary)’ or choose its executable in Settings."
                }
                return "\(agent.displayName) is not executable at \(configuredPath). Choose a valid binary in Settings."
            case let .conversationAlreadyActive(agent, _):
                return "\(agent.displayName) conversation is already open in another CLI. Close that CLI, then reopen this Flotilla session; use Restart Session only to begin a fresh conversation."
            case let .failedToStart(agent, message):
                return "\(agent.displayName) could not start: \(message)"
            case let .folderAccessDenied(folderName):
                return ProtectedFolderAccess.Denied(folderName: folderName).errorDescription
            }
        }
    }

    init(
        locator: ExecutableLocating = PATHExecutableLocator(),
        processFactory: any PTYProcessCreating = SystemPTYProcessFactory(),
        settingsProvider: @escaping () -> AppSettings = { AppSettings() },
        environmentProvider: @escaping () -> [String: String] = { ProcessInfo.processInfo.environment },
        tmuxTerminator: (any TmuxSessionTerminating)? = nil,
        tmuxGoalDeliverer: (any TmuxGoalDelivering)? = nil,
        tmuxServerProbe: (any TmuxServerProbing)? = nil,
        tmuxClientProbe: (any TmuxClientProbing)? = nil,
        tmuxPaneProbe: (any TmuxPaneProbing)? = nil,
        conversationOwnershipChecker: any AgentConversationOwnershipChecking = ProcessAgentConversationOwnershipChecker(),
        hookGlobalPaths: RustHookGlobalConfigPaths = RustHookGlobalConfigPaths(),
        hookSupportDirectory: URL = TmuxSessionWrapping.defaultSupportDirectory(),
        antigravityWorkspaceTruster: (@Sendable (URL) throws -> Void)? = {
            try RustCoreAgents.ensureAntigravityWorkspaceTrusted(workspace: $0)
        },
        gitService: any GitServiceProtocol = GitService(),
        resizeVerification: ResizeVerificationPolicy = .default,
        tmuxConfig: RustCoreTmuxConfig = TmuxSessionWrapping.defaultConfiguration(),
        tmuxSupervisor: TmuxServerSupervisor? = nil,
        tmuxScrollbackCapturer: (@Sendable (UUID, URL, RustCoreTmuxConfig) -> Data?)? = nil
    ) {
        self.locator = locator
        self.gitService = gitService
        self.processFactory = processFactory
        self.settingsProvider = settingsProvider
        self.environmentProvider = environmentProvider
        self.tmuxTerminator = tmuxTerminator ?? ProcessTmuxSessionTerminator(config: tmuxConfig)
        self.tmuxGoalDeliverer = tmuxGoalDeliverer ?? ProcessTmuxGoalDeliverer(config: tmuxConfig)
        self.tmuxServerProbe = tmuxServerProbe ?? ProcessTmuxServerProbe(config: tmuxConfig)
        self.tmuxClientProbe = tmuxClientProbe ?? ProcessTmuxClientProbe(config: tmuxConfig)
        self.tmuxPaneProbe = tmuxPaneProbe ?? ProcessTmuxPaneProbe(config: tmuxConfig)
        self.conversationOwnershipChecker = conversationOwnershipChecker
        self.hookGlobalPaths = hookGlobalPaths
        self.hookSupportDirectory = hookSupportDirectory
        self.antigravityWorkspaceTruster = antigravityWorkspaceTruster
        self.resizeVerification = resizeVerification
        self.tmuxConfig = tmuxConfig
        self.tmuxSupervisor = tmuxSupervisor ?? TmuxServerSupervisor(config: tmuxConfig)
        self.tmuxScrollbackCapturer = tmuxScrollbackCapturer ?? { sessionID, executable, config in
            RustCoreSessionLifecycle.captureTmuxScrollback(
                tmuxExecutable: executable,
                config: config,
                sessionID: sessionID
            )
        }
    }

    /// How patiently a resize is verified against tmux before the client is
    /// reattached. Injectable so tests can exercise the recovery path without
    /// waiting out the production backoff.
    struct ResizeVerificationPolicy: Sendable {
        /// Number of probes before a disagreement is treated as real.
        var attempts: Int
        /// Delay before the first probe; doubled for each subsequent one.
        var baseDelay: Duration

        static let `default` = ResizeVerificationPolicy(attempts: 4, baseDelay: .milliseconds(250))
    }

    func process(for sessionID: UUID) -> PTYProcessProtocol? {
        processes[sessionID]
    }

    func isLaunching(sessionID: UUID) -> Bool {
        starting[sessionID] != nil
    }

    /// Only called during startup. Include launches that have not been saved yet.
    func reapOrphanTmuxSessions(knownSessionIDs: () -> Set<UUID>) async {
        guard !shuttingDown, let executable = locator.locate("tmux") else { return }
        let terminator = tmuxTerminator
        let names = await Task.detached(priority: .utility) {
            terminator.listSessions(tmuxExecutable: executable)
        }.value
        guard !shuttingDown else { return }
        let known = knownSessionIDs().union(activeSessions.keys).union(starting.keys)
        await Task.detached(priority: .utility) {
            let prefix = "flotilla-"
            for name in names where name.hasPrefix(prefix) {
                if let id = UUID(uuidString: String(name.dropFirst(prefix.count))), !known.contains(id) {
                    _ = terminator.killSession(named: name, tmuxExecutable: executable)
                }
            }
        }.value
    }

    @discardableResult
    func start(
        session: Session,
        deliverGoal: Bool = true,
        selfReportInstructions: String? = nil,
        selfReportDescriptorPath: URL? = nil
    ) async throws -> PTYProcessProtocol {
        guard !shuttingDown, starting[session.id] == nil, stopping[session.id] == nil else {
            throw CancellationError()
        }
        // A restart is in flight: the registered process was told to die but
        // its exit callback has not landed yet. Returning it would hand the
        // caller a dying process whose eventual exit clears the session's
        // process entry — the "restart does not work" symptom. Start fresh.
        let restartInFlight = intentionallyTerminating.contains(session.id)
        if let existing = processes[session.id], existing.isRunning, !restartInFlight {
            return existing
        }

        let attempt = UUID()
        starting[session.id] = attempt
        defer {
            if starting[session.id] == attempt { starting[session.id] = nil }
        }
        if launchStartedAtBySession[session.id] == nil || restartInFlight {
            launchStartedAtBySession[session.id] = Date()
        }

        do {
            try ProtectedFolderAccess.requireReadable(session.workingDirectory)
        } catch let denied as ProtectedFolderAccess.Denied {
            throw LaunchError.folderAccessDenied(folderName: denied.folderName)
        }

        let descriptor = RustCoreAgents.descriptor(for: session.agent)
        let resumeIntent: RustResumeIntent
        if let agentSessionID = session.agentSessionID, !agentSessionID.isEmpty {
            resumeIntent = .resume(agentSessionID)
        } else if descriptor.resumeKind == .assignable {
            resumeIntent = .freshWithAssignedIdentity(session.id.uuidString)
        } else {
            resumeIntent = .none
        }

        // If our tmux pane still exists, `new-session -A` only reattaches to
        // it — it does not start the command after `--`, so no second agent
        // process is created. Native resume is only needed after that pane is
        // gone. Antigravity explicitly permits just one CLI per conversation,
        // therefore refuse to create a competing `agy --conversation` process.
        let tmuxExecutable = await usableTmuxExecutable(for: session.id)
        guard !shuttingDown, starting[session.id] == attempt else { throw CancellationError() }
        let hasLiveTmuxSession: Bool
        if let tmuxExecutable {
            let terminator = tmuxTerminator
            let name = TmuxSessionWrapping.sessionName(for: session.id)
            hasLiveTmuxSession = await Task.detached(priority: .userInitiated) {
                terminator.listSessions(tmuxExecutable: tmuxExecutable).contains(name)
            }.value
        } else {
            hasLiveTmuxSession = false
        }
        guard !shuttingDown, starting[session.id] == attempt else { throw CancellationError() }
        if !hasLiveTmuxSession {
            launchStartedAtBySession[session.id] = Date()
        }
        if session.agent == .antigravity,
           case let .resume(conversationID) = resumeIntent,
           !hasLiveTmuxSession {
            let ownership = conversationOwnershipChecker
            let alreadyActive = await Task.detached(priority: .userInitiated) {
                ownership.isConversationActive(agent: .antigravity, conversationID: conversationID)
            }.value
            guard !shuttingDown, starting[session.id] == attempt else { throw CancellationError() }
            if alreadyActive {
                throw LaunchError.conversationAlreadyActive(agent: session.agent, conversationID: conversationID)
            }
        }
        try Task.checkCancellation()

        let effectiveDeliverGoal: Bool
        if case .resume = resumeIntent {
            effectiveDeliverGoal = false
        } else {
            effectiveDeliverGoal = deliverGoal
        }

        // Best-effort: a broken/read-only project directory must not block
        // launch. When this succeeds, HookCoordinator's RustHookTailer
        // picks up structured status from the same session ID; when it
        // doesn't (or the agent kind isn't hook-capable), status still
        // comes from the Rust screen heuristic as before.
        let hookPrep = RustCoreHooks.prepareHooks(
            for: session.agent,
            sessionID: session.id,
            workingDirectory: session.workingDirectory,
            supportDirectory: hookSupportDirectory,
            paths: hookGlobalPaths,
            reattaching: hasLiveTmuxSession
        )
        let hooksConfigured = hookPrep.succeeded
        hookTailStarts[session.id] = hookPrep.tailStart
        if RustCoreHooks.supportsHooks(for: session.agent), !hooksConfigured {
            eventHandler?(.hooksConfigurationFailed(sessionID: session.id))
        }

        // Ensure Antigravity's workspace trust is recorded so the interactive
        // trust confirmation dialog ("Do you trust the contents of this project?")
        // is skipped automatically.
        if session.agent == .antigravity {
            try? antigravityWorkspaceTruster?(session.workingDirectory)
        }

        let settings = settingsProvider()

        // Scoped to the agent's own process tree, which is what makes the
        // attribution hooks safe: git outside that tree never runs them, so
        // the user's own commits are never recorded.
        let inheritedEnvironment = environmentProvider()
        let environmentKeysToUnset = ChildProcessEnvironment.blockedVariableNames(in: inheritedEnvironment)
        var baseEnvironment = ChildProcessEnvironment.sanitized(inheritedEnvironment)
        baseEnvironment[HostAppAwareness.environmentKey] = HostAppAwareness.Host.current.bundleIdentifier
        if hooksConfigured {
            baseEnvironment[RustCoreHooks.eventFileEnvironmentKey] =
                RustCoreHooks.eventFilePath(
                    for: session.id,
                    supportDirectory: hookSupportDirectory
                ).path
        }
        if let attributionEnvironment = commitAttributionEnvironment?(session, baseEnvironment) {
            baseEnvironment = attributionEnvironment
        }
        if let selfReportDescriptorPath {
            baseEnvironment["FLOTILLA_SELF_REPORT_PATH"] = selfReportDescriptorPath.path
        }

        // When self-report instructions are provided and the goal is being
        // delivered (first launch, not resume), prepend them so the agent
        // reads the setup block before the user's actual objective.
        let effectiveGoal: String?
        if effectiveDeliverGoal {
            if let selfReportInstructions, !selfReportInstructions.isEmpty {
                effectiveGoal = selfReportInstructions + session.goal
            } else {
                effectiveGoal = session.goal
            }
        } else {
            effectiveGoal = nil
        }

        let hookArguments = hooksConfigured
            ? RustCoreHooks.launchArguments(
                for: session.agent,
                supportDirectory: hookSupportDirectory
            )
            : []
        let host = HostAppAwareness.Host.current
        var plan = RustCoreAgents.launchPlan(
            agent: session.agent,
            goal: effectiveGoal,
            model: session.model,
            effort: session.effort,
            mode: session.startingMode,
            resumeIntent: resumeIntent,
            extraArguments: settings.agentOverrides.arguments[descriptor.settingsKey] ?? [],
            configuredPath: settings.agentOverrides.paths[descriptor.settingsKey] ?? "",
            baseEnvironment: baseEnvironment,
            hookArguments: hookArguments,
            sessionTitle: session.title,
            hostName: host.name,
            hostBundleIdentifier: host.bundleIdentifier
        )
        guard var resolvedExecutable = resolveExecutable(plan: plan) else {
            throw LaunchError.executableNotFound(
                agent: session.agent,
                binary: plan.binaryName,
                configuredPath: plan.configuredPath
            )
        }
        // Best-effort like hooks: without a control endpoint the session
        // still runs, and the phone shows "Needs the terminal" instead.
        if preparesCompanionRuntimes {
            do {
                resolvedExecutable = try CompanionRuntimeLaunch.prepare(
                    plan: &plan,
                    session: session,
                    executable: resolvedExecutable,
                    support: hookSupportDirectory,
                    reattaching: hasLiveTmuxSession
                )
            } catch {
                Logger(subsystem: "com.niclassslua.flotilla", category: "Companion")
                    .error("Companion runtime for \(session.id) unavailable: \(error.localizedDescription)")
            }
        }
        let tmuxConfigurationFile = tmuxExecutable.map { _ in
            URL(fileURLWithPath: tmuxConfig.supportDir).appendingPathComponent("tmux.conf")
        }.flatMap { FileManager.default.fileExists(atPath: $0.path) ? $0 : nil }

        if let tmpDirectory = tmuxConfig.tmuxTmpDir {
            plan.environment["TMUX_TMPDIR"] = tmpDirectory
        }
        let launch = TmuxSessionWrapping.wrap(
            agentExecutable: resolvedExecutable,
            arguments: plan.arguments,
            environment: plan.environment,
            workingDirectory: session.workingDirectory,
            sessionID: session.id,
            tmuxExecutable: tmuxExecutable,
            configurationFile: tmuxConfigurationFile,
            environmentKeysToUnset: environmentKeysToUnset,
            supportDirectory: URL(fileURLWithPath: tmuxConfig.supportDir),
            socketName: tmuxConfig.socketName
        )

        let process = processFactory.makeProcess()
        // Prefer the size this session was last actually displayed at. Falling
        // back to the constant on every launch is what made resize recovery
        // self-defeating: a reattach triggered by a size mismatch relaunched at
        // 100 × 30, so the *next* verification mismatched too, and the second
        // one exhausted the rate limit and stranded the session at that size.
        // Reattaching at the size we already know keeps the recovery
        // non-destructive, which is the whole point of it.
        let size = latestExpectedSizes[session.id] ?? PTYSize(cols: 100, rows: 30)
        process.terminationHandler = { [weak self, weak process] exitCode in
            Task { @MainActor [weak self] in
                guard let self, let process else { return }
                // Only the currently registered process may clear/consume the
                // intentional-terminate flag. A stale exit from a replaced
                // client must not clear a newer process's intentional stop.
                guard self.processes[session.id] === process else { return }
                self.processes[session.id] = nil
                if self.intentionallyTerminating.remove(session.id) == nil {
                    self.eventHandler?(.terminated(sessionID: session.id, exitCode: exitCode))
                }
            }
        }

        // When wrapped in tmux, the pane's working directory is specified via `-c`
        // in `launch.arguments`. The outer tmux client PTY runs from `/` — the
        // server itself is already started under Flotilla as a non-daemon child
        // (`TmuxServerSupervisor`), so this no longer forks a launchd-orphaned
        // daemon whose cwd could pin to a deleted worktree.
        let ptyWorkingDirectory = tmuxExecutable == nil ? session.workingDirectory : URL(fileURLWithPath: "/")
        if hooksConfigured {
            onHooksPrepared?(session.id, hookPrep.tailStart)
        }
        do {
            try process.start(
                executable: launch.executable,
                arguments: launch.arguments,
                environment: launch.environment,
                workingDirectory: ptyWorkingDirectory,
                initialSize: size
            )
        } catch {
            throw LaunchError.failedToStart(agent: session.agent, message: error.localizedDescription)
        }

        // Mark wrapped only after the PTY actually started — a failed start
        // must not report `isTmuxWrapped` or invite kill-session on a name
        // that never ran.
        intentionallyTerminating.remove(session.id)
        tmuxWrappedSessions[session.id] = tmuxExecutable
        processes[session.id] = process
        activeSessions[session.id] = session
        scheduleGoalDelivery(
            sessionID: session.id,
            initialInput: plan.initialInput,
            tmuxExecutable: tmuxExecutable,
            process: process
        )
        return process
    }

    /// Cancels any in-flight delivery for `sessionID`, then either sends
    /// `initialInput` on the raw PTY or schedules tmux `send-keys` delivery.
    private func scheduleGoalDelivery(
        sessionID: UUID,
        initialInput: Data?,
        tmuxExecutable: URL?,
        process: PTYProcessProtocol
    ) {
        goalDeliveryTasks[sessionID]?.cancel()
        goalDeliveryTasks[sessionID] = nil
        guard let initialInput else { return }
        if let tmuxExecutable {
            // Deliver the plan bytes (e.g. `/plan …`), not the bare goal —
            // Codex plan mode withholds the goal from argv and relies on this.
            let text = String(decoding: initialInput, as: UTF8.self)
                .trimmingCharacters(in: .whitespacesAndNewlines)
            guard !text.isEmpty else { return }
            let deliverer = tmuxGoalDeliverer
            let sessionName = TmuxSessionWrapping.sessionName(for: sessionID)
            goalDeliveryTasks[sessionID] = Task.detached(priority: .userInitiated) {
                try await deliverer.deliverGoalAsync(text, toSessionNamed: sessionName, tmuxExecutable: tmuxExecutable)
            }
        } else {
            process.send(input: initialInput)
        }
    }

    func isTmuxWrapped(sessionID: UUID) -> Bool {
        tmuxWrappedSessions[sessionID] != nil
    }

    func captureTmuxScrollback(for sessionID: UUID) async -> Data? {
        guard let executable = tmuxWrappedSessions[sessionID] else { return nil }
        let config = tmuxConfig
        let capturer = tmuxScrollbackCapturer
        return await Task.detached(priority: .utility) {
            capturer(sessionID, executable, config)
        }.value
    }

    func captureTmuxScrollbackSync(for sessionID: UUID) -> Data? {
        guard let executable = tmuxWrappedSessions[sessionID] else { return nil }
        return tmuxScrollbackCapturer(sessionID, executable, tmuxConfig)
    }

    /// How this session's agent exited, if tmux holds its pane open dead.
    /// `nil` for a live pane and for a session not wrapped in tmux — the
    /// latter's exit arrives through `terminationHandler` instead.
    func deadPaneExit(for sessionID: UUID) async -> TmuxPaneExit? {
        guard let tmuxExecutable = tmuxWrappedSessions[sessionID] else { return nil }
        let probe = tmuxPaneProbe
        let name = TmuxSessionWrapping.sessionName(for: sessionID)
        return await Task.detached(priority: .userInitiated) {
            probe.deadPaneExit(sessionNamed: name, tmuxExecutable: tmuxExecutable)
        }.value
    }

    /// Sends a message to a running agent so that it is *submitted*, not
    /// merely typed.
    ///
    /// The same fork as initial-goal delivery above, and for the same reason:
    /// a raw PTY write leaves the text sitting in the agent's composer, so a
    /// tmux-wrapped session has to go through `send-keys`/`paste-buffer`,
    /// which is the sequence confirmed to actually submit. The call returns
    /// only after tmux confirms both the content and submit key were accepted.
    func deliverMessage(_ text: String, to sessionID: UUID) async throws {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { throw MessageDeliveryError.emptyMessage }
        guard let process = processes[sessionID], process.isRunning else {
            throw MessageDeliveryError.noLiveProcess
        }
        guard let tmuxExecutable = tmuxWrappedSessions[sessionID] else {
            throw MessageDeliveryError.reliableTransportUnavailable
        }

        // One in-flight delivery per session: cancel/replace any goal or
        // prior message so send-keys cannot interleave into the same pane.
        // Store the detached task itself — wrapping it in another Task meant
        // canceling `goalDeliveryTasks` never reached the deliverer (#76/#48).
        goalDeliveryTasks[sessionID]?.cancel()
        let deliverer = tmuxGoalDeliverer
        let sessionName = TmuxSessionWrapping.sessionName(for: sessionID)
        let delivery = Task.detached(priority: .userInitiated) {
            try await deliverer.deliverGoalAsync(trimmed, toSessionNamed: sessionName, tmuxExecutable: tmuxExecutable)
        }
        goalDeliveryTasks[sessionID] = delivery
        try await delivery.value
    }

    enum MessageDeliveryError: LocalizedError, Equatable {
        case emptyMessage
        case noLiveProcess
        case reliableTransportUnavailable

        var errorDescription: String? {
            switch self {
            case .emptyMessage: "The review message is empty."
            case .noLiveProcess: "The session has no running agent."
            case .reliableTransportUnavailable: "Reliable message delivery requires a tmux-backed session."
            }
        }
    }

    func refreshTmuxClient(for sessionID: UUID) {
        guard let tmuxExecutable = tmuxWrappedSessions[sessionID] else { return }
        let sessionName = TmuxSessionWrapping.sessionName(for: sessionID)
        let probe = tmuxClientProbe
        Task.detached(priority: .utility) {
            probe.refreshClient(sessionNamed: sessionName, tmuxExecutable: tmuxExecutable)
        }
    }

    /// Replaces only the outer PTY process (the tmux client), detaching and
    /// reattaching to the existing server-side tmux session without killing the
    /// agent running inside it. Used to recover from a deaf or desynced client.
    @discardableResult
    func reattach(session: Session) async throws -> PTYProcessProtocol {
        guard !shuttingDown, starting[session.id] == nil, stopping[session.id] == nil else {
            throw CancellationError()
        }
        if let existing = processes[session.id], existing.isRunning {
            intentionallyTerminating.insert(session.id)
            existing.terminate()
            processes[session.id] = nil
        }
        return try await start(session: session, deliverGoal: false)
    }

    private var latestExpectedSizes: [UUID: PTYSize] = [:]
    private var launchStartedAtBySession: [UUID: Date] = [:]

    func launchStartedAt(for sessionID: UUID) -> Date? {
        launchStartedAtBySession[sessionID]
    }

    /// Verifies whether tmux registered the resize that was sent to the outer PTY.
    /// If tmux's client size still does not match after several probes, the
    /// client is non-destructively reattached, up to a rate limit of 2
    /// attempts per minute per session.
    func verifyAndRecoverResize(
        sessionID: UUID,
        expectedSize: PTYSize,
        onRecoveryFailure: (@MainActor (String) -> Void)? = nil
    ) {
        guard let tmuxExecutable = tmuxWrappedSessions[sessionID] else { return }
        let sessionName = TmuxSessionWrapping.sessionName(for: sessionID)
        let probe = tmuxClientProbe
        let policy = resizeVerification
        latestExpectedSizes[sessionID] = expectedSize

        verifyResizeTasks[sessionID]?.cancel()
        verifyResizeTasks[sessionID] = Task { [weak self] in
            let log = Logger(subsystem: "com.niclassslua.flotilla", category: "TerminalResize")
            var lastReported: PTYSize?

            for attempt in 0..<policy.attempts {
                // Doubling backoff — 250, 500, 1000, 2000 ms by default —
                // generous enough that a busy machine is not mistaken for a
                // wedged tmux client.
                try? await Task.sleep(for: policy.baseDelay * (1 << attempt))
                guard !Task.isCancelled,
                      let self,
                      self.latestExpectedSizes[sessionID] == expectedSize
                else { return }

                let reportedSize = await Task.detached(priority: .utility) {
                    probe.clientSize(sessionNamed: sessionName, tmuxExecutable: tmuxExecutable)
                }.value

                guard !Task.isCancelled, self.latestExpectedSizes[sessionID] == expectedSize else { return }

                // No client attached, or the probe failed — that is not
                // evidence of a mismatch, so it is not grounds for a reattach.
                guard let reportedSize else { return }
                lastReported = reportedSize

                if reportedSize == expectedSize {
                    log.notice(
                        "Resize check for \(sessionID): settled at \(reportedSize.cols)x\(reportedSize.rows) after \(attempt + 1) probe(s)"
                    )
                    return
                }
            }

            guard let lastReported, let self else { return }
            log.error(
                "Resize mismatch for \(sessionID): expected \(expectedSize.cols)x\(expectedSize.rows), tmux still reports \(lastReported.cols)x\(lastReported.rows) after \(policy.attempts) probes — triggering reattach recovery"
            )
            guard !Task.isCancelled, self.latestExpectedSizes[sessionID] == expectedSize else { return }
            await self.handleResizeMismatch(sessionID: sessionID, onRecoveryFailure: onRecoveryFailure)
        }
    }

    @MainActor
    private func handleResizeMismatch(
        sessionID: UUID,
        onRecoveryFailure: (@MainActor (String) -> Void)?
    ) async {
        let now = Date()
        let window = now.addingTimeInterval(-60)
        var timestamps = (reattachTimestamps[sessionID] ?? []).filter { $0 > window }
        if timestamps.count >= 2 {
            let errorMsg = "Terminal resize recovery limit reached (2 attempts in 60s) for session \(sessionID)"
            Logger(subsystem: "com.niclassslua.flotilla", category: "TerminalResize").error("\(errorMsg)")
            onRecoveryFailure?(errorMsg)
            return
        }

        timestamps.append(now)
        reattachTimestamps[sessionID] = timestamps

        do {
            if let session = activeSessions[sessionID] {
                Logger(subsystem: "com.niclassslua.flotilla", category: "TerminalResize").notice(
                    "Reattaching session \(sessionID) due to resize mismatch"
                )
                try await reattach(session: session)
            }
        } catch is CancellationError {
            return
        } catch {
            let msg = "Failed to reattach mis-sized session \(sessionID): \(error.localizedDescription)"
            Logger(subsystem: "com.niclassslua.flotilla", category: "TerminalResize").error("\(msg)")
            onRecoveryFailure?(msg)
        }
    }

    private func resolveExecutable(plan: RustLaunchPlan) -> URL? {
        if !plan.configuredPath.isEmpty,
           FileManager.default.isExecutableFile(atPath: plan.configuredPath) {
            return URL(fileURLWithPath: plan.configuredPath)
        }
        return locator.locate(plan.binaryName)
    }

    /// Returns the tmux executable to wrap launches with, or `nil` when the
    /// server is provably not answering clients. Starts Flotilla's non-daemon
    /// tmux server first so TCC can attribute folder access to the app. A
    /// wedged server still falls back to a direct PTY launch. The verdict is
    /// cached briefly so restoring several sessions at launch costs one
    /// probe, not one subprocess per session.
    private func usableTmuxExecutable(for sessionID: UUID) async -> URL? {
        guard let executable = locator.locate("tmux") else { return nil }
        guard await prepareTmuxServer(executable: executable) else {
            if !shuttingDown, starting[sessionID] != nil {
                eventHandler?(.launchedWithoutTmux(sessionID: sessionID))
            }
            return nil
        }
        return executable
    }

    /// Share one readiness check between startup and concurrent launches.
    func prepareTmuxServer() async {
        guard let executable = locator.locate("tmux") else { return }
        _ = await prepareTmuxServer(executable: executable)
    }

    private func prepareTmuxServer(executable: URL) async -> Bool {
        guard !shuttingDown else { return false }
        if let cache = tmuxProbeCache,
           Date().timeIntervalSince(cache.probedAt) < Self.tmuxProbeCacheLifetime {
            return cache.usable
        }
        if let tmuxPreparation { return await tmuxPreparation.value }
        let probe = tmuxServerProbe
        let supervisor = tmuxSupervisor
        let config = tmuxConfig
        let preparation = Task {
            guard await Task.detached(priority: .userInitiated, operation: {
                probe.serverIsUsable(tmuxExecutable: executable)
            }).value else { return false }
            guard await supervisor.ensureRunning(tmuxExecutable: executable) != .unavailable else { return false }
            await RustCoreTmux.setGlobalOptions(tmuxExecutable: executable, config: config)
            return true
        }
        tmuxPreparation = preparation
        let usable = await preparation.value
        tmuxProbeCache = (usable, Date())
        tmuxPreparation = nil
        return usable
    }

    /// Wait for any server boot already in flight so it cannot outlive quit.
    func shutdownTmuxServer() async {
        shuttingDown = true
        _ = await tmuxPreparation?.value
        await tmuxSupervisor.shutdownAsync()
    }

    /// A fresh launch must wait for the old pane, including one from a
    /// previous manager, to be removed before attaching to the same name.
    @discardableResult
    func terminate(sessionID: UUID, includingDetached: Bool = false) async -> Bool {
        starting[sessionID] = nil
        if let stop = stopping[sessionID] {
            return await stop.value
        }
        let wrapped = tmuxWrappedSessions.removeValue(forKey: sessionID)
        let delivery = goalDeliveryTasks[sessionID]
        let client = processes[sessionID]
        stopClient(sessionID: sessionID)
        if includingDetached {
            latestExpectedSizes[sessionID] = nil
            launchStartedAtBySession[sessionID] = nil
        }
        let executable = wrapped ?? (includingDetached ? locator.locate("tmux") : nil)
        let terminator = tmuxTerminator
        let name = TmuxSessionWrapping.sessionName(for: sessionID)
        let stop = Task {
            // The outgoing client may still be about to execute new-session.
            // Wait before killing the pane, and before starting a replacement.
            let deadline = ContinuousClock.now + .seconds(4)
            while client?.isRunning == true {
                guard ContinuousClock.now < deadline else { return false }
                try? await Task.sleep(for: .milliseconds(20))
            }
            _ = await delivery?.result
            guard let executable else { return true }
            return await Task.detached(priority: .utility) {
                if terminator.killSession(named: name, tmuxExecutable: executable) { return true }
                return terminator.killSession(named: name, tmuxExecutable: executable)
            }.value
        }
        stopping[sessionID] = stop
        let stopped = await stop.value
        stopping[sessionID] = nil
        return stopped
    }

    /// Stops the attached client and drops per-session bookkeeping, leaving
    /// the server-side tmux session to the caller.
    private func stopClient(sessionID: UUID) {
        activeSessions[sessionID] = nil
        verifyResizeTasks[sessionID]?.cancel()
        verifyResizeTasks[sessionID] = nil
        goalDeliveryTasks[sessionID]?.cancel()
        goalDeliveryTasks[sessionID] = nil
        reattachTimestamps[sessionID] = nil

        if let process = processes[sessionID], process.isRunning {
            intentionallyTerminating.insert(sessionID)
            process.terminate()
        } else {
            intentionallyTerminating.remove(sessionID)
        }
        // Do NOT remove processes[sessionID] here — the process's
        // terminationHandler will clear it once the exit callback fires.
    }

}
