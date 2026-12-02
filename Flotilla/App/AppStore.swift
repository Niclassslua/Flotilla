import Foundation
import Observation
import os
import SessionKit
import GitKit
import ProcessKit
import TerminalKit
import SettingsKit
import HooksKit
import PersistenceKit

@Observable
@MainActor
final class AppStore {
    private(set) var projects: [Project] = []
    private(set) var sessions: [Session] = []
    let kanbanStore: KanbanStore
    var kanbanBoards: [KanbanBoard] { kanbanStore.kanbanBoards }
    var selectedSessionID: UUID?
    var selectedProjectID: UUID?
    var selectedKanbanBoardID: UUID? {
        get { kanbanStore.selectedKanbanBoardID }
        set { kanbanStore.selectedKanbanBoardID = newValue }
    }
    var lastCreationError: String?
    var lastOperationError: String?
    /// Called once per clean process exit (never on `.crashed`), after the
    /// session's status has landed on `.readyForReview` — the app layer
    /// decides whether/how to notify from here, so this stays a plain
    /// closure rather than pulling a notification dependency into AppStore.
    var onSessionFinished: ((Session) -> Void)?
    /// Fires when a session's agent changes under it, so status observation can
    /// be rebuilt against the new agent. Hook event schemas differ per agent and
    /// a `RustHookTailer` binds to one for its lifetime, so a tailer that
    /// outlives the change parses the new agent's output against the old
    /// agent's format. Same plain-closure rationale as `onSessionFinished`.
    var onAgentChanged: ((UUID) -> Void)?
    /// Fires right after `RustCoreHooks.prepareHooks` and before process launch
    /// so `HookCoordinator` can arm the Rust tailer from the exact start offset.
    var onHooksPrepared: ((UUID, RustHookTailStart) -> Void)?

    let repository: SessionRepository
    let gitService: GitServiceProtocol
    let ghService: GhServiceProtocol?
    let diffStatStore: DiffStatStore
    /// GitHub CI for every worktree session's branch. Started by the app, not
    /// here, so tests and UI-test launches never reach the network.
    let ciStatusStore: CIStatusStore
    /// Home's permission-ask log. In-memory and thrown away if construction
    /// somehow fails — the widget going blank is a much smaller problem than
    /// a launch-blocking crash over an optional log.
    let permissionLogStore: PermissionLogStore
    /// Records and resolves which agent session made each commit.
    let commitAttribution: CommitAttributionService
    private let processManager: SessionProcessManager
    /// A closure, not a frozen value, so a Settings change to the worktree
    /// base directory takes effect on the very next session creation
    /// without needing to relaunch the app.
    private let worktreeBaseDirectoryProvider: () -> URL
    /// Provides the current `AppSettings` snapshot for features that need
    /// to consult user preferences at runtime (agent-managed worktree naming,
    /// agent-managed session titles). Same closure-not-frozen-value rationale
    /// as `worktreeBaseDirectoryProvider`.
    private let settingsProvider: () -> AppSettings
    private let nameGenerator: (any SessionNameGenerating)?
    private let supportDirectory: URL
    private let worktreePlanner = WorktreePlanner()
    var namingSource: SessionNamingSource { settingsProvider().sessionDefaults.namingSource }
    /// Legality is decided by the Rust core (docs/rust-core.md, M1).
    private let statusMachine = SessionStatusMachine.rustCore
    private let metadataMonitor: SessionMetadataMonitor
    private let handoffService: HandoffService
    /// Sessions whose handoff destination has not yet proved it can run.
    @ObservationIgnored
    private var handoffProbation: Set<UUID> = []
    @ObservationIgnored
    private var lifecycleOperations: Set<UUID> = []
    @ObservationIgnored
    private(set) var restorationTask: Task<Void, Never>?
    let corePilot: (any CorePilotDriving)?

    private func beginLifecycleOperation(_ sessionID: UUID) -> Bool {
        guard lifecycleOperations.insert(sessionID).inserted else {
            lastOperationError = "This session is already changing its running agent."
            return false
        }
        return true
    }

    private func containsSession(_ sessionID: UUID) -> Bool {
        sessions.contains { $0.id == sessionID }
    }

    @ObservationIgnored
    private var sessionResumeStarts: [UUID: Date] = [:]
    @ObservationIgnored
    private var sessionResumeRetried: Set<UUID> = []
    @ObservationIgnored
    private var liveIdentityReported: Set<UUID> = []
    @ObservationIgnored
    private var titleResolvedSessions: Set<UUID> = []
    /// Agents that exited inside a pane tmux kept open. Tied to the client
    /// process that was attached at the time, so any relaunch — restart,
    /// handoff, reattach — retires the entry without explicit bookkeeping.
    private var agentExits: [UUID: AgentExitRecord] = [:]

    private struct AgentExitRecord {
        weak var process: (any PTYProcessProtocol)?
        let exit: TmuxPaneExit
        var isOutputRevealed = false
    }

    init(
        repository: SessionRepository,
        gitService: GitServiceProtocol,
        ghService: GhServiceProtocol? = nil,
        processManager: SessionProcessManager,
        worktreeBaseDirectoryProvider: @escaping () -> URL,
        settingsProvider: @escaping () -> AppSettings = { AppSettings() },
        nameGenerator: (any SessionNameGenerating)? = nil,
        metadataMonitor: SessionMetadataMonitor = SessionMetadataMonitor(),
        handoffService: HandoffService? = nil,
        supportDirectory: URL = TmuxSessionWrapping.defaultSupportDirectory(),
        permissionLogStore: PermissionLogStore? = nil,
        corePilot: (any CorePilotDriving)? = nil
    ) {
        self.corePilot = corePilot
        self.metadataMonitor = metadataMonitor
        self.handoffService = handoffService ?? HandoffService(processManager: processManager)
        self.repository = repository
        self.kanbanStore = KanbanStore(repository: repository)
        self.gitService = gitService
        self.ghService = ghService
        self.diffStatStore = DiffStatStore(gitService: gitService)
        self.ciStatusStore = CIStatusStore(ghService: ghService)
        self.permissionLogStore = permissionLogStore ?? Self.makePermissionLogStore(supportDirectory: supportDirectory)
        self.processManager = processManager
        self.worktreeBaseDirectoryProvider = worktreeBaseDirectoryProvider
        self.settingsProvider = settingsProvider
        self.nameGenerator = nameGenerator
        self.supportDirectory = supportDirectory
        let commitAttribution = CommitAttributionService(
            repository: repository,
            gitService: gitService,
            settingsProvider: settingsProvider,
            supportDirectory: Self.commitAttributionSupportDirectory()
        )
        self.commitAttribution = commitAttribution
        commitAttribution.startIngesting()
        processManager.commitAttributionEnvironment = { session, base in
            commitAttribution.environment(for: session, base: base)
        }
        processManager.onHooksPrepared = { [weak self] sessionID, start in
            self?.onHooksPrepared?(sessionID, start)
        }
        processManager.eventHandler = { [weak self] event in
            self?.handleProcessEvent(event)
        }
        if let corePilot {
            corePilot.attach(to: self)
        } else if reload() {
            let initialSessionIDs = sessions.map(\.id)
            restorationTask = Task { [weak self] in
                await self?.restoreSessions(initialSessionIDs)
            }
        }
        loadKanbanBoards()
        ciStatusStore.sessions = { [weak self] in self?.sessions ?? [] }
        ciStatusStore.showsCIBeforeSessionCommits = { settingsProvider().git.showCIBeforeSessionCommits }
        ciStatusStore.deliver = { [weak self] prompt, sessionID in
            try await self?.deliverMessage(prompt, to: sessionID)
        }
    }

    /// Disk-backed under the app's support directory in normal use; an
    /// in-memory fallback if that somehow can't be created, matching how
    /// `AppEnvironment` degrades the session repository itself.
    private static func makePermissionLogStore(supportDirectory: URL) -> PermissionLogStore {
        let path = supportDirectory.appendingPathComponent("permissions.sqlite")
        if let store = try? PermissionLogStore(path: path) {
            try? store.pruneExpired()
            return store
        }
        return (try? PermissionLogStore()) ?? {
            preconditionFailure("PermissionLogStore: in-memory construction cannot fail")
        }()
    }

    /// The literal home directory (`FileManager.default.homeDirectoryForCurrentUser`)
    /// must never be handed to an agent CLI subprocess as its working
    /// directory: the CLI does its own startup scan of that directory for
    /// project context, and since `Desktop`/`Downloads`/`Music`/`Pictures`/
    /// `Movies` are direct children of home, that scan walks straight into
    /// every TCC-protected folder — triggering "Allow access" system prompts
    /// attributed to Flotilla, invisible to any of Flotilla's own file-scan
    /// logging since the read happens inside the child process. A dedicated
    /// subdirectory keeps a "General Session" (no project folder) usable
    /// without ever exposing those folders to the CLI's own file walk.
    /// UI and unit tests launch sessions against fixture data; their payloads
    /// and spools must never mix with the real app's.
    private static func commitAttributionSupportDirectory() -> URL {
        if ProcessInfo.processInfo.environment["UI_TESTING"] == "1" || NSClassFromString("XCTestCase") != nil {
            return FileManager.default.temporaryDirectory
                .appendingPathComponent("flotilla-test-support-\(ProcessInfo.processInfo.processIdentifier)", isDirectory: true)
        }
        return TmuxSessionWrapping.defaultSupportDirectory()
    }

    private static func generalSessionWorkingDirectory() -> URL {
        if ProcessInfo.processInfo.environment["UI_TESTING"] == "1" {
            let directory = URL(fileURLWithPath: "/tmp/flotilla-uitest-general-session")
            try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            return directory
        }
        let directory = FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent(".flotilla", isDirectory: true)
            .appendingPathComponent("general-session", isDirectory: true)
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        return directory
    }

    @discardableResult
    func reload() -> Bool {
        if let corePilot {
            return corePilot.refreshSnapshot(in: self)
        }
        do {
            let loaded = try repository.loadAll()
            projects = loaded.projects
            sessions = loaded.sessions
        } catch {
            lastOperationError = "Session data could not be loaded: \(error.localizedDescription)"
            return false
        }
        return true
    }

    /// Launch-time recovery only. Refreshing saved data never starts processes.
    private func restoreSessions(_ initialSessionIDs: [UUID]) async {
        // One-time migration: sessions created before the fix above have the
        // raw home directory persisted as their working directory. Redirect
        // them to the safe scratch directory before their process restarts,
        // rather than only fixing newly-created sessions.
        let rawHomeDirectory = FileManager.default.homeDirectoryForCurrentUser.standardizedFileURL
        for index in sessions.indices where sessions[index].workingDirectory.standardizedFileURL == rawHomeDirectory {
            sessions[index].workingDirectory = Self.generalSessionWorkingDirectory()
            try? repository.save(mergingLiveScrollback(sessions[index]))
        }

        // Handoff recovery: resolve or resume probation for any sessions
        // that were in flight when Flotilla previously quit or crashed.
        // Same window as live settle — `HandoffService.probationWindow`.
        let now = Date()
        let probationWindowSeconds = handoffService.probationWindowSeconds
        for index in sessions.indices where sessions[index].pendingHandoff != nil {
            let pending = sessions[index].pendingHandoff!
            let elapsed = now.timeIntervalSince(pending.startedAt)
            if elapsed >= probationWindowSeconds || sessions[index].status == .readyForReview {
                let settled = handoffService.finalize(sessions[index])
                sessions[index] = settled
                try? repository.save(mergingLiveScrollback(settled))
            } else {
                let remaining = max(0.1, probationWindowSeconds - elapsed)
                handoffProbation.insert(sessions[index].id)
                scheduleHandoffSettlement(sessionID: sessions[index].id, afterSeconds: remaining)
            }
        }

        // A session with no status yet (never observed) is restarted like any
        // other live session. A crashed one is left alone, and so is a
        // Ready for Review one: its agent's turn already ended cleanly, there
        // is nothing to resume, and silently starting a fresh process out
        // from under a diff someone may be mid-review of would be exactly
        // the surprise `SessionReviewViewModel.isStale` exists to avoid —
        // the agent resuming is meant to be a visible, deliberate event.
        await processManager.prepareTmuxServer()
        guard !Task.isCancelled else { return }
        if let orphanWarning = processManager.tmuxServerOrphanWarning {
            lastOperationError = orphanWarning
        }
        await processManager.reapOrphanTmuxSessions { [weak self] in
            Set(self?.sessions.map(\.id) ?? [])
        }

        for id in initialSessionIDs {
            guard !Task.isCancelled else { return }
            guard let session = sessions.first(where: { $0.id == id }),
                  !session.isUnreadable,
                  Self.shouldAutoRestore(session.status),
                  processManager.process(for: id) == nil,
                  lifecycleOperations.insert(id).inserted else { continue }
            defer { lifecycleOperations.remove(id) }
            await restoreSession(session)
        }
    }

    private func restoreSession(_ session: Session) async {
        let id = session.id
        if session.agentSessionID != nil { sessionResumeStarts[id] = Date() }
        do {
            try await processManager.start(session: session, deliverGoal: false)
        } catch {
            guard let index = sessions.firstIndex(where: { $0.id == id }), !Task.isCancelled else { return }
            if sessions[index].pendingHandoff != nil {
                await handleHandoffTermination(sessionID: id, exitCode: 1)
                return
            }
            let failureKind = Self.classifyRestoreLaunchError(error)
            if RustCoreSessionLifecycle.canRetryRestoreError(failureKind),
               sessions[index].agentSessionID != nil {
                sessions[index].agentSessionID = nil
                try? repository.save(mergingLiveScrollback(sessions[index]))
                do {
                    try await processManager.start(session: sessions[index], deliverGoal: false)
                    lastOperationError = "Previous conversation could not be restored — starting a fresh context."
                    scheduleTitleSync(forSessionID: id)
                    return
                } catch {
                    // Report the failed restore below.
                }
            }
            guard let currentIndex = sessions.firstIndex(where: { $0.id == id }), !Task.isCancelled else { return }
            sessions[currentIndex] = transition(sessions[currentIndex], to: .crashed, origin: .restoreFailed)
            try? repository.save(mergingLiveScrollback(sessions[currentIndex]))
            lastOperationError = error.localizedDescription
        }
    }

    private static func classifyRestoreLaunchError(_ error: Error) -> RustCoreRestoreFailureKind {
        if error is CancellationError { return .cancelled }
        switch error as? SessionProcessManager.LaunchError {
        case .executableNotFound: return .binaryMissing
        case .folderAccessDenied: return .folderAccessDenied
        case .failedToStart: return .ptyStartFailed
        case .conversationAlreadyActive: return .conversationAlreadyActive
        case nil: return .otherCrash
        }
    }

    /// Whether a restored session's process should be started back up
    /// automatically on launch. Only a session that could still be mid-turn —
    /// unobserved, working, or blocked on input — qualifies; `.crashed` is
    /// already known dead, and `.readyForReview` has already finished its
    /// turn cleanly and is parked for a human, not for the agent.
    private static func shouldAutoRestore(_ status: SessionStatus?) -> Bool {
        switch status {
        case nil, .working, .waitingForInput: true
        case .readyForReview, .crashed: false
        }
    }

    func createKanbanBoard(_ board: KanbanBoard) throws {
        try kanbanStore.create(board)
    }

    func loadKanbanBoards() {
        performBoardOperation { kanbanStore.load(projects: projects) }
    }

    var selectedKanbanBoard: KanbanBoard? { kanbanStore.selectedKanbanBoard }

    func selectKanbanBoard(_ boardID: UUID) { kanbanStore.selectKanbanBoard(boardID) }

    func selectKanbanBoard(forProject projectID: UUID?) {
        kanbanStore.selectKanbanBoard(forProject: projectID)
    }

    func saveKanbanBoard(_ board: KanbanBoard) {
        performBoardOperation { kanbanStore.save(board) }
    }

    func updateKanbanBoardColumnMode(_ mode: KanbanColumnMode) {
        performBoardOperation { kanbanStore.updateKanbanBoardColumnMode(mode) }
    }

    func updateKanbanCardOrder(_ cardOrder: [String: Int]) {
        performBoardOperation { kanbanStore.updateKanbanCardOrder(cardOrder) }
    }

    private func performBoardOperation(_ operation: () -> Void) {
        kanbanStore.lastOperationError = nil
        operation()
        if let error = kanbanStore.lastOperationError { lastOperationError = error }
    }

    func moveSessionToColumn(sessionID: UUID, columnID: UUID) {
        guard let sessionIndex = sessions.firstIndex(where: { $0.id == sessionID }),
              var board = selectedKanbanBoard else { return }

        // Update session
        var session = sessions[sessionIndex]
        if board.columnMode == .custom {
            session.kanbanColumnID = columnID
        }
        sessions[sessionIndex] = session
        do {
            try repository.save(mergingLiveScrollback(session))
        } catch {
            lastOperationError = "Session could not be saved: \(error.localizedDescription)"
        }

        // Update board card order - assign next available position in the column
        // Count sessions already in this column (excluding the one being moved)
        var cardOrder = board.cardOrder
        _ = board.customColumns.first(where: { $0.id == columnID })
        let existingInColumn = sessions.filter { s in
            s.kanbanColumnID == columnID && s.id != sessionID
        }
        let nextOrder = existingInColumn.count
        cardOrder[sessionID.uuidString] = nextOrder
        board.cardOrder = cardOrder
        board.updatedAt = Date()
        saveKanbanBoard(board)
    }

    func moveSessionToStatus(sessionID: UUID, status: SessionStatus) {
        guard let sessionIndex = sessions.firstIndex(where: { $0.id == sessionID }) else { return }
        var session = sessions[sessionIndex]
        session = transition(session, to: status, origin: .boardMove)
        sessions[sessionIndex] = session
        do {
            try repository.save(mergingLiveScrollback(session))
        } catch {
            lastOperationError = "Session could not be saved: \(error.localizedDescription)"
        }
    }

    func moveSessionToAgent(sessionID: UUID, agent: AgentKind) async {
        guard let sessionIndex = sessions.firstIndex(where: { $0.id == sessionID }),
              beginLifecycleOperation(sessionID) else { return }
        defer { lifecycleOperations.remove(sessionID) }
        var session = sessions[sessionIndex]
        session.agent = agent
        sessions[sessionIndex] = session
        do {
            try repository.save(mergingLiveScrollback(session))
        } catch {
            lastOperationError = "Session could not be saved: \(error.localizedDescription)"
        }
        // Restart with new agent
        await restart(sessionID: sessionID)
    }

    func moveSessionToWorkflowStage(sessionID: UUID, stage: WorkflowStage) {
        guard let sessionIndex = sessions.firstIndex(where: { $0.id == sessionID }) else { return }
        var session = sessions[sessionIndex]
        session.workflowStage = stage
        sessions[sessionIndex] = session
        do {
            try repository.save(mergingLiveScrollback(session))
        } catch {
            lastOperationError = "Session could not be saved: \(error.localizedDescription)"
        }
    }

    func getColumnsForBoard(_ board: KanbanBoard) -> [KanbanColumn] {
        kanbanStore.getColumnsForBoard(board)
    }

    func getSessionsForColumn(_ column: KanbanColumn, board: KanbanBoard) -> [Session] {
        kanbanStore.getSessionsForColumn(column, board: board, sessions: sessions)
    }

    /// The live process backing a session, if one has been started.
    func process(for sessionID: UUID) -> PTYProcessProtocol? {
        if let corePilot {
            return corePilot.process(for: sessionID)
        }
        return processManager.process(for: sessionID)
    }

    func applyCoreSnapshot(projects: [Project], sessions: [Session]) {
        self.projects = projects
        self.sessions = sessions
    }

    func isLaunching(_ sessionID: UUID) -> Bool {
        processManager.isLaunching(sessionID: sessionID)
    }

    func hookTailStart(for sessionID: UUID) -> RustHookTailStart {
        processManager.hookTailStarts[sessionID] ?? RustHookTailStart()
    }

    /// How this session's agent exited, while its dead pane is still what
    /// the terminal shows. `nil` while the agent is running.
    func agentExit(for sessionID: UUID) -> TmuxPaneExit? {
        currentAgentExitRecord(for: sessionID)?.exit
    }

    /// Whether the user dismissed the exit screen to read the output under it.
    func isAgentExitOutputRevealed(for sessionID: UUID) -> Bool {
        currentAgentExitRecord(for: sessionID)?.isOutputRevealed ?? false
    }

    func revealAgentExitOutput(for sessionID: UUID) {
        guard currentAgentExitRecord(for: sessionID) != nil else { return }
        agentExits[sessionID]?.isOutputRevealed = true
    }

    private func currentAgentExitRecord(for sessionID: UUID) -> AgentExitRecord? {
        guard let record = agentExits[sessionID],
              let process = processManager.process(for: sessionID),
              process === record.process else { return nil }
        return record
    }

    /// Checks with tmux whether the agent behind a screen that *looks*
    /// exited really is, and if so settles the session as its exit code
    /// says. Returns whether it was confirmed; an unconfirmed hint (the
    /// banner text quoted in a transcript, a session outside tmux) leaves
    /// the caller to treat the screen as an ordinary observation.
    func confirmAgentExit(sessionID: UUID) async -> Bool {
        guard let process = processManager.process(for: sessionID) else { return false }
        if currentAgentExitRecord(for: sessionID) != nil { return true }
        guard let exit = await processManager.deadPaneExit(for: sessionID),
              processManager.process(for: sessionID) === process else { return false }
        agentExits[sessionID] = AgentExitRecord(process: process, exit: exit)
        applyObservedStatus(
            exit.succeeded ? .readyForReview : .crashed,
            origin: .agentPaneExit(exit),
            toSessionID: sessionID
        )
        if exit.succeeded, let session = sessions.first(where: { $0.id == sessionID }) {
            onSessionFinished?(session)
        }
        return true
    }

    /// Delivers a message to a running session's agent and returns only after
    /// the reliable tmux submission path succeeds.
    func deliverMessage(_ text: String, to sessionID: UUID) async throws {
        if let corePilot {
            try await corePilot.deliverMessage(text, to: sessionID)
            return
        }
        try await processManager.deliverMessage(text, to: sessionID)
    }

    /// Seeds the same permission-prompt state the observation pipeline would
    /// produce, then echoes the prompt into the mock terminal for UI
    /// automation. This is unavailable outside an explicit UI-testing launch
    /// and never touches production processes.
    func simulateWaitingPromptForUITesting(sessionTitle: String) {
        #if DEBUG
        let isUITesting = ProcessInfo.processInfo.environment["UI_TESTING"] == "1"
        #else
        let isUITesting = false
        #endif
        guard isUITesting,
              let session = sessions.first(where: { $0.title == sessionTitle }),
              let process = processManager.process(for: session.id) as? MockPTYProcess else { return }
        applyObservedStatus(
            .waitingForInput,
            waitingReason: .permission,
            origin: .uiTestFixture,
            toSessionID: session.id
        )
        process.simulateOutput("Do you want to continue? (y/n) ")
    }

    /// Seeds a session with `.crashed` status and a mock process that
    /// will immediately terminate on restart, allowing UI tests to exercise
    /// the restart button flow end-to-end. Only available under `UI_TESTING=1`.
    func simulateCrashedSessionForUITesting(sessionTitle: String) {
        #if DEBUG
        let isUITesting = ProcessInfo.processInfo.environment["UI_TESTING"] == "1"
        #else
        let isUITesting = false
        #endif
        guard isUITesting,
              let index = sessions.firstIndex(where: { $0.title == sessionTitle }) else { return }
        // Mark as crashed so the UI shows the restart affordance
        sessions[index] = transition(sessions[index], to: .crashed, origin: .uiTestFixture)
        // Replace the mock process with one that simulates a crash on start
        if let process = processManager.process(for: sessions[index].id) as? MockPTYProcess {
            process.simulateCrash()
        }
        do {
            try repository.save(mergingLiveScrollback(sessions[index]))
        } catch {
            lastOperationError = error.localizedDescription
        }
    }

    /// Puts a session into the state a real agent exit inside tmux produces —
    /// the client still attached, the exit recorded against it — without a
    /// tmux server. Only available under `UI_TESTING=1`.
    func simulateAgentExitForUITesting(sessionTitle: String) {
        #if DEBUG
        let isUITesting = ProcessInfo.processInfo.environment["UI_TESTING"] == "1"
        #else
        let isUITesting = false
        #endif
        guard isUITesting,
              let session = sessions.first(where: { $0.title == sessionTitle }),
              let process = processManager.process(for: session.id) else { return }
        let exit = TmuxPaneExit.status(1)
        agentExits[session.id] = AgentExitRecord(process: process, exit: exit)
        applyObservedStatus(.crashed, origin: .uiTestFixture, toSessionID: session.id)
    }

    /// Applies a status observed by `HookCoordinator`, going through
    /// `SessionStatusMachine` so illegal transitions (e.g. a heuristic
    /// false-positive after the session already finished) are ignored
    /// rather than corrupting state.
    /// The terminal output captured from tmux for this session.
    func scrollback(for sessionID: UUID) -> Data {
        sessions.first(where: { $0.id == sessionID })?.terminalScrollback ?? Data()
    }

    private func mergingLiveScrollback(_ session: Session) -> Session {
        session
    }

    /// `SessionStatusMachine.transition` with a trace line attached, so every
    /// status a session takes — and every one it was asked to take and
    /// refused — is explained in the log by whatever caused it. Direct calls
    /// to the machine bypass the trace and should not exist in this type.
    private func transition(
        _ session: Session,
        to status: SessionStatus,
        origin: SessionStatusOrigin
    ) -> Session {
        let updated = statusMachine.transition(session, to: status)
        if updated.status == session.status {
            SessionStatusTrace.ignored(
                sessionID: session.id,
                title: session.title,
                current: session.status,
                currentReason: session.waitingReason,
                requested: status,
                origin: origin,
                detail: session.status == status
                    ? "already in that status"
                    : "SessionStatusMachine refused the transition"
            )
        } else {
            SessionStatusTrace.applied(
                sessionID: session.id,
                title: session.title,
                from: session.status,
                fromReason: session.waitingReason,
                to: status,
                toReason: updated.waitingReason,
                origin: origin
            )
        }
        return updated
    }

    func applyObservedStatus(
        _ status: SessionStatus,
        waitingReason: SessionWaitingReason? = nil,
        origin: SessionStatusOrigin = .unattributed,
        toSessionID sessionID: UUID
    ) {
        guard let index = sessions.firstIndex(where: { $0.id == sessionID }) else { return }
        let current = sessions[index]
        let resolvedWaitingReason = status == .waitingForInput
            ? (waitingReason ?? current.waitingReason)
            : nil
        // Observed status is a level, not an edge: the observer re-reports
        // `.working` for every chunk a streaming agent produces. Filtering
        // no-ops here keeps them out of the machine, which treats a
        // self-transition as illegal and logs each one.
        guard current.status != status || current.waitingReason != resolvedWaitingReason else { return }

        var updated: Session
        if current.status == status {
            updated = current
            updated.waitingReason = resolvedWaitingReason
            updated.lastActiveAt = Date()
        } else {
            updated = statusMachine.transition(current, to: status)
            guard updated.status != current.status else {
                SessionStatusTrace.ignored(
                    sessionID: current.id,
                    title: current.title,
                    current: current.status,
                    currentReason: current.waitingReason,
                    requested: status,
                    origin: origin,
                    detail: "SessionStatusMachine refused the transition"
                )
                return
            }
            updated.waitingReason = resolvedWaitingReason
        }
        SessionStatusTrace.applied(
            sessionID: current.id,
            title: current.title,
            from: current.status,
            fromReason: current.waitingReason,
            to: updated.status ?? status,
            toReason: updated.waitingReason,
            origin: origin
        )
        sessions[index] = updated
        do {
            try repository.save(mergingLiveScrollback(updated))
        } catch {
            lastOperationError = "Session status could not be saved: \(error.localizedDescription)"
        }
    }

    /// Asynchronously queries the active agent's native storage/API for an
    /// auto-generated session title and session ID, applying both if found.
    func syncAgentSessionMetadata(forSessionID sessionID: UUID) async {
        guard let session = sessions.first(where: { $0.id == sessionID }) else { return }
        let generation = metadataMonitor.generation(for: sessionID)
        let launchStartedAt = processManager.launchStartedAt(for: sessionID)
        if let discovered = await metadataMonitor.discover(
            session,
            supportDirectory: supportDirectory,
            launchStartedAt: launchStartedAt
        ) {
            guard metadataMonitor.isCurrent(generation, for: sessionID),
                  sessions.contains(where: { $0.id == sessionID }) else { return }
            // Pin the discovered native session ID before title guards.
            //
            // Never take one another session already holds: discovery for an
            // agent that records no working directory is an association by
            // launch time, and two sessions must not end up resuming the same
            // conversation — which would have them append to one history and
            // fork it.
            if let index = sessions.firstIndex(where: { $0.id == sessionID }),
               sessions[index].agentSessionID == nil || sessions[index].agentSessionID?.isEmpty == true,
               !sessions.contains(where: { $0.id != sessionID && $0.agentSessionID == discovered.id }) {
                sessions[index].agentSessionID = discovered.id
                try? repository.save(mergingLiveScrollback(sessions[index]))
            }

            // Apple Intelligence and our agent setup-step titles are authoritative.
            // A native title discovered later must not clobber them and create
            // a title/worktree mismatch.
            guard settingsProvider().sessionDefaults.namingSource == .promptDerived else {
                titleResolvedSessions.insert(sessionID)
                return
            }
            // So is an issue's title: the session and its branch are named after it.
            guard session.linkedIssue == nil else {
                titleResolvedSessions.insert(sessionID)
                return
            }

            let discoveredTitle = discovered.title.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !discoveredTitle.isEmpty else { return }
            guard !discoveredTitle.contains("\n"), discoveredTitle.count <= 120 else { return }
            guard !discoveredTitle.hasPrefix("New session - ") else { return }
            syncDiscoveredTitle(discoveredTitle, toSessionID: sessionID)
            titleResolvedSessions.insert(sessionID)
        }
    }

    /// Follows the agent onto the conversation its process reports being in.
    ///
    /// Claude starts a new conversation id on `/clear` and on a fork; a
    /// relaunch must resume that one, not the conversation the user left.
    /// Like discovery, an id another session already holds is never taken —
    /// two sessions resuming one conversation would fork its history.
    func adoptAgentSessionID(_ nativeSessionID: String, forSessionID sessionID: UUID) {
        liveIdentityReported.insert(sessionID)
        guard let index = sessions.firstIndex(where: { $0.id == sessionID }),
              sessions[index].agentSessionID != nativeSessionID,
              !sessions.contains(where: { $0.id != sessionID && $0.agentSessionID == nativeSessionID })
        else { return }
        sessions[index].agentSessionID = nativeSessionID
        try? repository.save(mergingLiveScrollback(sessions[index]))
    }

    /// Backwards-compatible forwarder
    func syncAgentTitle(forSessionID sessionID: UUID) async {
        await syncAgentSessionMetadata(forSessionID: sessionID)
    }

    func scheduleTitleSync(forSessionID sessionID: UUID) {
        metadataMonitor.startDiscovery(
            for: sessionID,
            isActive: { [weak self] in
                self?.isSessionActive(sessionID) ?? false
            },
            shouldContinue: { [weak self] in
                guard let self, let session = self.sessions.first(where: { $0.id == sessionID }) else {
                    return false
                }
                return RustCoreSessionLifecycle.shouldContinueMetadataDiscovery(
                    hasAgentSessionID: session.agentSessionID?.isEmpty == false,
                    hasResolvedTitle: self.titleResolvedSessions.contains(sessionID),
                    identityReportedLive: self.liveIdentityReported.contains(sessionID),
                    sessionIsActive: self.isSessionActive(sessionID)
                )
            },
            refresh: { [weak self] in
                await self?.syncAgentSessionMetadata(forSessionID: sessionID)
            }
        )
    }

    /// Whether a session is still in a state where its agent process is
    /// expected to be doing (or about to do) work — used to decide when a
    /// background poll loop should keep waiting versus give up.
    private func isSessionActive(_ sessionID: UUID) -> Bool {
        guard let session = sessions.first(where: { $0.id == sessionID }) else { return false }
        return session.status == .working
            || session.status == .waitingForInput
            || session.status == nil
    }

    /// Updates a session's title from discovered agent metadata.
    func syncDiscoveredTitle(_ title: String, toSessionID sessionID: UUID) {
        guard let index = sessions.firstIndex(where: { $0.id == sessionID }) else { return }
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, sessions[index].title != trimmed else { return }
        sessions[index].title = trimmed
        do {
            try repository.save(mergingLiveScrollback(sessions[index]))
        } catch {
            lastOperationError = "Session title could not be saved: \(error.localizedDescription)"
        }
    }

    /// Renames a session and persists the update.
    func renameSession(sessionID: UUID, newTitle: String) {
        syncDiscoveredTitle(newTitle, toSessionID: sessionID)
    }

    /// Keeps persisted worktree metadata aligned when the user checks out a
    /// different branch from the session Git sidebar. Main-checkout sessions
    /// deliberately have no `WorktreeInfo`; their current branch remains Git
    /// state rather than being duplicated in the session record.
    func updateSessionBranch(sessionID: UUID, branchName: String) {
        guard let index = sessions.firstIndex(where: { $0.id == sessionID }),
              var worktree = sessions[index].worktree,
              worktree.branchName != branchName else { return }
        worktree.branchName = branchName
        sessions[index].worktree = worktree
        do {
            try repository.save(mergingLiveScrollback(sessions[index]))
        } catch {
            lastOperationError = "Session branch could not be saved: \(error.localizedDescription)"
        }
    }

    // MARK: - Agent self-report

    private func monitorSelfReport(sessionID: UUID, descriptorPath: URL, wantsWorktree: Bool, projectFolder: URL?) {
        metadataMonitor.startSelfReport(
            for: sessionID, path: descriptorPath, wantsWorktree: wantsWorktree,
            exists: { [weak self] in self?.sessions.contains(where: { $0.id == sessionID }) ?? false },
            isActive: { [weak self] in self?.isSessionActive(sessionID) ?? false },
            fallback: { [weak self] in
                await self?.fallBackToAppManagedWorktree(sessionID: sessionID, projectFolder: projectFolder)
            },
            apply: { [weak self] descriptor, fallback in
                await self?.applySelfReport(descriptor, sessionID: sessionID, projectFolder: projectFolder, replacing: fallback)
            }
        )
    }

    /// Applies a (possibly late-arriving) self-report descriptor. When a
    /// `replacing` fallback worktree is passed, it's removed so the
    /// agent-reported worktree becomes the session's only one, and the
    /// fallback's warning is cleared since the situation it described has
    /// now resolved itself. The process is never terminated here — fallback
    /// never rewrites cwd, so the agent was never running in the stopgap.
    private func applySelfReport(
        _ descriptor: AgentSelfReportDescriptor,
        sessionID: UUID,
        projectFolder: URL?,
        replacing fallbackWorktree: WorktreeInfo?
    ) async {
        let generation = metadataMonitor.generation(for: sessionID)

        // Validate agent-reported worktree against registered secondary worktrees
        var validatedWorktree: WorktreeInfo?
        if let branch = descriptor.branch,
           let worktreePathString = descriptor.worktreePath,
           let projectFolder {
            let worktreePath = URL(fileURLWithPath: worktreePathString)
            let canonicalWorktree = worktreePath.standardized.resolvingSymlinksInPath()
            let canonicalProject = projectFolder.standardized.resolvingSymlinksInPath()

            // Disallow root, project folder itself, or ancestor of project
            if canonicalWorktree.path != "/",
               canonicalWorktree.path != canonicalProject.path,
               !canonicalProject.path.hasPrefix(canonicalWorktree.path + "/") {
                if let worktrees = try? await gitService.listWorktrees(at: projectFolder),
                   let matching = worktrees.first(where: {
                       !$0.isMainWorktree && $0.path.standardized.resolvingSymlinksInPath().path == canonicalWorktree.path
                   }) {
                    let resolvedBranch = branch.isEmpty ? matching.branch : branch
                    validatedWorktree = WorktreeInfo(
                        branchName: resolvedBranch,
                        worktreePath: matching.path,
                        baseCheckoutPath: projectFolder
                    )
                }
            }
        }

        // Cancel/generation before any git destroy — restart/delete can race
        // a task already past the await in listWorktrees above.
        guard metadataMonitor.isCurrent(generation, for: sessionID),
              sessions.contains(where: { $0.id == sessionID }) else { return }

        if let fallbackWorktree, validatedWorktree != nil {
            try? await gitService.removeWorktree(
                at: fallbackWorktree.worktreePath,
                in: fallbackWorktree.baseCheckoutPath,
                branch: fallbackWorktree.branchName,
                deleteBranch: true
            )
            guard metadataMonitor.isCurrent(generation, for: sessionID),
                  sessions.contains(where: { $0.id == sessionID }) else { return }
            if lastOperationError == Self.fallbackWarning {
                lastOperationError = nil
            }
        }

        guard let index = sessions.firstIndex(where: { $0.id == sessionID }) else { return }

        // Apply title (same guards syncAgentSessionMetadata already applies).
        if let reportedTitle = descriptor.title {
            let trimmed = reportedTitle.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty, !trimmed.contains("\n"), trimmed.count <= 120, sessions[index].title != trimmed {
                sessions[index].title = trimmed
            }
        }

        // Apply worktree metadata if validated.
        if let validatedWorktree {
            sessions[index].worktree = validatedWorktree
            sessions[index].workingDirectory = validatedWorktree.worktreePath
        }

        do {
            try repository.save(mergingLiveScrollback(sessions[index]))
        } catch {
            lastOperationError = "Agent self-report could not be saved: \(error.localizedDescription)"
        }
    }

    private static let fallbackWarning = "The agent did not create its own worktree in time. "
        + "A worktree was created automatically, but the agent's process is still "
        + "running in the main checkout — files it edits will land there, not in "
        + "the new worktree."

    /// Re-runs today's `WorktreePlanner` + `gitService.createWorktree` flow
    /// when the agent hasn't responded to the self-report request within
    /// the configured fallback timeout. Returns the worktree it created, so the
    /// caller can discard it later if the agent's own descriptor still
    /// shows up.
    ///
    /// **Path freeze:** the agent is still running in the main checkout, so
    /// session `workingDirectory` / `worktree` stay on that real checkout.
    /// DiffStat and review follow the live process; the stopgap is held only
    /// for later cleanup. The warning makes the mismatch visible — no silent
    /// relaunch into the unused worktree.
    @discardableResult
    private func fallBackToAppManagedWorktree(sessionID: UUID, projectFolder: URL?) async -> WorktreeInfo? {
        let generation = metadataMonitor.generation(for: sessionID)
        guard let index = sessions.firstIndex(where: { $0.id == sessionID }),
              let projectFolder else { return nil }

        let branchName = BranchNaming.generate(from: sessions[index].title)
        let decision = worktreePlanner.plan(
            useNewWorktree: true,
            projectRoot: projectFolder,
            worktreeBaseDirectory: worktreeBaseDirectoryProvider(),
            branchName: branchName
        )
        guard case .createWorktree(let basePath, let branch, let destination) = decision else { return nil }
        do {
            let worktree = try await gitService.createWorktree(basePath: basePath, branch: branch, destination: destination)
            let worktreeInfo = WorktreeInfo(
                branchName: worktree.branch,
                worktreePath: worktree.path,
                baseCheckoutPath: basePath
            )
            guard metadataMonitor.isCurrent(generation, for: sessionID),
                  sessions.contains(where: { $0.id == sessionID }) else {
                try? await gitService.removeWorktree(at: worktree.path, in: basePath, branch: worktree.branch, deleteBranch: true)
                return nil
            }
            // Do not rewrite workingDirectory / worktree — process never moved.
            lastOperationError = Self.fallbackWarning
            return worktreeInfo
        } catch {
            lastOperationError = "The agent did not create its own worktree, and the "
                + "automatic fallback also failed: \(error.localizedDescription)"
            return nil
        }
    }

    /// Appends to the live scrollback buffer only — `sessions` is untouched,
    /// so a chatty PTY no longer invalidates the observed session list on
    /// every chunk. The debounced task updates the persistent scrollback
    /// via `updateScrollback` without replacing the session record or
    /// resurrecting deleted sessions.
    func appendTerminalOutput(_ data: Data, toSessionID sessionID: UUID) {
        // B13-B15: scrollback is captured cleanly from tmux panes on exit/shutdown;
        // non-tmux scrollback is dropped across restarts rather than streaming PTY chunks.
    }

    /// Captures all live tmux scrollbacks before tearing down the non-daemon tmux server.
    func shutdown() async {
        if let corePilot {
            restorationTask?.cancel()
            ciStatusStore.stop()
            corePilot.shutdown()
            return
        }
        restorationTask?.cancel()
        metadataMonitor.cancelAll()
        ciStatusStore.stop()
        flushLiveScrollback()
        // End our non-daemon tmux server so it is not reparented to launchd
        // (which would break TCC attribution on the next launch).
        await processManager.shutdownTmuxServer()
    }

    func flushLiveScrollback() {
        var flushFailure: String?
        for session in sessions {
            guard let captured = processManager.captureTmuxScrollbackSync(for: session.id) else {
                continue
            }
            if let index = sessions.firstIndex(where: { $0.id == session.id }) {
                sessions[index].terminalScrollback = captured
            }
            do {
                try repository.updateScrollback(sessionID: session.id, scrollback: captured)
            } catch {
                flushFailure = error.localizedDescription
            }
        }
        if let flushFailure {
            lastOperationError = "Terminal history could not be saved on quit: \(flushFailure)"
        }
    }

    func restartSession(sessionID: UUID) async {
        if let corePilot {
            await corePilot.restartSession(sessionID: sessionID, in: self)
            return
        }
        guard containsSession(sessionID), beginLifecycleOperation(sessionID) else { return }
        defer { lifecycleOperations.remove(sessionID) }
        await restart(sessionID: sessionID)
    }

    private func restart(sessionID: UUID) async {
        metadataMonitor.cancel(sessionID)
        lastOperationError = nil
        // Terminate existing process first, then destroy any tmux session
        // this session may still have — including one from a previous app
        // run that this manager instance has no record of. Otherwise
        // `new-session -A` below would reattach to that stale session (and
        // its dead or superseded agent) instead of launching a fresh one.
        let stopped = await processManager.terminate(sessionID: sessionID, includingDetached: true)
        guard let index = sessions.firstIndex(where: { $0.id == sessionID }) else { return }
        guard stopped else {
            lastOperationError = "tmux did not confirm the previous agent stopped. The session could not be restarted."
            sessions[index] = transition(sessions[index], to: .crashed, origin: .restartFailed)
            try? repository.save(mergingLiveScrollback(sessions[index]))
            return
        }
        let descriptor = RustCoreAgents.descriptor(for: sessions[index].agent)
        switch descriptor.resumeKind {
        case .assignable:
            sessions[index].agentSessionID = sessions[index].id.uuidString
        case .discoverable:
            // Keep the already-discovered agent session ID (such as Codex thread ID)
            // so the process can resume the existing interactive session rather than
            // starting an orphaned new one.
            break
        case .unsupported:
            sessions[index].agentSessionID = nil
            // Fresh conversation: let B23's stop check rediscover its identity.
            liveIdentityReported.remove(sessionID)
        }
        do {
            try await processManager.start(session: sessions[index], deliverGoal: false)
            guard let index = sessions.firstIndex(where: { $0.id == sessionID }) else { return }
            let updated = transition(sessions[index], to: .working, origin: .restart)
            sessions[index] = updated
            try repository.save(mergingLiveScrollback(updated))
            scheduleTitleSync(forSessionID: sessionID)
        } catch {
            guard let index = sessions.firstIndex(where: { $0.id == sessionID }) else { return }
            lastOperationError = error.localizedDescription
            // Terminate already killed the previous process; without a start
            // the session would sit at `.working` with nothing behind it.
            let crashed = transition(sessions[index], to: .crashed, origin: .restartFailed)
            sessions[index] = crashed
            try? repository.save(mergingLiveScrollback(crashed))
        }
    }

    // MARK: - Handoff

    /// Agents this session can be moved to with its conversation intact.
    ///
    /// Empty when no codec can write the destination — which is how Antigravity
    /// stays out of the picker without anyone hardcoding the rule — and while a
    /// move is already in flight.
    /// The agents the user works with; see `SessionDefaults.enabledAgents`.
    var enabledAgents: [AgentKind] { settingsProvider().sessionDefaults.enabledAgents }

    func extraLaunchArguments(for agent: AgentKind) -> [String] {
        let key = RustCoreAgents.descriptor(for: agent).settingsKey
        return settingsProvider().agentOverrides.arguments[key] ?? []
    }

    /// Only agents the user works with — a handoff to one they never set up
    /// would fail to launch.
    func handoffTargets(for session: Session) -> [AgentKind] {
        guard handoffService.canHandOff(session) else { return [] }
        let enabled = enabledAgents
        return handoffService.targets(for: session).filter { enabled.contains($0) }
    }

    /// Moves a session to another agent, carrying its conversation across.
    ///
    /// Distinct from `moveSessionToAgent(sessionID:agent:)`, which changes the
    /// agent and deliberately starts a *fresh* conversation.
    func handoffSession(sessionID: UUID, to target: AgentKind) async {
        // Deliberately does *not* cancel this session's metadata monitoring the
        // way `restartSession` does. That tears down the self-report descriptor
        // task, and when agent-managed titles are on it is the only route a
        // session has to a title — `syncAgentSessionMetadata` returns early in
        // that mode. Cancelling here left a session stuck on its provisional
        // name forever, with nothing to restart the wait, and did so even when
        // the handoff went on to fail.
        //
        // Nothing needs cancelling: a handoff keeps the conversation, so a
        // pending title is still this session's title, and discovery cannot
        // clobber the new agent's id because it only pins when none is set.
        guard let index = sessions.firstIndex(where: { $0.id == sessionID }),
              beginLifecycleOperation(sessionID) else { return }
        defer { lifecycleOperations.remove(sessionID) }
        lastOperationError = nil
        let source = sessions[index].agent

        do {
            // Plan is read-only. Killing before it left refused handoffs with
            // no process; `perform` quiesces only after a successful write.
            let plan = try handoffService.plan(for: sessions[index], to: target)
            guard sessions.contains(where: { $0.id == sessionID }) else { return }

            let moved = try await handoffService.perform(plan) { [weak self] in
                guard let self else { return true }
                return !self.containsSession(sessionID)
            }

            guard let currentIndex = sessions.firstIndex(where: { $0.id == sessionID }) else {
                // Deleted during perform — drop the destination we started.
                await processManager.terminate(sessionID: sessionID, includingDetached: true)
                handoffService.abandon(moved)
                return
            }

            handoffProbation.insert(sessionID)
            scheduleHandoffSettlement(sessionID: sessionID)
            sessions[currentIndex] = transition(moved, to: .working, origin: .handoff(from: source, to: target))
            try repository.save(mergingLiveScrollback(sessions[currentIndex]))
            onAgentChanged?(sessionID)
            scheduleTitleSync(forSessionID: sessionID)
        } catch HandoffService.HandoffError.aborted {
            return
        } catch {
            if containsSession(sessionID) { lastOperationError = error.localizedDescription }
        }
    }

    /// The source transcript is kept until the destination has stayed alive
    /// long enough to have actually read it.
    private func scheduleHandoffSettlement(sessionID: UUID, afterSeconds: Double? = nil) {
        let window: Duration = afterSeconds != nil ? .seconds(afterSeconds!) : handoffService.probationWindow
        Task { [weak self] in
            try? await Task.sleep(for: window)
            self?.settleHandoff(sessionID: sessionID)
        }
    }

    private func settleHandoff(sessionID: UUID) {
        // Still on probation, still present, and the destination is still
        // alive. If termination already claimed the probation token, or the
        // process is already dead/dying, leave the source for rollback.
        guard handoffProbation.contains(sessionID),
              let index = sessions.firstIndex(where: { $0.id == sessionID }),
              processManager.process(for: sessionID)?.isRunning == true else { return }
        handoffProbation.remove(sessionID)
        let settled = handoffService.finalize(sessions[index])
        sessions[index] = settled
        try? repository.save(mergingLiveScrollback(settled))
    }

    /// A destination that died inside its probation window goes back to the
    /// agent it came from, onto the transcript that was never deleted.
    ///
    /// This must run *before* the generic resume self-heal in
    /// `handleProcessEvent`: that path clears `agentSessionID` and relaunches
    /// with a blank context, which after a handoff would throw away the very
    /// history the move existed to preserve.
    ///
    /// The probation token is claimed synchronously in `handleProcessEvent`
    /// before this Task is scheduled, so `settleHandoff` cannot finalize while
    /// rollback is still pending.
    private func handleHandoffTermination(sessionID: UUID, exitCode: Int32) async {
        // Usually already claimed in `handleProcessEvent`; also covers the
        // restore-time failure path that schedules this without that claim.
        handoffProbation.remove(sessionID)
        guard let index = sessions.firstIndex(where: { $0.id == sessionID }) else { return }

        guard exitCode != 0 else {
            // A clean exit is a session that finished, not a move that failed.
            let settled = handoffService.finalize(sessions[index])
            sessions[index] = settled
            try? repository.save(mergingLiveScrollback(settled))
            applyObservedStatus(.readyForReview, origin: .processExit(code: exitCode), toSessionID: sessionID)
            return
        }

        let attempted = sessions[index].agent
        do {
            let restored = try await handoffService.rollback(sessions[index]) { [weak self] in
                self?.containsSession(sessionID) != true
            }
            guard let index = sessions.firstIndex(where: { $0.id == sessionID }) else { return }
            sessions[index] = transition(restored, to: .working, origin: .handoffRollback)
            try repository.save(mergingLiveScrollback(sessions[index]))
            onAgentChanged?(sessionID)
            lastOperationError = "\(attempted.displayName) did not start, so the session was returned to \(restored.agent.displayName) with its conversation intact."
        } catch {
            guard containsSession(sessionID) else { return }
            lastOperationError = "The handoff failed and could not be undone: \(error.localizedDescription)"
            applyObservedStatus(.crashed, origin: .processExit(code: exitCode), toSessionID: sessionID)
        }
    }

    func customReflowHandler(for sessionID: UUID) -> (@MainActor @Sendable (TerminalPresentation) -> Void)? {
        guard processManager.isTmuxWrapped(sessionID: sessionID) else { return nil }
        return { [weak self] _ in
            self?.processManager.refreshTmuxClient(for: sessionID)
        }
    }

    func resizeHandler(for sessionID: UUID) -> (@MainActor @Sendable (PTYSize) -> Void) {
        return { [weak self] size in
            guard let self else { return }
            self.processManager.verifyAndRecoverResize(
                sessionID: sessionID,
                expectedSize: size,
                onRecoveryFailure: { [weak self] error in
                    self?.lastOperationError = error
                }
            )
        }
    }

    var selectedSession: Session? {
        sessions.first { $0.id == selectedSessionID }
    }

    /// Where new worktrees land. Exposed so the session launcher can show the
    /// destination path *before* the user commits, rather than after the
    /// worktree already exists.
    var worktreeBaseDirectory: URL {
        worktreeBaseDirectoryProvider()
    }

    /// The scratch directory a project-less session runs in. Same accessor
    /// rationale as `worktreeBaseDirectory` — the launcher previews it.
    var generalSessionDirectory: URL {
        Self.generalSessionWorkingDirectory()
    }

    /// Lets the launcher substitute a fixture path for `NSOpenPanel`, which
    /// cannot be driven from a UI test.
    var isUITestingFixtureMode: Bool {
        ProcessInfo.processInfo.environment["UI_TESTING"] == "1"
    }

    func project(for session: Session) -> Project? {
        guard let projectID = session.projectID else { return nil }
        return projects.first { $0.id == projectID }
    }

    func sessions(for project: Project) -> [Session] {
        sessions
            .filter { $0.projectID == project.id }
            .sorted { $0.title < $1.title }
    }

    var generalSessions: [Session] {
        sessions
            .filter { $0.projectID == nil }
            .sorted { $0.title < $1.title }
    }

    /// Imports a local folder as a project without launching a session.
    /// Persistence stays behind `SessionRepository`; views never touch the
    /// database or spawn a process directly.
    func addProject(at folder: URL) {
        fileScanLog.notice("addProject: rootPath=\(folder.path, privacy: .public)")
        let normalized = folder.standardizedFileURL
        // Comparing `.path` with a trailing slash trimmed, rather than the
        // `URL`s themselves: `standardizedFileURL` resolves symlinks and
        // `.`/`..` components, but for a path that doesn't exist on disk
        // (nothing here touches the filesystem) it does not reliably erase
        // a bare trailing-slash difference, so two `URL`s naming the same
        // folder can still compare unequal.
        let normalizedPath = Self.trimmedPath(normalized)
        if let existing = projects.first(where: { Self.trimmedPath($0.rootPath.standardizedFileURL) == normalizedPath }) {
            selectedSessionID = sessions(for: existing).first?.id
            return
        }

        let project = Project(name: normalized.lastPathComponent, rootPath: normalized)
        do {
            try repository.save(project)
            projects.append(project)
            projects.sort { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        } catch {
            lastOperationError = "The project could not be imported: \(error.localizedDescription)"
        }
    }

    /// Removes a project from the library. Sessions associated with the
    /// project are retained as standalone sessions.
    func removeProject(id: UUID) {
        do {
            try repository.delete(projectID: id)
            projects.removeAll { $0.id == id }
            if selectedProjectID == id {
                selectedProjectID = nil
            }
        } catch {
            lastOperationError = "The project could not be removed: \(error.localizedDescription)"
        }
    }

    /// Updates the custom icon, symbol, or emoji for a project and persists the change.
    func updateProjectIcon(id: UUID, icon: ProjectIcon?) {
        updateProjectIdentity(id: id, icon: icon, accentColor: projects.first(where: { $0.id == id })?.accentColor)
    }

    /// Updates the custom accent color for a project and persists the change.
    func updateProjectAccentColor(id: UUID, accentColor: String?) {
        updateProjectIdentity(id: id, icon: projects.first(where: { $0.id == id })?.icon, accentColor: accentColor)
    }

    /// Updates both the custom icon and accent color for a project and persists the change.
    func updateProjectIdentity(id: UUID, icon: ProjectIcon?, accentColor: String?) {
        guard let index = projects.firstIndex(where: { $0.id == id }) else { return }
        var updated = projects[index]
        updated.icon = icon
        updated.accentColor = accentColor
        do {
            try repository.save(updated)
            projects[index] = updated
        } catch {
            lastOperationError = "Failed to update project settings: \(error.localizedDescription)"
        }
    }

    private static func trimmedPath(_ url: URL) -> String {
        var path = url.path
        while path.count > 1, path.hasSuffix("/") {
            path.removeLast()
        }
        return path
    }

    /// Deletes a session, terminating its process and — when it has a
    /// worktree and `deleteWorktree` is true — removing the worktree
    /// directory and its branch via `GitServiceProtocol.removeWorktree`.
    /// Worktree cleanup is best-effort: if it fails the session is still
    /// deleted, and the failure is surfaced as a warning.
    func deleteSession(
        sessionID: UUID,
        deleteWorktree: Bool,
        deleteBranch: Bool = true
    ) async {
        if let corePilot {
            await corePilot.deleteSession(
                sessionID: sessionID,
                deleteWorktree: deleteWorktree,
                deleteBranch: deleteBranch,
                in: self
            )
            return
        }
        guard let session = sessions.first(where: { $0.id == sessionID }) else { return }
        lastOperationError = nil

        // Durable delete first. Killing the process / wiping scrollback before
        // this left a visible session with a dead agent when the DB write failed.
        do {
            try repository.delete(sessionID: sessionID)
        } catch {
            lastOperationError = "The session could not be deleted: \(error.localizedDescription)"
            return
        }

        // Abort an in-flight or probation handoff so we neither start a
        // destination after the row is gone nor leave its transcript orphaned.
        handoffProbation.remove(sessionID)
        metadataMonitor.cancel(sessionID)
        liveIdentityReported.remove(sessionID)
        titleResolvedSessions.remove(sessionID)
        sessionResumeStarts.removeValue(forKey: sessionID)

        RustCoreHooks.cleanupSessionFiles(sessionID: sessionID, supportDirectory: supportDirectory)
        try? FileManager.default.removeItem(at: SessionAttachment.directory(for: sessionID, supportDirectory: supportDirectory))
        try? FileManager.default.removeItem(at: AgentScreenshotStore.directory(for: sessionID, supportDirectory: supportDirectory))

        if selectedSessionID == sessionID {
            selectedSessionID = nil
        }
        sessions.removeAll { $0.id == sessionID }
        guard await processManager.terminate(sessionID: sessionID, includingDetached: true) else {
            lastOperationError = "The session was deleted, but tmux did not confirm the agent stopped. Its files were kept."
            return
        }
        if session.pendingHandoff != nil { handoffService.abandon(session) }

        // Capture patch evidence before removing the worktree or branch.
        // Keep the payload available for retry if attribution persistence failed.
        await commitAttribution.ingestPendingEvents(sessionID: sessionID)

        if deleteWorktree, let worktree = session.worktree {
            do {
                try await gitService.removeWorktree(
                    at: worktree.worktreePath,
                    in: worktree.baseCheckoutPath,
                    branch: worktree.branchName,
                    deleteBranch: deleteBranch
                )
            } catch {
                lastOperationError = "The session was deleted, but its worktree could not be fully removed: \(error.localizedDescription)"
            }
        }
    }

    /// Removes a worktree from a project checkout. When a session is bound to
    /// that directory the session goes with it, so no session record is left
    /// pointing at a path that no longer exists. Failures surface through
    /// `lastOperationError` instead of throwing: every caller is a menu item.
    func deleteWorktree(
        at path: URL,
        in repoPath: URL,
        branch: String,
        deleteBranch: Bool
    ) async {
        lastOperationError = nil

        if let session = sessions.first(where: {
            $0.worktree?.worktreePath.standardizedFileURL == path.standardizedFileURL
        }) {
            await deleteSession(sessionID: session.id, deleteWorktree: true, deleteBranch: deleteBranch)
            return
        }

        do {
            try await gitService.removeWorktree(
                at: path,
                in: repoPath,
                branch: branch,
                deleteBranch: deleteBranch
            )
        } catch {
            lastOperationError = "The worktree could not be removed: \(error.localizedDescription)"
        }
    }

    /// Creates (and immediately starts) a new session: saves the project if
    /// it's new, resolves main-checkout-vs-new-worktree via `WorktreePlanner`,
    /// starts the selected agent's real PTY-backed process, and selects it.
    /// Returns the ID of the created session, or nil if creation failed.
    func createSession(
        title: String,
        goal: String,
        agent: AgentKind,
        model: String? = nil,
        effort: AgentEffort? = nil,
        initialMode: SessionMode = .act,
        projectFolder: URL?,
        checkoutMode: CheckoutMode,
        deliverGoal: Bool = true,
        fetchBeforeCreatingWorktree: Bool = false,
        selectAfterCreating: Bool = true,
        linkedIssue: IssueLink? = nil,
        attachments: [SessionAttachment] = []
    ) async -> UUID? {
        if let corePilot {
            return await corePilot.createSession(
                title: title,
                goal: goal,
                agent: agent,
                model: model,
                effort: effort,
                initialMode: initialMode,
                projectFolder: projectFolder,
                useNewWorktree: checkoutMode == .newWorktree,
                selectAfterCreating: selectAfterCreating,
                in: self
            )
        }
        lastCreationError = nil
        guard repository.acceptsMutations else {
            lastCreationError = "Persistent session storage is unavailable. Creating a session would lose it on quit."
            return nil
        }
        var createdWorktree: WorktreeInfo?
        let settings = settingsProvider()
        let agentDescriptor = RustCoreAgents.descriptor(for: agent)

        // One naming source drives title, branch, and worktree together (see
        // `SessionNamingSource`'s doc comment). `.appleIntelligence` and
        // `.promptDerived` both resolve a name synchronously, right here,
        // before the worktree exists or the agent is spawned — so the same
        // `resolvedTitle` feeds both the session title and the branch slug
        // below. Only `.agentManaged` defers naming to the agent itself.
        // A session started from an issue is already named — by the issue —
        // so it takes the prompt-derived path with the issue's own title and
        // an `issue-<n>-…` branch, whatever the naming setting says.
        let namingSource = linkedIssue == nil ? settings.sessionDefaults.namingSource : .promptDerived
        let usesAppleIntelligence = namingSource == .appleIntelligence
        let suggestedName: String?
        if usesAppleIntelligence, let nameGenerator {
            suggestedName = await nameGenerator.name(for: goal)
        } else {
            suggestedName = nil
        }
        // Apple Intelligence logs its own accept/reject lines under
        // `SessionNaming`; this only records the creation-time fallback so a
        // prompt-derived sidebar title can be tied back to a failed generation.
        let resolvedTitle = linkedIssue?.sessionTitle ?? (usesAppleIntelligence ? (suggestedName ?? title) : title)
        if usesAppleIntelligence, suggestedName == nil, linkedIssue == nil {
            Logger(subsystem: "com.niclassslua.flotilla", category: "SessionNaming")
                .notice("createSession falling back to prompt-derived \"\(resolvedTitle, privacy: .public)\"")
        }

        // Determine whether agent-managed features should activate.
        // Only prompt-derived titles may be replaced by native discovery
        // later; see `syncAgentSessionMetadata`.
        let wantsAgentWorktree = checkoutMode == .newWorktree
            && projectFolder != nil
            && namingSource == .agentManaged
        let wantsAgentTitle = namingSource == .agentManaged

        do {
            var projectID: UUID?
            var workingDirectory: URL
            var worktreeInfo: WorktreeInfo?

            if let projectFolder {
                // Trigger TCC from Flotilla before git/tmux children touch the tree.
                try ProtectedFolderAccess.requireReadable(projectFolder)

                let project = projects.first { $0.rootPath == projectFolder }
                    ?? Project(name: projectFolder.lastPathComponent, rootPath: projectFolder)
                if !projects.contains(where: { $0.id == project.id }) {
                    try repository.save(project)
                }
                projectID = project.id

                if wantsAgentWorktree {
                    // Agent-managed worktree: skip WorktreePlanner and launch
                    // in the project root. The agent creates the worktree
                    // itself and reports back via the descriptor file.
                    workingDirectory = projectFolder
                } else {
                    let decision = worktreePlanner.plan(
                        useNewWorktree: checkoutMode == .newWorktree,
                        projectRoot: projectFolder,
                        worktreeBaseDirectory: worktreeBaseDirectoryProvider(),
                        branchName: linkedIssue?.branchName() ?? BranchNaming.generate(from: resolvedTitle)
                    )
                    switch decision {
                    case .useExistingCheckout(let path):
                        workingDirectory = path
                    case .createWorktree(let basePath, let branch, let destination):
                        try ProtectedFolderAccess.requireReadable(basePath)
                        if fetchBeforeCreatingWorktree {
                            // Best-effort: an offline machine or a repo with no
                            // remote must not block worktree creation over a
                            // failed fetch.
                            try? await gitService.fetch(at: basePath)
                        }
                        let worktree = try await gitService.createWorktree(basePath: basePath, branch: branch, destination: destination)
                        workingDirectory = worktree.path
                        worktreeInfo = WorktreeInfo(branchName: worktree.branch, worktreePath: worktree.path, baseCheckoutPath: basePath)
                        createdWorktree = worktreeInfo
                    }
                }
            } else {
                workingDirectory = Self.generalSessionWorkingDirectory()
            }

            // Mint the session ID up front so the descriptor path is
            // deterministic before the Session struct exists.
            let sessionID = UUID()
            let supportDirectory = self.supportDirectory
            // Appended only now, after naming: the image paths are for the
            // agent, not for the title or branch derived from the goal.
            let goalWithAttachments = try SessionAttachment.goal(
                goal,
                attaching: attachments,
                sessionID: sessionID,
                supportDirectory: supportDirectory
            )

            // Build self-report instructions + descriptor path when either
            // agent-managed feature is active.
            var selfReportInstructions: String?
            var selfReportDescriptorPath: URL?
            if (wantsAgentWorktree || wantsAgentTitle) && deliverGoal {
                let descPath = AgentSelfReportCoordinator.descriptorPath(
                    for: sessionID, supportDirectory: supportDirectory
                )
                AgentSelfReportCoordinator.clearDescriptor(
                    for: sessionID, supportDirectory: supportDirectory
                )
                selfReportDescriptorPath = descPath
                selfReportInstructions = AgentSelfReportCoordinator.instructions(
                    wantsTitle: wantsAgentTitle,
                    wantsWorktree: wantsAgentWorktree,
                    descriptorPath: descPath,
                    projectRoot: projectFolder,
                    worktreeBaseDirectory: wantsAgentWorktree ? worktreeBaseDirectoryProvider() : nil
                )
            }

            var session = Session(
                id: sessionID,
                title: resolvedTitle,
                goal: goalWithAttachments,
                agent: agent,
                model: model,
                effort: effort,
                projectID: projectID,
                workingDirectory: workingDirectory,
                worktree: worktreeInfo,
                startingMode: initialMode,
                linkedIssue: linkedIssue
            )
            try await processManager.start(
                session: session,
                deliverGoal: deliverGoal,
                selfReportInstructions: selfReportInstructions,
                selfReportDescriptorPath: selfReportDescriptorPath
            )
            if agentDescriptor.resumeKind == .assignable {
                session.agentSessionID = session.id.uuidString
            }
            // No synthetic status here. A freshly launched session has done
            // nothing yet, so it stays `nil` ("Unstarted", which renders no
            // badge) until the observation pipeline sees the agent actually
            // working or finishing. Optimistically marking it `.working` used
            // to let a misread of the agent's boot screen immediately promote
            // it to `.readyForReview`.
            do {
                try repository.save(session)
            } catch {
                await processManager.terminate(sessionID: session.id)
                throw error
            }

            reload()
            // "Launch & Stay Here" passes `selectAfterCreating: false` so the
            // fleet/home view it was launched from stays put. Selecting here
            // unconditionally used to drag the detail column onto the new
            // session regardless of which launch button was pressed.
            if selectAfterCreating {
                selectedSessionID = session.id
            }
            scheduleTitleSync(forSessionID: session.id)

            // Kick off background polling for the agent's self-report
            // descriptor when either agent-managed feature is active.
            if let selfReportDescriptorPath, (wantsAgentWorktree || wantsAgentTitle) {
                monitorSelfReport(
                    sessionID: sessionID,
                    descriptorPath: selfReportDescriptorPath,
                    wantsWorktree: wantsAgentWorktree,
                    projectFolder: projectFolder
                )
            }

            return session.id
        } catch {
            var message = error.localizedDescription
            if let createdWorktree {
                do {
                    try await gitService.removeWorktree(
                        at: createdWorktree.worktreePath,
                        in: createdWorktree.baseCheckoutPath,
                        branch: createdWorktree.branchName,
                        deleteBranch: true
                    )
                } catch {
                    message += " The created worktree also needs manual cleanup: \(error.localizedDescription)"
                }
            }
            lastCreationError = message
            return nil
        }
    }

    private func handleProcessEvent(_ event: SessionProcessManager.SessionProcessEvent) {
        switch event {
        case let .terminated(sessionID, exitCode):
            if handoffProbation.contains(sessionID) {
                // Claim the token before yielding so settle cannot finalize
                // while this rollback/settle path is still pending.
                handoffProbation.remove(sessionID)
                Task {
                    guard lifecycleOperations.insert(sessionID).inserted else { return }
                    defer { lifecycleOperations.remove(sessionID) }
                    await handleHandoffTermination(sessionID: sessionID, exitCode: exitCode)
                }
                return
            }
            if exitCode != 0,
               let index = sessions.firstIndex(where: { $0.id == sessionID }),
               sessions[index].agentSessionID != nil,
               !sessionResumeRetried.contains(sessionID),
               let start = sessionResumeStarts[sessionID],
               Date().timeIntervalSince(start) < 4.0 {
                let agent = sessions[index].agent
                Task {
                    await handlePotentialResumeExit(
                        sessionID: sessionID,
                        agent: agent,
                        exitCode: exitCode
                    )
                }
                return
            }
            sessionResumeStarts.removeValue(forKey: sessionID)
            if processManager.isTmuxWrapped(sessionID: sessionID) {
                Task { await captureAndPersistTmuxScrollback(for: sessionID) }
            }
            applyObservedStatus(
                exitCode == 0 ? .readyForReview : .crashed,
                origin: .processExit(code: exitCode),
                toSessionID: sessionID
            )
            if exitCode == 0, let session = sessions.first(where: { $0.id == sessionID }) {
                // A clean exit is still a "session finished" event for the
                // notification layer, even though the status now lands on
                // `readyForReview` alongside a quiet end-of-turn.
                onSessionFinished?(session)
            }
        case .launchedWithoutTmux:
            lastOperationError = "tmux is not answering clients, so the session was started without it."
        case .hooksConfigurationFailed:
            lastOperationError = "Session status hooks could not be installed; status may be less reliable until relaunch."
        }
    }

    private func captureAndPersistTmuxScrollback(for sessionID: UUID) async {
        guard let captured = await processManager.captureTmuxScrollback(for: sessionID) else { return }
        if let index = sessions.firstIndex(where: { $0.id == sessionID }) {
            sessions[index].terminalScrollback = captured
        }
        try? repository.updateScrollback(sessionID: sessionID, scrollback: captured)
    }

    private func handlePotentialResumeExit(sessionID: UUID, agent: AgentKind, exitCode: Int32) async {
        let captured = await processManager.captureTmuxScrollback(for: sessionID)
        if let captured {
            if let index = sessions.firstIndex(where: { $0.id == sessionID }) {
                sessions[index].terminalScrollback = captured
            }
            try? repository.updateScrollback(sessionID: sessionID, scrollback: captured)
        }
        let diagnosticData = captured ?? sessions.first(where: { $0.id == sessionID })?.terminalScrollback ?? Data()
        let diagnosticText = String(decoding: diagnosticData, as: UTF8.self)
        if RustCoreSessionLifecycle.isMissingConversationOutput(
            agent: agent,
            exitCode: exitCode,
            screenText: diagnosticText
        ) {
            await retryResume(sessionID: sessionID, exitCode: exitCode)
            return
        }
        sessionResumeStarts.removeValue(forKey: sessionID)
        applyObservedStatus(.crashed, origin: .processExit(code: exitCode), toSessionID: sessionID)
    }
    private func retryResume(sessionID: UUID, exitCode: Int32) async {
        guard let index = sessions.firstIndex(where: { $0.id == sessionID }),
              lifecycleOperations.insert(sessionID).inserted else { return }
        defer { lifecycleOperations.remove(sessionID) }

        sessionResumeRetried.insert(sessionID)
        sessionResumeStarts[sessionID] = nil
        sessions[index].agentSessionID = nil
        try? repository.save(mergingLiveScrollback(sessions[index]))

        let stopped = await processManager.terminate(sessionID: sessionID, includingDetached: true)
        guard let session = sessions.first(where: { $0.id == sessionID }) else { return }
        guard stopped else {
            lastOperationError = "tmux did not confirm the previous agent stopped. The conversation could not be relaunched."
            applyObservedStatus(.crashed, origin: .processExit(code: exitCode), toSessionID: sessionID)
            return
        }
        do {
            try await processManager.start(session: session, deliverGoal: false)
            guard let index = sessions.firstIndex(where: { $0.id == sessionID }) else { return }
            sessions[index] = transition(sessions[index], to: .working, origin: .resumeRetry)
            try repository.save(mergingLiveScrollback(sessions[index]))
            scheduleTitleSync(forSessionID: sessionID)
            lastOperationError = "Previous conversation could not be restored — starting a fresh context."
        } catch {
            applyObservedStatus(.crashed, origin: .processExit(code: exitCode), toSessionID: sessionID)
        }
    }

}
