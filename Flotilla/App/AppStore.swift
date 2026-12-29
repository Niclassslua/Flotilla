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
    /// Fires when `Core` emits `WaitingNotificationRequested` so the notification
    /// coordinator can post a system alert.
    var onWaitingNotification: ((Session) -> Void)?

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
    var namingSource: SessionNamingSource { settingsProvider().sessionDefaults.namingSource }
    /// Legality is decided by the Rust core (docs/rust-core.md).
    private let statusMachine = SessionStatusMachine.rustCore
    private let handoffService: HandoffService
    let shareService: SessionShareService
    let sharedSessionImporter: SharedSessionImporter
    /// Sessions whose handoff destination has not yet proved it can run.
    @ObservationIgnored
    private var handoffProbation: Set<UUID> = []
    @ObservationIgnored
    private var coreHandoffExits: [UUID: (startedAt: Date, code: Int32)] = [:]
    @ObservationIgnored
    private var coreDeletions: [UUID: Task<Void, Never>] = [:]
    @ObservationIgnored
    private var lifecycleOperations: Set<UUID> = []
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
        worktreeBaseDirectoryProvider: @escaping () -> URL,
        settingsProvider: @escaping () -> AppSettings = { AppSettings() },
        nameGenerator: (any SessionNameGenerating)? = nil,
        handoffService: HandoffService? = nil,
        supportDirectory: URL = TmuxSessionWrapping.defaultSupportDirectory(),
        permissionLogStore: PermissionLogStore? = nil,
        corePilot: (any CorePilotDriving)? = nil
    ) {
        self.corePilot = corePilot
        let processStarter: any SessionProcessStarting = corePilot ?? NoOpSessionProcessStarter()
        self.handoffService = handoffService ?? HandoffService(processManager: processStarter)
        let shareGit = ShareGit()
        self.shareService = SessionShareService(shareGit: shareGit, ghService: ghService)
        self.sharedSessionImporter = SharedSessionImporter(
            shareGit: shareGit,
            cacheDirectory: supportDirectory.appendingPathComponent("SharedSessions", isDirectory: true)
        )
        self.repository = repository
        self.kanbanStore = KanbanStore(repository: repository)
        self.gitService = gitService
        self.ghService = ghService
        self.diffStatStore = DiffStatStore(gitService: gitService)
        self.ciStatusStore = CIStatusStore(ghService: ghService)
        self.permissionLogStore = permissionLogStore ?? Self.makePermissionLogStore(supportDirectory: supportDirectory)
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
        if let corePilot {
            corePilot.attach(to: self)
        } else {
            _ = reload()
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
        if let corePilot {
            corePilot.saveSession(session, in: self)
        } else {
            do {
                try repository.save(session)
            } catch {
                lastOperationError = "Session could not be saved: \(error.localizedDescription)"
            }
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
        if let corePilot {
            corePilot.transitionSession(sessionID: sessionID, to: status, in: self)
            return
        }
        guard let sessionIndex = sessions.firstIndex(where: { $0.id == sessionID }) else { return }
        var session = sessions[sessionIndex]
        session = transition(session, to: status, origin: .boardMove)
        sessions[sessionIndex] = session
        do {
            try repository.save(session)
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
        if let corePilot {
            corePilot.saveSession(session, in: self)
            await corePilot.restartSession(sessionID: sessionID, fresh: true, in: self)
            return
        }
        do {
            try repository.save(session)
        } catch {
            lastOperationError = "Session could not be saved: \(error.localizedDescription)"
        }
    }

    func moveSessionToWorkflowStage(sessionID: UUID, stage: WorkflowStage) {
        guard let sessionIndex = sessions.firstIndex(where: { $0.id == sessionID }) else { return }
        var session = sessions[sessionIndex]
        session.workflowStage = stage
        sessions[sessionIndex] = session
        if let corePilot {
            corePilot.saveSession(session, in: self)
            return
        }
        do {
            try repository.save(session)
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
        corePilot?.process(for: sessionID)
    }

    func applyCoreSnapshot(projects: [Project], sessions: [Session]) {
        self.projects = projects
        self.sessions = sessions
    }

    func isLaunching(_ sessionID: UUID) -> Bool {
        lifecycleOperations.contains(sessionID)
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
        guard let record = agentExits[sessionID] else { return nil }
        if let attachedProcess = process(for: sessionID) {
            return record.process == nil || attachedProcess === record.process ? record : nil
        }
        return record.process == nil ? record : nil
    }

    func applyCoreProcessExit(sessionID: UUID, exit: TmuxPaneExit?) {
        if let exit, let attachedProcess = process(for: sessionID),
           currentAgentExitRecord(for: sessionID) == nil {
            agentExits[sessionID] = AgentExitRecord(process: attachedProcess, exit: exit)
        }
        guard let handoff = sessions.first(where: { $0.id == sessionID })?.pendingHandoff else { return }
        coreHandoffExits[sessionID] = (handoff.startedAt, exit?.succeeded == true ? 0 : 1)
        Task { [weak self] in
            await self?.settleCoreHandoffExit(sessionID: sessionID, startedAt: handoff.startedAt)
        }
    }

    /// Delivers a message to a running session's agent and returns only after
    /// the reliable tmux submission path succeeds.
    func deliverMessage(_ text: String, to sessionID: UUID) async throws {
        guard let corePilot else {
            throw MessageDeliveryError.noLiveProcess
        }
        try await corePilot.deliverMessage(text, to: sessionID)
    }

    func simulateWaitingPromptForUITesting(sessionTitle: String) {
        #if DEBUG
        let isUITesting = ProcessInfo.processInfo.environment["UI_TESTING"] == "1"
        #else
        let isUITesting = false
        #endif
        guard isUITesting,
              let index = sessions.firstIndex(where: { $0.title == sessionTitle }) else { return }
        var updated = transition(sessions[index], to: .waitingForInput, origin: .uiTestFixture)
        updated.waitingReason = .permission
        sessions[index] = updated
        corePilot?.saveSession(updated, in: self)
        onWaitingNotification?(updated)
    }

    func simulateCrashedSessionForUITesting(sessionTitle: String) {
        #if DEBUG
        let isUITesting = ProcessInfo.processInfo.environment["UI_TESTING"] == "1"
        #else
        let isUITesting = false
        #endif
        guard isUITesting,
              let index = sessions.firstIndex(where: { $0.title == sessionTitle }) else { return }
        let updated = transition(sessions[index], to: .crashed, origin: .uiTestFixture)
        sessions[index] = updated
        corePilot?.saveSession(updated, in: self)
    }

    func simulateAgentExitForUITesting(sessionTitle: String) {
        #if DEBUG
        let isUITesting = ProcessInfo.processInfo.environment["UI_TESTING"] == "1"
        #else
        let isUITesting = false
        #endif
        guard isUITesting,
              let index = sessions.firstIndex(where: { $0.title == sessionTitle }) else { return }
        let session = sessions[index]
        agentExits[session.id] = AgentExitRecord(process: process(for: session.id), exit: .status(1))
        let updated = transition(session, to: .crashed, origin: .uiTestFixture)
        sessions[index] = updated
        corePilot?.saveSession(updated, in: self)
    }

    /// The terminal output captured from tmux for this session.
    func scrollback(for sessionID: UUID) -> Data {
        sessions.first(where: { $0.id == sessionID })?.terminalScrollback ?? Data()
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

    /// Updates a session's title and persists the change.
    func syncDiscoveredTitle(_ title: String, toSessionID sessionID: UUID) {
        guard let index = sessions.firstIndex(where: { $0.id == sessionID }) else { return }
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, sessions[index].title != trimmed else { return }
        sessions[index].title = trimmed
        if let corePilot {
            corePilot.saveSession(sessions[index], in: self)
            return
        }
        do {
            try repository.save(sessions[index])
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
        if let corePilot {
            corePilot.saveSession(sessions[index], in: self)
            return
        }
        do {
            try repository.save(sessions[index])
        } catch {
            lastOperationError = "Session branch could not be saved: \(error.localizedDescription)"
        }
    }

    func shutdown() async {
        ciStatusStore.stop()
        corePilot?.shutdown()
    }

    /// Sessions whose saved conversation the agent couldn't reopen. Only the
    /// user may give the conversation up, with a fresh restart.
    var unrestorableSessions: Set<UUID> = []

    func restartSession(sessionID: UUID, fresh: Bool = false) async {
        guard containsSession(sessionID), beginLifecycleOperation(sessionID) else { return }
        defer { lifecycleOperations.remove(sessionID) }
        agentExits.removeValue(forKey: sessionID)
        unrestorableSessions.remove(sessionID)
        guard let corePilot else { return }
        await corePilot.restartSession(sessionID: sessionID, fresh: fresh, in: self)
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
                return await self.handoffWasCancelled(sessionID)
            }

            guard await !handoffWasCancelled(sessionID),
                  let currentIndex = sessions.firstIndex(where: { $0.id == sessionID }) else {
                // Deleted during perform — drop the destination we started.
                await handoffService.stopAndAbandon(moved)
                return
            }

            handoffProbation.insert(sessionID)
            // Core already saved the destination. An exit arriving before
            // perform returns must take precedence over marking it working.
            if let exit = coreHandoffExits[sessionID], exit.startedAt == moved.pendingHandoff?.startedAt {
                Task { [weak self] in
                    await self?.settleCoreHandoffExit(sessionID: sessionID, startedAt: exit.startedAt)
                }
                return
            }
            sessions[currentIndex] = transition(moved, to: .working, origin: .handoff(from: source, to: target))
            scheduleHandoffSettlement(sessionID: sessionID)
            if let corePilot {
                if moved.status != .working {
                    corePilot.transitionSession(sessionID: sessionID, to: .working, in: self)
                }
            } else {
                try repository.save(sessions[currentIndex])
            }
        } catch HandoffService.HandoffError.aborted {
            return
        } catch {
            if containsSession(sessionID) { lastOperationError = error.localizedDescription }
        }
    }

    private func handoffWasCancelled(_ sessionID: UUID) async -> Bool {
        // Wait for Core's durable delete before saving a replacement identity.
        await coreDeletions[sessionID]?.value
        return !containsSession(sessionID)
    }

    /// The source transcript is kept until the destination has stayed alive
    /// long enough to have actually read it.
    private func scheduleHandoffSettlement(sessionID: UUID, afterSeconds: Double? = nil) {
        guard let handoff = sessions.first(where: { $0.id == sessionID })?.pendingHandoff else { return }
        let window: Duration = afterSeconds != nil ? .seconds(afterSeconds!) : handoffService.probationWindow
        Task { [weak self] in
            try? await Task.sleep(for: window)
            await self?.settleHandoff(sessionID: sessionID, startedAt: handoff.startedAt)
        }
    }

    // MARK: - Session sharing

    /// Why Share is unavailable for `session`, or `nil` to offer it.
    func shareUnavailableReason(for session: Session) -> String? {
        shareService.unavailableReason(for: session)
    }

    /// Reads, slices and redacts the session for the Share sheet. Nothing
    /// leaves the Mac until `publishShare`.
    func prepareShare(sessionID: UUID) async throws -> SessionShareService.Draft {
        guard let session = sessions.first(where: { $0.id == sessionID }) else {
            throw SessionShareService.ShareError.emptyConversation
        }
        return try await shareService.prepare(session)
    }

    /// Pushes the share and records it on the session. Returns a non-fatal
    /// warning when the share went out but its PR comment did not.
    @discardableResult
    func publishShare(_ draft: SessionShareService.Draft, linking pullRequest: Int?) async throws -> String? {
        let (share, commentError) = try await shareService.publish(draft, linking: pullRequest)
        if let index = sessions.firstIndex(where: { $0.id == draft.session.id }) {
            sessions[index].share = share
            // Choosing "Don't link" answers the prompt for this PR too.
            if pullRequest == nil, let offered = draft.pullRequest { sessions[index].sharePromptDismissedPR = offered }
            try persistShareChange(sessions[index])
        }
        return commentError.map { "Shared, but the pull request comment failed: \($0.localizedDescription)" }
    }

    /// The pull request to offer sharing this session on, if any.
    func sharePromptPullRequest(for session: Session) -> Int? {
        guard shareUnavailableReason(for: session) == nil else { return nil }
        return SessionShareService.pullRequestToOffer(
            session: session,
            isCollaborative: projects.first { $0.id == session.projectID }?.isCollaborative ?? false,
            pullRequest: ciStatusStore.status(for: session.id)?.pullRequest
        )
    }

    func dismissSharePrompt(sessionID: UUID, pullRequest: Int) {
        guard let index = sessions.firstIndex(where: { $0.id == sessionID }) else { return }
        sessions[index].sharePromptDismissedPR = pullRequest
        do {
            try persistShareChange(sessions[index])
        } catch {
            lastOperationError = "Couldn't save: \(error.localizedDescription)"
        }
    }

    func setProjectCollaborative(id: UUID, _ isCollaborative: Bool) {
        guard let index = projects.firstIndex(where: { $0.id == id }) else { return }
        projects[index].isCollaborative = isCollaborative
        if let corePilot {
            corePilot.saveProject(projects[index], in: self)
            return
        }
        do {
            try repository.save(projects[index])
        } catch {
            lastOperationError = "Couldn't save the project: \(error.localizedDescription)"
        }
    }

    func unshareSession(sessionID: UUID) async throws {
        guard let index = sessions.firstIndex(where: { $0.id == sessionID }) else { return }
        try await shareService.unshare(sessions[index])
        guard let current = sessions.firstIndex(where: { $0.id == sessionID }) else { return }
        sessions[current].share = nil
        try persistShareChange(sessions[current])
    }

    /// Creates a new session from someone else's share: new worktree on a new
    /// branch with their uncommitted changes, their conversation transcoded
    /// into `target`, resumed without re-sending the goal. A copy — nothing
    /// links back to the sender's session (spec Q9, Q18).
    @discardableResult
    func importSharedSession(
        _ listing: SharedSessionImporter.Listing,
        projectID: UUID,
        target: AgentKind,
        branch: String
    ) async throws -> UUID {
        guard repository.acceptsMutations else {
            throw SharedSessionImporter.ImportError.unreadable("Persistent session storage is unavailable.")
        }
        guard let project = projects.first(where: { $0.id == projectID }), let manifest = listing.manifest else {
            throw SharedSessionImporter.ImportError.unreadable("The project for this share is no longer open.")
        }
        let takeOver = try await sharedSessionImporter.takeOver(
            listing,
            projectRoot: project.rootPath,
            target: target,
            branch: branch,
            worktreeBaseDirectory: worktreeBaseDirectoryProvider()
        )
        let session = Session(
            title: manifest.session.title,
            goal: manifest.session.goal,
            agent: target,
            projectID: project.id,
            workingDirectory: takeOver.worktree.worktreePath,
            worktree: takeOver.worktree,
            agentSessionID: takeOver.handle.nativeSessionID,
            nativeTranscriptPath: takeOver.handle.transcriptURL,
            linkedIssue: manifest.session.linkedIssueNumber.flatMap { number in
                guard let title = manifest.session.linkedIssueTitle,
                      let url = manifest.session.linkedIssueURL.flatMap(URL.init(string:)) else { return nil }
                return IssueLink(number: number, title: title, url: url)
            },
            sharedFrom: ShareOrigin(
                senderLogin: manifest.sender.githubLogin,
                refName: listing.share.remoteRef,
                snapshotSHA: listing.share.sha,
                sharedAt: manifest.sharedAt,
                sourceAgent: manifest.session.agent
            )
        )
        do {
            try persistShareChange(session)
            try await (corePilot as (any SessionProcessStarting)? ?? NoOpSessionProcessStarter())
                .startSession(session, deliverGoal: false)
        } catch {
            _ = await corePilot?.terminate(sessionID: session.id, includingDetached: true)
            try? repository.delete(sessionID: session.id)
            await sharedSessionImporter.discard(takeOver)
            throw error
        }
        _ = reload()
        selectedSessionID = session.id
        return session.id
    }

    /// Sessions are written through the core when it runs them.
    private func persistShareChange(_ session: Session) throws {
        if let corePilot {
            corePilot.saveSession(session, in: self)
        } else {
            try repository.save(session)
        }
    }

    private func settleHandoff(sessionID: UUID, startedAt: Date) async {
        guard await !handoffWasCancelled(sessionID) else { return }
        if coreHandoffExits[sessionID]?.startedAt == startedAt {
            await settleCoreHandoffExit(sessionID: sessionID, startedAt: startedAt)
            return
        }
        // Still on probation, still present, and the destination is still
        // alive. If termination already claimed the probation token, or the
        // process is already dead/dying, leave the source for rollback.
        guard handoffProbation.contains(sessionID),
              let index = sessions.firstIndex(where: { $0.id == sessionID }),
              sessions[index].pendingHandoff?.startedAt == startedAt,
              process(for: sessionID)?.isRunning == true,
              agentExit(for: sessionID) == nil else { return }
        handoffProbation.remove(sessionID)
        let settled = handoffService.finalize(sessions[index])
        sessions[index] = settled
        if let corePilot {
            corePilot.saveSession(settled, in: self)
        } else {
            try? repository.save(settled)
        }
    }

    private func settleCoreHandoffExit(sessionID: UUID, startedAt: Date) async {
        guard await !handoffWasCancelled(sessionID),
              handoffProbation.contains(sessionID),
              sessions.first(where: { $0.id == sessionID })?.pendingHandoff?.startedAt == startedAt,
              let exit = coreHandoffExits[sessionID], exit.startedAt == startedAt,
              lifecycleOperations.insert(sessionID).inserted else { return }
        defer { lifecycleOperations.remove(sessionID) }
        coreHandoffExits.removeValue(forKey: sessionID)
        await handleHandoffTermination(sessionID: sessionID, exitCode: exit.code)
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
            var settled = handoffService.finalize(sessions[index])
            if corePilot != nil, settled.status != .readyForReview {
                settled = transition(settled, to: .readyForReview, origin: .processExit(code: exitCode))
            }
            sessions[index] = settled
            if let corePilot {
                corePilot.saveSession(settled, in: self)
            } else {
                try? repository.save(settled)
            }
            return
        }

        let attempted = sessions[index].agent
        do {
            let restored = try await handoffService.rollback(sessions[index]) { [weak self] in
                guard let self else { return true }
                return await self.handoffWasCancelled(sessionID)
            }
            guard let index = sessions.firstIndex(where: { $0.id == sessionID }) else { return }
            sessions[index] = transition(restored, to: .working, origin: .handoffRollback)
            if let corePilot {
                if restored.status != .working {
                    corePilot.transitionSession(sessionID: sessionID, to: .working, in: self)
                }
            } else {
                try repository.save(sessions[index])
            }
            lastOperationError = "\(attempted.displayName) did not start, so the session was returned to \(restored.agent.displayName) with its conversation intact."
        } catch {
            guard containsSession(sessionID) else { return }
            lastOperationError = "The handoff failed and could not be undone: \(error.localizedDescription)"
            corePilot?.transitionSession(sessionID: sessionID, to: .crashed, in: self)
        }
    }

    func customReflowHandler(for sessionID: UUID) -> (@MainActor @Sendable (TerminalPresentation) -> Void)? {
        nil
    }

    func resizeHandler(for sessionID: UUID) -> (@MainActor @Sendable (PTYSize) -> Void) {
        { _ in }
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
        if let corePilot {
            corePilot.saveProject(project, in: self)
            projects.append(project)
            projects.sort { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
            return
        }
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
        if let corePilot {
            corePilot.deleteProject(id: id, in: self)
            projects.removeAll { $0.id == id }
            if selectedProjectID == id {
                selectedProjectID = nil
            }
            return
        }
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
        if let corePilot {
            corePilot.saveProject(updated, in: self)
            projects[index] = updated
            return
        }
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
        guard let corePilot else {
            guard let session = sessions.first(where: { $0.id == sessionID }) else { return }
            do {
                try repository.delete(sessionID: sessionID)
                if selectedSessionID == sessionID { selectedSessionID = nil }
                sessions.removeAll { $0.id == sessionID }
                if session.pendingHandoff != nil { handoffService.abandon(session) }
            } catch {
                lastOperationError = "The session could not be deleted: \(error.localizedDescription)"
            }
            return
        }
        if let deletion = coreDeletions[sessionID] {
            await deletion.value
            return
        }
        let handoff = sessions.first { $0.id == sessionID && $0.pendingHandoff != nil }
        let deletion = Task {
            defer { coreDeletions.removeValue(forKey: sessionID) }
            await corePilot.deleteSession(
                sessionID: sessionID,
                deleteWorktree: deleteWorktree,
                deleteBranch: deleteBranch,
                in: self
            )
            if !containsSession(sessionID) {
                handoffProbation.remove(sessionID)
                coreHandoffExits.removeValue(forKey: sessionID)
                if let handoff { await handoffService.stopAndAbandon(handoff) }
            }
        }
        coreDeletions[sessionID] = deletion
        await deletion.value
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
        guard let corePilot else {
            lastCreationError = "Session orchestration is unavailable in demo mode."
            return nil
        }
        return await corePilot.createSession(
            title: title,
            goal: goal,
            agent: agent,
            model: model,
            effort: effort,
            initialMode: initialMode,
            projectFolder: projectFolder,
            useNewWorktree: checkoutMode == .newWorktree,
            linkedIssue: linkedIssue,
            selectAfterCreating: selectAfterCreating,
            in: self
        )
    }
}
