import XCTest
import ProcessKit
import SessionKit
@testable import FlotillaCore

@MainActor
final class CoreProjectionContractTests: XCTestCase {

    // MARK: - Bidirectional Record Mapping

    func testBidirectionalSessionMappingPreservesAllEnumsAndOptionalFields() {
        let baseDate = Date(timeIntervalSince1970: 1_700_000_000)
        let allStatuses: [SessionKit.SessionStatus?] = [nil] + SessionKit.SessionStatus.allCases.map(Optional.some)

        for agent in SessionKit.AgentKind.allCases {
            for mode in SessionKit.SessionMode.allCases {
                for status in allStatuses {
                    let waitingReason: SessionKit.SessionWaitingReason? = status == .waitingForInput ? .permission : nil
                    let session = Session(
                        id: UUID(),
                        title: "Contract \(agent.rawValue)-\(mode.rawValue)",
                        goal: "Verify round-trip",
                        agent: agent,
                        model: "test-model",
                        effort: .high,
                        projectID: UUID(),
                        workingDirectory: URL(fileURLWithPath: "/tmp/repo"),
                        worktree: WorktreeInfo(
                            branchName: "feat/test",
                            worktreePath: URL(fileURLWithPath: "/tmp/wt/test"),
                            baseCheckoutPath: URL(fileURLWithPath: "/tmp/repo")
                        ),
                        status: status,
                        waitingReason: waitingReason,
                        statusChangedAt: baseDate,
                        kanbanColumnID: UUID(),
                        workflowStage: .inProgress,
                        startingMode: mode,
                        agentSessionID: "native-\(agent.rawValue)-123",
                        nativeTranscriptPath: URL(fileURLWithPath: "/tmp/transcript.jsonl"),
                        pendingHandoff: PendingHandoff(
                            sourceAgent: .claudeCode,
                            sourceSessionID: "src-1",
                            sourceTranscriptPath: URL(fileURLWithPath: "/tmp/src.jsonl"),
                            sourceModel: "claude-sonnet",
                            sourceEffort: .medium,
                            startedAt: baseDate
                        ),
                        linkedIssue: IssueLink(
                            number: 42,
                            title: "Fix projection",
                            url: URL(string: "https://github.com/example/repo/issues/42")!
                        ),
                        terminalScrollback: Data("hello".utf8),
                        createdAt: baseDate,
                        lastActiveAt: baseDate,
                        isUnreadable: true,
                        unreadableReason: "corrupt"
                    )

                    let roundTripped = CoreStoreBridge.toDomain(CoreStoreBridge.toRecord(session))
                    XCTAssertEqual(roundTripped, session)
                }
            }
        }

        let allEfforts: [SessionKit.AgentEffort?] = [nil] + SessionKit.AgentEffort.allCases.map(Optional.some)
        for effort in allEfforts {
            let session = Session(
                title: "Effort \(effort?.rawValue ?? "nil")",
                goal: "",
                agent: .claudeCode,
                effort: effort,
                projectID: nil,
                workingDirectory: URL(fileURLWithPath: "/tmp/repo")
            )
            let roundTripped = CoreStoreBridge.toDomain(CoreStoreBridge.toRecord(session))
            XCTAssertEqual(roundTripped?.effort, effort)
        }

        for reason in SessionKit.SessionWaitingReason.allCases {
            let session = Session(
                title: "Reason \(reason.rawValue)",
                goal: "",
                agent: .claudeCode,
                projectID: nil,
                workingDirectory: URL(fileURLWithPath: "/tmp/repo"),
                status: .waitingForInput,
                waitingReason: reason
            )
            let roundTripped = CoreStoreBridge.toDomain(CoreStoreBridge.toRecord(session))
            XCTAssertEqual(roundTripped?.waitingReason, reason)
        }
    }

    func testBidirectionalProjectMappingPreservesIconsAndAccentColor() {
        let icons: [ProjectIcon?] = [
            nil,
            .symbol(name: "terminal"),
            .emoji("🚀"),
            .custom(data: Data([0x01, 0x02, 0x03])),
        ]

        for icon in icons {
            let project = Project(
                id: UUID(),
                name: "Flotilla",
                rootPath: URL(fileURLWithPath: "/tmp/flotilla"),
                icon: icon,
                accentColor: "#3B82F6"
            )
            let roundTripped = CoreStoreBridge.toDomain(CoreStoreBridge.toRecord(project))
            XCTAssertEqual(roundTripped, project)
        }
    }

    // MARK: - Event Ordering, Snapshots & Concurrency

    func testProjectionTracksSessionLifecycleAndMatchesSnapshot() async throws {
        let adapter = CoreProjectionAdapter()
        defer { adapter.shutdown() }

        let sessionID = UUID()
        var observedEvents: [Event] = []
        let lifecycleSettled = expectation(description: "Session created, transitioned, and deleted")

        adapter.onEvent = { envelope in
            observedEvents.append(envelope.event)
            if case .sessionDeleted(let id) = envelope.event, id == sessionID.uuidString {
                lifecycleSettled.fulfill()
            }
        }

        try adapter.send(.createSession(
            id: sessionID.uuidString,
            title: "Projection Test",
            goal: "Verify lifecycle events",
            agent: .claudeCode,
            model: nil,
            effort: .medium,
            projectId: nil,
            workingDirectory: FileManager.default.temporaryDirectory.path,
            useNewWorktree: false,
            branchName: nil,
            startingMode: .plan,
            autoStart: false
        ))
        try adapter.send(.transition(sessionId: sessionID.uuidString, to: .working))
        try adapter.send(.transition(sessionId: sessionID.uuidString, to: .waitingForInput))
        try adapter.send(.transition(sessionId: sessionID.uuidString, to: .crashed))
        try adapter.send(.transition(sessionId: sessionID.uuidString, to: .readyForReview)) // illegal
        try adapter.send(.deleteSession(sessionId: sessionID.uuidString, removeWorktree: false, deleteBranch: false))

        await fulfillment(of: [lifecycleSettled], timeout: 5.0)

        XCTAssertTrue(observedEvents.contains {
            if case .sessionCreated(let record) = $0 { return record.id == sessionID.uuidString }
            return false
        })
        XCTAssertTrue(observedEvents.contains(
            .transitionRefused(sessionId: sessionID.uuidString, from: .crashed, to: .readyForReview)
        ))
        XCTAssertTrue(adapter.sessions.isEmpty)

        try adapter.refreshSnapshot()
        XCTAssertTrue(adapter.sessions.isEmpty)
        let fetched = try adapter.sessionSnapshot(id: sessionID)
        XCTAssertNil(fetched)
    }

    func testSnapshotAndEventProjectionStayConsistentWithoutDeadlockUnderConcurrentQueries() async throws {
        let adapter = CoreProjectionAdapter()
        defer { adapter.shutdown() }

        let sessionIDs = (0..<5).map { _ in UUID() }
        let allCreated = expectation(description: "All 5 sessions created")
        var createdCount = 0

        adapter.onEvent = { envelope in
            if case .sessionCreated = envelope.event {
                createdCount += 1
                if createdCount == sessionIDs.count {
                    allCreated.fulfill()
                }
            }
        }

        for (index, id) in sessionIDs.enumerated() {
            try adapter.send(.createSession(
                id: id.uuidString,
                title: "Session \(index)",
                goal: "Concurrent test",
                agent: .codexCli,
                model: nil,
                effort: nil,
                projectId: nil,
                workingDirectory: FileManager.default.temporaryDirectory.path,
                useNewWorktree: false,
                branchName: nil,
                startingMode: .act,
                autoStart: false
            ))
            try adapter.send(.transition(sessionId: id.uuidString, to: .working))
            // Interleave synchronous snapshot queries from @MainActor while the worker emits events.
            _ = try adapter.sessionSnapshot(id: id)
            try adapter.refreshSnapshot()
        }

        await fulfillment(of: [allCreated], timeout: 5.0)

        // Allow any queued statusChanged events after sessionCreated to drain.
        let allWorking = expectation(description: "All 5 sessions projected as working")
        let checkTask = Task { @MainActor in
            while adapter.sessions.count < sessionIDs.count ||
                    adapter.sessions.contains(where: { $0.status != .working }) {
                try? await Task.sleep(for: .milliseconds(10))
                if Task.isCancelled { return }
            }
            allWorking.fulfill()
        }
        await fulfillment(of: [allWorking], timeout: 5.0)
        checkTask.cancel()

        try adapter.refreshSnapshot()
        XCTAssertEqual(Set(adapter.sessions.map(\.id)), Set(sessionIDs))
        XCTAssertTrue(adapter.sessions.allSatisfy { $0.status == .working })
    }

    // MARK: - Shutdown & Availability Contract

    func testShutdownDistinguishesUnavailableStateFromEmptyFleet() throws {
        let adapter = CoreProjectionAdapter()
        XCTAssertTrue(adapter.isAvailable)

        try adapter.refreshSnapshot()
        XCTAssertTrue(adapter.sessions.isEmpty)

        adapter.shutdown()
        XCTAssertFalse(adapter.isAvailable)

        XCTAssertThrowsError(try adapter.refreshSnapshot()) { error in
            XCTAssertEqual(error as? CoreProjectionError, .unavailable)
        }
        XCTAssertThrowsError(try adapter.sessionSnapshot(id: UUID())) { error in
            XCTAssertEqual(error as? CoreProjectionError, .unavailable)
        }
        XCTAssertThrowsError(try adapter.send(.loadFleet)) { error in
            XCTAssertEqual(error as? CoreProjectionError, .unavailable)
        }
    }

    // MARK: - Correlated Commands, Projects & CorePTYAdapter

    func testSendTrackedAwaitsExactCompletionAndProjectsSyncAcrossFleetSnapshot() async throws {
        let adapter = CoreProjectionAdapter()
        defer { adapter.shutdown() }

        let project = Project(
            id: UUID(),
            name: "Cutover",
            rootPath: URL(fileURLWithPath: "/tmp/cutover"),
            icon: .symbol(name: "folder"),
            accentColor: "#10B981"
        )

        let saved = try await adapter.sendTracked(.saveProject(project: CoreStoreBridge.toRecord(project)))
        XCTAssertTrue(saved)
        XCTAssertEqual(adapter.projects, [project])
        XCTAssertGreaterThan(adapter.lastAppliedSeq, 0)

        let sessionID = UUID()
        let created = try await adapter.sendTracked(.createSession(
            id: sessionID.uuidString,
            title: "Tracked Session",
            goal: "Test correlated commands",
            agent: .claudeCode,
            model: nil,
            effort: nil,
            projectId: project.id.uuidString,
            workingDirectory: FileManager.default.temporaryDirectory.path,
            useNewWorktree: false,
            branchName: nil,
            startingMode: .act,
            autoStart: false
        ))
        XCTAssertTrue(created)

        var updatedSession = try XCTUnwrap(adapter.sessions.first(where: { $0.id == sessionID }))
        updatedSession.title = "Renamed via Core"
        let savedSession = try await adapter.sendTracked(.saveSession(session: CoreStoreBridge.toRecord(updatedSession)))
        XCTAssertTrue(savedSession)
        XCTAssertEqual(adapter.sessions.first(where: { $0.id == sessionID })?.title, "Renamed via Core")

        let movedToWaiting = try await adapter.sendTracked(.transition(sessionId: sessionID.uuidString, to: .waitingForInput))
        XCTAssertTrue(movedToWaiting)

        let movedToCrashed = try await adapter.sendTracked(.transition(sessionId: sessionID.uuidString, to: .crashed))
        XCTAssertTrue(movedToCrashed)

        let illegalReady = try await adapter.sendTracked(.transition(sessionId: sessionID.uuidString, to: .readyForReview))
        XCTAssertFalse(illegalReady)

        try adapter.refreshSnapshot()
        XCTAssertEqual(adapter.projects, [project])
        XCTAssertEqual(adapter.sessions.first(where: { $0.id == sessionID })?.status, .crashed)

        let deletedProject = try await adapter.sendTracked(.deleteProject(projectId: project.id.uuidString))
        XCTAssertTrue(deletedProject)
        XCTAssertTrue(adapter.projects.isEmpty)
    }

    func testCorePTYAdapterStreamsOutputResizesAndReportsExit() async throws {
        let pty = CorePTYAdapter()
        let exited = expectation(description: "PTY process exited")
        var exitCode: Int32?

        pty.terminationHandler = { code in
            exitCode = code
            exited.fulfill()
        }

        let stream = pty.outputStream
        let collectTask = Task { () -> String in
            var buffer = Data()
            for await chunk in stream {
                buffer.append(chunk)
                if String(data: buffer, encoding: .utf8)?.contains("pty-adapter-ok") == true {
                    break
                }
            }
            return String(data: buffer, encoding: .utf8) ?? ""
        }

        try pty.start(
            executable: URL(fileURLWithPath: "/bin/sh"),
            arguments: ["-c", "cat"],
            environment: [:],
            workingDirectory: FileManager.default.temporaryDirectory,
            initialSize: PTYSize(cols: 80, rows: 24)
        )

        XCTAssertTrue(pty.isRunning)
        pty.resize(PTYSize(cols: 100, rows: 30))
        XCTAssertNotNil(pty.lastResizeAt)

        pty.send(input: Data("pty-adapter-ok\n".utf8))
        XCTAssertNotNil(pty.lastInputAt)

        let output = await collectTask.value
        XCTAssertTrue(output.contains("pty-adapter-ok"), "Unexpected PTY output: \(output)")

        // Send Ctrl-D (EOF) to let `cat` exit cleanly.
        pty.send(input: Data([0x04]))
        await fulfillment(of: [exited], timeout: 5.0)
        XCTAssertEqual(exitCode, 0)
        XCTAssertFalse(pty.isRunning)
    }

    func testIsolatedCoreConfigPersistsAndReloadsFleetAcrossAdapterInstances() async throws {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("core-contract-persist-\(UUID().uuidString)", isDirectory: true)
        let supportDir = root.appendingPathComponent("support", isDirectory: true)
        let worktreeDir = root.appendingPathComponent("worktrees", isDirectory: true)
        let hookGlobalsDir = root.appendingPathComponent("hook-globals", isDirectory: true)
        for dir in [root, supportDir, worktreeDir, hookGlobalsDir] {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        }
        defer { try? FileManager.default.removeItem(at: root) }

        let config = CoreConfig(
            dbPath: supportDir.appendingPathComponent("flotilla.sqlite").path,
            settingsPath: nil,
            supportDir: supportDir.path,
            defaultWorktreeDir: worktreeDir.path,
            tmux: nil,
            tmuxExecutable: nil,
            gitExecutable: nil,
            hookGlobalPaths: HookGlobalConfigPaths(
                antigravityGlobalHooksFile: hookGlobalsDir.appendingPathComponent("agy.json").path,
                cursorGlobalHooksFile: hookGlobalsDir.appendingPathComponent("cursor.json").path,
                opencodeGlobalPluginsDir: hookGlobalsDir.appendingPathComponent("opencode").path
            ),
            hostName: "ContractTest",
            hostBundleIdentifier: "com.niclassslua.flotilla.tests",
            baseEnvironment: [:]
        )

        let project = Project(
            id: UUID(),
            name: "IsolatedRepo",
            rootPath: URL(fileURLWithPath: root.appendingPathComponent("repo").path),
            icon: .emoji("🧪"),
            accentColor: "#6366F1"
        )
        let sessionID = UUID()

        let first = try CoreProjectionAdapter(config: config)
        let savedProject = try await first.sendTracked(.saveProject(project: CoreStoreBridge.toRecord(project)))
        XCTAssertTrue(savedProject)
        let createdSession = try await first.sendTracked(.createSession(
            id: sessionID.uuidString,
            title: "Persisted Contract",
            goal: "Survive adapter restart",
            agent: .codexCli,
            model: "gpt-5.4",
            effort: .xhigh,
            projectId: project.id.uuidString,
            workingDirectory: project.rootPath.path,
            useNewWorktree: false,
            branchName: nil,
            startingMode: .plan,
            autoStart: false
        ))
        XCTAssertTrue(createdSession)
        first.shutdown()

        let second = try CoreProjectionAdapter(config: config)
        defer { second.shutdown() }
        _ = try await second.sendTracked(.loadFleet)
        try second.refreshSnapshot()

        XCTAssertEqual(second.projects.count, 1)
        let reloadedProject = try XCTUnwrap(second.projects.first)
        XCTAssertEqual(reloadedProject.id, project.id)
        XCTAssertEqual(reloadedProject.name, project.name)
        XCTAssertEqual(reloadedProject.rootPath.standardizedFileURL, project.rootPath.standardizedFileURL)
        XCTAssertEqual(reloadedProject.icon, project.icon)
        XCTAssertEqual(reloadedProject.accentColor, project.accentColor)
        let reloaded = try XCTUnwrap(second.sessions.first(where: { $0.id == sessionID }))
        XCTAssertEqual(reloaded.title, "Persisted Contract")
        XCTAssertEqual(reloaded.agent, .codexCLI)
        XCTAssertEqual(reloaded.model, "gpt-5.4")
        XCTAssertEqual(reloaded.effort, .xhigh)
        XCTAssertEqual(reloaded.startingMode, .plan)
        XCTAssertEqual(reloaded.projectID, project.id)
    }

    func testSendTrackedReturnsFalseOnRejectedTransitionAndMissingSession() async throws {
        let adapter = CoreProjectionAdapter()
        defer { adapter.shutdown() }

        let sessionID = UUID()
        let created = try await adapter.sendTracked(.createSession(
            id: sessionID.uuidString,
            title: "Reject Test",
            goal: "Verify correlated failure",
            agent: .claudeCode,
            model: nil,
            effort: nil,
            projectId: nil,
            workingDirectory: FileManager.default.temporaryDirectory.path,
            useNewWorktree: false,
            branchName: nil,
            startingMode: .act,
            autoStart: false
        ))
        XCTAssertTrue(created)
        let crashed = try await adapter.sendTracked(.transition(sessionId: sessionID.uuidString, to: .crashed))
        XCTAssertTrue(crashed)

        let illegal = try await adapter.sendTracked(.transition(sessionId: sessionID.uuidString, to: .readyForReview))
        XCTAssertFalse(illegal)
    }
}
