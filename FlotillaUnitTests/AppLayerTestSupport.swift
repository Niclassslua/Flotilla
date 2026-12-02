import XCTest
import SessionKit
import ProcessKit
import GitKit
import PersistenceKit
import SettingsKit
import TerminalKit
import HooksKit
@testable import Flotilla

struct AppLayerExecutableLocator: ExecutableLocating {
    let executable: URL?
    let tmuxExecutable: URL?

    init(executable: URL?, tmuxExecutable: URL? = nil) {
        self.executable = executable
        self.tmuxExecutable = tmuxExecutable
    }

    func locate(_ name: String) -> URL? {
        if name == "tmux" { return tmuxExecutable }
        return executable
    }
}

/// Deterministic server-health verdicts: the real probe shells out to the
/// machine's actual tmux server, whose state must never decide a test.
final class AppLayerTmuxServerProbe: TmuxServerProbing, @unchecked Sendable {
    var usable: Bool
    private(set) var probeCount = 0

    init(usable: Bool) {
        self.usable = usable
    }

    func serverIsUsable(tmuxExecutable: URL) -> Bool {
        probeCount += 1
        return usable
    }
}

struct StubConversationOwnershipChecker: AgentConversationOwnershipChecking {
    let isActive: Bool

    func isConversationActive(agent: AgentKind, conversationID: String) -> Bool {
        isActive
    }
}

struct SelectiveExecutableLocator: ExecutableLocating {
    let availableNames: Set<String>

    func locate(_ name: String) -> URL? {
        availableNames.contains(name) ? URL(fileURLWithPath: "/usr/bin/env") : nil
    }
}

final class RecordingProcessFactory: PTYProcessCreating, @unchecked Sendable {
    var shouldFailToStart = false
    private(set) var processes: [MockPTYProcess] = []

    func makeProcess() -> any PTYProcessProtocol {
        let process = MockPTYProcess()
        process.echoInputToOutput = true
        process.shouldFailToStart = shouldFailToStart
        processes.append(process)
        return process
    }
}

final class MockTmuxClientProbe: TmuxClientProbing, @unchecked Sendable {
    var stubbedSizes: [String: PTYSize] = [:]
    private let lock = NSLock()
    private var _clientSizeCalls: [(sessionName: String, executable: URL)] = []
    private var _refreshClientCalls: [(sessionName: String, executable: URL)] = []

    var clientSizeCalls: [(sessionName: String, executable: URL)] {
        lock.lock()
        defer { lock.unlock() }
        return _clientSizeCalls
    }

    var refreshClientCalls: [(sessionName: String, executable: URL)] {
        lock.lock()
        defer { lock.unlock() }
        return _refreshClientCalls
    }

    /// Sizes returned for the first N probes of a session, before
    /// `stubbedSizes` takes over — models tmux catching up asynchronously
    /// after a `SIGWINCH` rather than answering correctly on the first ask.
    var settlingSizes: [String: [PTYSize]] = [:]

    func clientSize(sessionNamed name: String, tmuxExecutable: URL) -> PTYSize? {
        lock.lock()
        _clientSizeCalls.append((name, tmuxExecutable))
        if var queued = settlingSizes[name], !queued.isEmpty {
            let next = queued.removeFirst()
            settlingSizes[name] = queued
            lock.unlock()
            return next
        }
        lock.unlock()
        return stubbedSizes[name]
    }

    func refreshClient(sessionNamed name: String, tmuxExecutable: URL) {
        lock.lock()
        _refreshClientCalls.append((name, tmuxExecutable))
        lock.unlock()
    }
}

final class MockTmuxSessionTerminator: TmuxSessionTerminating, @unchecked Sendable {
    var killedSessions: [String] = []
    var stubbedSessions: [String] = []
    /// When > 0, the next N kills leave the session listed (simulates a racy fail).
    var survivingKillCount = 0

    func killSession(named name: String, tmuxExecutable: URL) -> Bool {
        killedSessions.append(name)
        if survivingKillCount > 0 {
            survivingKillCount -= 1
            return false
        }
        stubbedSessions.removeAll { $0 == name }
        return true
    }

    func listSessions(tmuxExecutable: URL) -> [String] {
        stubbedSessions
    }
}

final class RecordingTmuxGoalDeliverer: TmuxGoalDelivering, @unchecked Sendable {
    enum Failure: LocalizedError {
        case rejected

        var errorDescription: String? { "tmux rejected the message" }
    }

    var shouldFail = false
    /// Blocks until cancelled or `delay` elapses — for cancel/serialize tests.
    var delay: TimeInterval = 0
    private let lock = NSLock()
    private var _deliveries: [(goal: String, sessionName: String, executable: URL)] = []

    var deliveries: [(goal: String, sessionName: String, executable: URL)] {
        lock.lock()
        defer { lock.unlock() }
        return _deliveries
    }

    func deliverGoal(_ goal: String, toSessionNamed name: String, tmuxExecutable: URL) throws {
        if delay > 0 {
            let deadline = Date().addingTimeInterval(delay)
            while Date() < deadline {
                try Task.checkCancellation()
                Thread.sleep(forTimeInterval: 0.02)
            }
        }
        if shouldFail { throw Failure.rejected }
        lock.lock()
        _deliveries.append((goal, name, tmuxExecutable))
        lock.unlock()
    }
}

/// Forwards to GRDB; set `deleteError` to exercise durable-delete failure paths.
final class ControllableSessionRepository: SessionRepository, @unchecked Sendable {
    let inner: GRDBSessionRepository
    var deleteError: Error?

    init(inner: GRDBSessionRepository? = nil) throws {
        self.inner = try inner ?? GRDBSessionRepository()
    }

    func loadAll() throws -> (projects: [Project], sessions: [Session]) { try inner.loadAll() }
    func save(_ project: Project) throws { try inner.save(project) }
    func save(_ session: Session) throws { try inner.save(session) }
    func delete(sessionID: UUID) throws {
        if let deleteError { throw deleteError }
        try inner.delete(sessionID: sessionID)
    }
    func delete(projectID: UUID) throws { try inner.delete(projectID: projectID) }
    func loadScrollback(sessionID: UUID) -> Data? { inner.loadScrollback(sessionID: sessionID) }
    func updateScrollback(sessionID: UUID, scrollback: Data) throws {
        try inner.updateScrollback(sessionID: sessionID, scrollback: scrollback)
    }
    func loadKanbanBoards() throws -> [KanbanBoard] { try inner.loadKanbanBoards() }
    func loadKanbanBoard(id: UUID) throws -> KanbanBoard? { try inner.loadKanbanBoard(id: id) }
    func loadKanbanBoard(forProject projectID: UUID?) throws -> KanbanBoard? {
        try inner.loadKanbanBoard(forProject: projectID)
    }
    func saveKanbanBoard(_ board: KanbanBoard) throws { try inner.saveKanbanBoard(board) }
    func deleteKanbanBoard(id: UUID) throws { try inner.deleteKanbanBoard(id: id) }
    func getOrCreateDefaultKanbanBoard(forProject projectID: UUID?, name: String) throws -> KanbanBoard {
        try inner.getOrCreateDefaultKanbanBoard(forProject: projectID, name: name)
    }
    func loadReviewComments(sessionID: UUID) throws -> [ReviewComment] {
        try inner.loadReviewComments(sessionID: sessionID)
    }
    func saveReviewComment(_ comment: ReviewComment) throws { try inner.saveReviewComment(comment) }
    func markReviewCommentsSent(sessionID: UUID, commentIDs: Set<UUID>, at date: Date) throws {
        try inner.markReviewCommentsSent(sessionID: sessionID, commentIDs: commentIDs, at: date)
    }
    func deleteReviewComment(id: UUID) throws { try inner.deleteReviewComment(id: id) }
    func deleteReviewComments(sessionID: UUID) throws {
        try inner.deleteReviewComments(sessionID: sessionID)
    }
    func loadReviewedFiles(sessionID: UUID) throws -> [ReviewedFile] {
        try inner.loadReviewedFiles(sessionID: sessionID)
    }
    func saveReviewedFile(_ file: ReviewedFile) throws { try inner.saveReviewedFile(file) }
    func deleteReviewedFile(sessionID: UUID, scope: ReviewScope, filePath: String) throws {
        try inner.deleteReviewedFile(sessionID: sessionID, scope: scope, filePath: filePath)
    }
    func saveAttributionSession(_ snapshot: AttributionSessionSnapshot) throws {
        try inner.saveAttributionSession(snapshot)
    }
    func loadAttributionSessions(repositoryKey: String) throws -> [AttributionSessionSnapshot] {
        try inner.loadAttributionSessions(repositoryKey: repositoryKey)
    }
    func saveAttributedCommits(_ commits: [AttributedCommit], links: [AttributedCommitLink]) throws {
        try inner.saveAttributedCommits(commits, links: links)
    }
    func loadAttributedCommits(repositoryKey: String) throws -> [AttributedCommit] {
        try inner.loadAttributedCommits(repositoryKey: repositoryKey)
    }
    func loadAttributedCommitLinks(repositoryKey: String) throws -> [AttributedCommitLink] {
        try inner.loadAttributedCommitLinks(repositoryKey: repositoryKey)
    }
    func saveAttributedCommitLinks(_ links: [AttributedCommitLink]) throws {
        try inner.saveAttributedCommitLinks(links)
    }
    func deleteAllCommitAttribution() throws { try inner.deleteAllCommitAttribution() }
}

@MainActor
final class StubCorePilotDriver: CorePilotDriving {
    private let repository: SessionRepository
    private let gitService: GitServiceProtocol?
    private let worktreeBaseDirectory: URL
    private let processFactory: RecordingProcessFactory?

    init(
        repository: SessionRepository,
        gitService: GitServiceProtocol? = nil,
        worktreeBaseDirectory: URL = URL(fileURLWithPath: "/tmp/worktrees"),
        processFactory: RecordingProcessFactory? = nil
    ) {
        self.repository = repository
        self.gitService = gitService
        self.worktreeBaseDirectory = worktreeBaseDirectory
        self.processFactory = processFactory
    }

    func attach(to store: AppStore) {
        _ = refreshSnapshot(in: store)
    }

    func refreshSnapshot(in store: AppStore) -> Bool {
        guard let loaded = try? repository.loadAll() else { return false }
        store.applyCoreSnapshot(projects: loaded.projects, sessions: loaded.sessions)
        return true
    }

    func deliverMessage(_ text: String, to sessionID: UUID) async throws {}
    func process(for sessionID: UUID) -> PTYProcessProtocol? { nil }

    func createSession(
        title: String,
        goal: String,
        agent: AgentKind,
        model: String?,
        effort: AgentEffort?,
        initialMode: SessionMode,
        projectFolder: URL?,
        useNewWorktree: Bool,
        linkedIssue: IssueLink?,
        selectAfterCreating: Bool,
        in store: AppStore
    ) async -> UUID? {
        let sessionID = UUID()
        let resolvedTitle = linkedIssue?.sessionTitle ?? title
        var projectID: UUID?
        var workingDir = projectFolder ?? URL(fileURLWithPath: "/tmp/general-session")
        var worktreeInfo: WorktreeInfo?

        if let projectFolder {
            if let existing = store.projects.first(where: { $0.rootPath.standardizedFileURL == projectFolder.standardizedFileURL }) {
                projectID = existing.id
            } else {
                let project = Project(name: projectFolder.lastPathComponent, rootPath: projectFolder)
                try? repository.save(project)
                projectID = project.id
            }
            if useNewWorktree, let gitService {
                let branch = linkedIssue?.branchName() ?? BranchNaming.generate(from: resolvedTitle)
                let dest = worktreeBaseDirectory.appendingPathComponent(branch, isDirectory: true)
                if let wt = try? await gitService.createWorktree(basePath: projectFolder, branch: branch, destination: dest) {
                    workingDir = wt.path
                    worktreeInfo = WorktreeInfo(branchName: wt.branch, worktreePath: wt.path, baseCheckoutPath: projectFolder)
                }
            }
        }

        let session = Session(
            id: sessionID,
            title: resolvedTitle,
            goal: goal,
            agent: agent,
            model: model,
            effort: effort,
            projectID: projectID,
            workingDirectory: workingDir,
            worktree: worktreeInfo,
            startingMode: initialMode,
            linkedIssue: linkedIssue
        )
        try? repository.save(session)
        _ = processFactory?.makeProcess()
        _ = refreshSnapshot(in: store)
        if selectAfterCreating {
            store.selectedSessionID = sessionID
        }
        return sessionID
    }

    func restartSession(sessionID: UUID, fresh: Bool, in store: AppStore) async {
        _ = processFactory?.makeProcess()
        transitionSession(sessionID: sessionID, to: .working, in: store)
    }

    func deleteSession(sessionID: UUID, deleteWorktree: Bool, deleteBranch: Bool, in store: AppStore) async {
        try? repository.delete(sessionID: sessionID)
        if store.selectedSessionID == sessionID { store.selectedSessionID = nil }
        _ = refreshSnapshot(in: store)
    }

    func saveProject(_ project: Project, in store: AppStore) {
        try? repository.save(project)
        _ = refreshSnapshot(in: store)
    }

    func deleteProject(id: UUID, in store: AppStore) {
        try? repository.delete(projectID: id)
        _ = refreshSnapshot(in: store)
    }

    func saveSession(_ session: Session, in store: AppStore) {
        try? repository.save(session)
        _ = refreshSnapshot(in: store)
    }

    func transitionSession(sessionID: UUID, to status: SessionStatus, in store: AppStore) {
        guard var session = try? repository.loadAll().sessions.first(where: { $0.id == sessionID }) else { return }
        session.status = status
        try? repository.save(session)
        _ = refreshSnapshot(in: store)
    }

    func startSession(_ session: Session, deliverGoal: Bool) async throws {}
    func terminate(sessionID: UUID, includingDetached: Bool) async -> Bool { true }
    func shutdown() {}
}
