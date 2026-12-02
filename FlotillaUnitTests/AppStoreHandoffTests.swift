import XCTest
import SessionKit
import GitKit
import ProcessKit
import PersistenceKit
import SettingsKit
@testable import TranscriptKit
@testable import Flotilla

/// Covers `AppStore`'s handoff probation, rollback, and cancellation-on-delete
/// behavior on top of `CorePilotDriving`.
@MainActor
final class AppStoreHandoffTests: XCTestCase {
    private var home: URL!

    override func setUpWithError() throws {
        try super.setUpWithError()
        home = FileManager.default.temporaryDirectory
            .appendingPathComponent("AppStoreHandoffTests-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: home)
        try super.tearDownWithError()
    }

    @MainActor
    private final class MockCorePilotDriver: CorePilotDriving {
        private weak var store: AppStore?
        private let repository: SessionRepository
        private let home: URL
        var processes: [UUID: MockPTYProcess] = [:]
        var startedCount = 0
        var onTerminateEntered: XCTestExpectation?
        private var releaseContinuation: CheckedContinuation<Void, Never>?

        init(repository: SessionRepository, home: URL) {
            self.repository = repository
            self.home = home
        }

        func releaseStalledTerminate() {
            releaseContinuation?.resume()
            releaseContinuation = nil
        }

        func attach(to store: AppStore) {
            self.store = store
            _ = refreshSnapshot(in: store)
        }

        func refreshSnapshot(in store: AppStore) -> Bool {
            guard let loaded = try? repository.loadAll() else { return false }
            store.applyCoreSnapshot(projects: loaded.projects, sessions: loaded.sessions)
            return true
        }

        func deliverMessage(_ text: String, to sessionID: UUID) async throws {}

        func process(for sessionID: UUID) -> PTYProcessProtocol? {
            processes[sessionID]
        }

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
            let id = UUID()
            let session = Session(
                id: id,
                title: title,
                goal: goal,
                agent: agent,
                model: model,
                effort: effort,
                projectID: nil,
                workingDirectory: projectFolder ?? home,
                startingMode: initialMode,
                agentSessionID: id.uuidString,
                linkedIssue: linkedIssue
            )
            try? repository.save(session)
            let proc = MockPTYProcess()
            try? proc.start(
                executable: URL(fileURLWithPath: "/usr/bin/env"),
                arguments: [],
                environment: [:],
                workingDirectory: session.workingDirectory,
                initialSize: PTYSize(cols: 80, rows: 24)
            )
            processes[id] = proc
            startedCount += 1
            _ = refreshSnapshot(in: store)
            if selectAfterCreating {
                store.selectedSessionID = id
            }
            return id
        }

        func restartSession(sessionID: UUID, fresh: Bool, in store: AppStore) async {
            _ = await terminate(sessionID: sessionID, includingDetached: true)
            guard let session = try? repository.loadAll().sessions.first(where: { $0.id == sessionID }) else { return }
            try? await startSession(session, deliverGoal: false)
        }

        func deleteSession(sessionID: UUID, deleteWorktree: Bool, deleteBranch: Bool, in store: AppStore) async {
            processes.removeValue(forKey: sessionID)?.terminate()
            try? repository.delete(sessionID: sessionID)
            if store.selectedSessionID == sessionID {
                store.selectedSessionID = nil
            }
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

        func startSession(_ session: Session, deliverGoal: Bool) async throws {
            var updated = session
            updated.status = .working
            try? repository.save(updated)
            let proc = MockPTYProcess()
            try? proc.start(
                executable: URL(fileURLWithPath: "/usr/bin/env"),
                arguments: [],
                environment: [:],
                workingDirectory: session.workingDirectory,
                initialSize: PTYSize(cols: 80, rows: 24)
            )
            processes[session.id] = proc
            startedCount += 1
            if let store {
                _ = refreshSnapshot(in: store)
            }
        }

        func terminate(sessionID: UUID, includingDetached: Bool) async -> Bool {
            if let entered = onTerminateEntered {
                onTerminateEntered = nil
                entered.fulfill()
                await withCheckedContinuation { continuation in
                    releaseContinuation = continuation
                }
            }
            processes.removeValue(forKey: sessionID)?.terminate()
            return true
        }

        func shutdown() {}
    }

    private func handoffService(driver: MockCorePilotDriver) -> HandoffService {
        let claude = ClaudeTranscriptCodec(homeDirectory: home)
        let codex = CodexTranscriptCodec(homeDirectory: home)
        let readers: [any TranscriptReading] = [claude, codex]
        let writers: [any TranscriptWriting] = [claude, codex]
        return HandoffService(
            processManager: driver,
            registry: TranscriptCodecRegistry(readers: readers, writers: writers)
        )
    }

    private func seedClaudeTranscript(for session: Session) throws {
        let id = try XCTUnwrap(session.agentSessionID)
        let directory = home
            .appendingPathComponent(".claude/projects", isDirectory: true)
            .appendingPathComponent(
                ClaudeTranscriptCodec.projectSlug(for: session.workingDirectory),
                isDirectory: true
            )
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let lines = [
            #"{"type":"user","uuid":"u1","sessionId":"\#(id)","timestamp":"2026-09-08T01:18:36Z","message":{"role":"user","content":"list the files"}}"#,
            #"{"type":"assistant","uuid":"a1","parentUuid":"u1","sessionId":"\#(id)","timestamp":"2026-09-08T01:18:37Z","message":{"role":"assistant","content":[{"type":"text","text":"on it"}]}}"#
        ]
        try lines.joined(separator: "\n")
            .write(to: directory.appendingPathComponent("\(id).jsonl"), atomically: true, encoding: .utf8)
    }

    private func waitUntil(
        _ condition: () -> Bool,
        timeout: Duration = .seconds(2),
        file: StaticString = #filePath,
        line: UInt = #line
    ) async {
        let deadline = ContinuousClock.now.advanced(by: timeout)
        while ContinuousClock.now < deadline {
            if condition() { return }
            await Task.yield()
            try? await Task.sleep(for: .milliseconds(10))
        }
        XCTFail("condition not met within \(timeout)", file: file, line: line)
    }

    private func makeStore(terminateEntered: XCTestExpectation? = nil) throws -> (AppStore, MockCorePilotDriver) {
        let repository = try GRDBSessionRepository()
        let driver = MockCorePilotDriver(repository: repository, home: home)
        driver.onTerminateEntered = terminateEntered
        let store = AppStore(
            repository: repository,
            gitService: MockGitService(),
            worktreeBaseDirectoryProvider: { URL(fileURLWithPath: "/tmp/worktrees") },
            handoffService: handoffService(driver: driver),
            corePilot: driver
        )
        return (store, driver)
    }

    private func startedSession(in store: AppStore) async throws -> Session {
        await store.createSession(
            title: "Handoff subject",
            goal: "Move me",
            agent: .claudeCode,
            projectFolder: nil,
            checkoutMode: .mainCheckout
        )
        return try XCTUnwrap(store.sessions.first)
    }

    func testDeleteDuringStalledRestartDoesNotLaunchOrResurrectSession() async throws {
        let entered = expectation(description: "restart reached stop")
        let (store, driver) = try makeStore(terminateEntered: entered)
        let session = try await startedSession(in: store)

        let restart = Task { await store.restartSession(sessionID: session.id) }
        await fulfillment(of: [entered], timeout: 2)
        let delete = Task { await store.deleteSession(sessionID: session.id, deleteWorktree: false) }
        await waitUntil { store.sessions.isEmpty }
        XCTAssertTrue(try store.repository.loadAll().sessions.isEmpty)

        driver.releaseStalledTerminate()
        await restart.value
        await delete.value
        XCTAssertEqual(driver.startedCount, 1)
        XCTAssertNil(store.process(for: session.id))
        XCTAssertTrue(try store.repository.loadAll().sessions.isEmpty)
    }

    func testDeleteDuringStalledHandoffDiscardsDestinationAndRejectsConcurrentRestart() async throws {
        let entered = expectation(description: "handoff reached stop")
        let (store, driver) = try makeStore(terminateEntered: entered)
        let session = try await startedSession(in: store)
        try seedClaudeTranscript(for: session)

        let handoff = Task { await store.handoffSession(sessionID: session.id, to: .codexCLI) }
        await fulfillment(of: [entered], timeout: 2)
        await store.restartSession(sessionID: session.id)
        XCTAssertNotNil(store.lastOperationError)
        XCTAssertEqual(driver.startedCount, 1)

        let delete = Task { await store.deleteSession(sessionID: session.id, deleteWorktree: false) }
        await waitUntil { store.sessions.isEmpty }
        driver.releaseStalledTerminate()
        await handoff.value
        await delete.value

        XCTAssertEqual(driver.startedCount, 1)
        XCTAssertNil(store.process(for: session.id))
        XCTAssertTrue(try store.repository.loadAll().sessions.isEmpty)
        let codexFiles = FileManager.default.enumerator(
            at: home.appendingPathComponent(".codex"),
            includingPropertiesForKeys: nil
        )?.allObjects.compactMap { $0 as? URL } ?? []
        XCTAssertFalse(codexFiles.contains { $0.pathExtension == "jsonl" })
    }

    func testHandoffSwitchesAgentAndKeepsTheSourceUntilProbationEnds() async throws {
        let (store, _) = try makeStore()
        let session = try await startedSession(in: store)
        try seedClaudeTranscript(for: session)

        await store.handoffSession(sessionID: session.id, to: .codexCLI)

        let moved = try XCTUnwrap(store.sessions.first)
        XCTAssertNil(store.lastOperationError)
        XCTAssertEqual(moved.agent, .codexCLI)
        XCTAssertNotNil(moved.pendingHandoff, "still on probation")
        XCTAssertEqual(moved.pendingHandoff?.sourceAgent, .claudeCode)
        XCTAssertNotNil(moved.nativeTranscriptPath)

        let (_, persisted) = try XCTUnwrap(store.repository.loadAll())
        XCTAssertEqual(persisted.first?.agent, .codexCLI)
    }

    func testADestinationThatDiesInProbationRollsBackInsteadOfClearingTheSession() async throws {
        let (store, _) = try makeStore()
        let session = try await startedSession(in: store)
        try seedClaudeTranscript(for: session)

        await store.handoffSession(sessionID: session.id, to: .codexCLI)
        XCTAssertEqual(store.sessions.first?.agent, .codexCLI)

        store.applyCoreProcessExit(sessionID: session.id, exit: .status(1))
        await waitUntil { store.sessions.first?.pendingHandoff == nil }

        let restored = try XCTUnwrap(store.sessions.first)
        XCTAssertEqual(restored.agent, .claudeCode, "returned to the agent it came from")
        XCTAssertEqual(restored.agentSessionID, session.agentSessionID, "the rollback kept the identity")
        XCTAssertNil(restored.pendingHandoff)
        XCTAssertNotEqual(restored.status, .crashed)
        XCTAssertTrue(
            store.lastOperationError?.contains("returned to") == true,
            "the user is told what happened, got: \(store.lastOperationError ?? "nil")"
        )
    }

    func testHandoffTargetsExcludeTheCurrentAgentAndUnwritableOnes() async throws {
        let (store, _) = try makeStore()
        let session = try await startedSession(in: store)

        let targets = store.handoffTargets(for: session)
        XCTAssertTrue(targets.contains(.codexCLI))
        XCTAssertFalse(targets.contains(.claudeCode))
        XCTAssertFalse(targets.contains(.antigravity))
    }

    func testHandoffWithNoTranscriptReportsWhyInsteadOfMovingTheSession() async throws {
        let (store, _) = try makeStore()
        let session = try await startedSession(in: store)

        await store.handoffSession(sessionID: session.id, to: .codexCLI)

        XCTAssertEqual(store.sessions.first?.agent, .claudeCode, "the session is untouched")
        XCTAssertNil(store.sessions.first?.pendingHandoff)
        XCTAssertNotNil(store.lastOperationError)
        let process = try XCTUnwrap(store.process(for: session.id) as? MockPTYProcess)
        XCTAssertTrue(process.isRunning, "plan failure must not kill the source")
    }

    func testDeleteDuringHandoffProbationCleansDestinationAndDropsProbation() async throws {
        let (store, _) = try makeStore()
        let session = try await startedSession(in: store)
        try seedClaudeTranscript(for: session)

        await store.handoffSession(sessionID: session.id, to: .codexCLI)
        let moved = try XCTUnwrap(store.sessions.first)
        XCTAssertNotNil(moved.pendingHandoff)
        let destination = try XCTUnwrap(moved.nativeTranscriptPath)
        XCTAssertTrue(FileManager.default.fileExists(atPath: destination.path))

        await store.deleteSession(sessionID: session.id, deleteWorktree: false)

        XCTAssertTrue(store.sessions.isEmpty)
        XCTAssertFalse(
            FileManager.default.fileExists(atPath: destination.path),
            "destination transcript must not be orphaned (#41)"
        )
    }
}
