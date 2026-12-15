import XCTest
import CompanionKit
import FlotillaCore
import GitKit
import PersistenceKit
import ProcessKit
import SessionKit
import SettingsKit
@testable import Flotilla

@MainActor
final class CorePilotDriverTests: XCTestCase {
    private struct IsolatedHarness {
        let root: URL
        let supportDir: URL
        let dbPath: URL
        let worktreeDir: URL
        let hookGlobalsDir: URL
        let binDir: URL
        let fakeHome: URL
        let socketName: String
        let tmuxURL: URL
        let gitURL: URL
        let config: CoreConfig
        let priorSocket: String?
        let priorSupportDir: String?
        let priorTestMode: String?
        let priorHome: String?

        func cleanup() {
            let kill = Process()
            kill.executableURL = tmuxURL
            kill.arguments = ["-L", socketName, "kill-server"]
            kill.standardOutput = FileHandle.nullDevice
            kill.standardError = FileHandle.nullDevice
            try? kill.run()
            kill.waitUntilExit()

            restoreEnv("FLOTILLA_TMUX_SOCKET", value: priorSocket)
            restoreEnv("FLOTILLA_SUPPORT_DIR", value: priorSupportDir)
            restoreEnv("FLOTILLA_TMUX_TEST_MODE", value: priorTestMode)
            restoreEnv("HOME", value: priorHome)
            try? FileManager.default.removeItem(at: root)
        }

        private func restoreEnv(_ key: String, value: String?) {
            if let value {
                setenv(key, value, 1)
            } else {
                unsetenv(key)
            }
        }
    }

    private func makeHarness() throws -> IsolatedHarness {
        let locator = PATHExecutableLocator()
        guard let tmuxURL = locator.locate("tmux") else {
            throw XCTSkip("tmux is required for CorePilotDriverTests")
        }
        guard let gitURL = locator.locate("git") else {
            throw XCTSkip("git is required for CorePilotDriverTests")
        }

        let fm = FileManager.default
        let root = fm.temporaryDirectory
            .appendingPathComponent("core-pilot-driver-\(UUID().uuidString)", isDirectory: true)
        let supportDir = root.appendingPathComponent("support", isDirectory: true)
        let worktreeDir = root.appendingPathComponent("worktrees", isDirectory: true)
        let hookGlobalsDir = root.appendingPathComponent("hook-globals", isDirectory: true)
        let fakeHome = root.appendingPathComponent("home", isDirectory: true)
        let binDir = fakeHome.appendingPathComponent(".local/bin", isDirectory: true)
        let dbPath = supportDir.appendingPathComponent("flotilla.sqlite")

        for dir in [root, supportDir, worktreeDir, hookGlobalsDir, fakeHome, binDir] {
            try fm.createDirectory(at: dir, withIntermediateDirectories: true)
        }

        let mockScript = """
        #!/bin/sh
        for arg in "$@"; do
          case "$arg" in
            --version|-v|-V) echo "1.0.0-mock"; exit 0 ;;
          esac
        done
        stty -ixon 2>/dev/null || true
        echo "Mock agent ready"
        exec /bin/cat
        """
        for tool in ["claude", "codex", "opencode", "agy", "cursor-agent"] {
            let toolURL = binDir.appendingPathComponent(tool)
            try mockScript.write(to: toolURL, atomically: true, encoding: .utf8)
            try fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: toolURL.path)
        }

        let env = ProcessInfo.processInfo.environment
        let priorSocket = env["FLOTILLA_TMUX_SOCKET"]
        let priorSupportDir = env["FLOTILLA_SUPPORT_DIR"]
        let priorTestMode = env["FLOTILLA_TMUX_TEST_MODE"]
        let priorHome = env["HOME"]

        let socketName = "flotilla-unit-\(UUID().uuidString.prefix(8))"
        setenv("FLOTILLA_TMUX_SOCKET", socketName, 1)
        setenv("FLOTILLA_SUPPORT_DIR", supportDir.path, 1)
        setenv("FLOTILLA_TMUX_TEST_MODE", "1", 1)
        setenv("HOME", fakeHome.path, 1)

        var baseEnv = env
        let existingPath = env["PATH"] ?? "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin"
        baseEnv["PATH"] = "\(binDir.path):\(existingPath)"
        baseEnv["HOME"] = fakeHome.path
        baseEnv["FLOTILLA_TMUX_SOCKET"] = socketName
        baseEnv["FLOTILLA_SUPPORT_DIR"] = supportDir.path
        baseEnv["FLOTILLA_TMUX_TEST_MODE"] = "1"

        let tmuxConfig = TmuxSessionWrapping.defaultConfiguration(
            supportDirectory: supportDir,
            socketName: socketName,
            fallbackIfUnavailable: false
        ).ffi

        let config = CoreConfig(
            dbPath: dbPath.path,
            settingsPath: nil,
            supportDir: supportDir.path,
            defaultWorktreeDir: worktreeDir.path,
            tmux: tmuxConfig,
            tmuxExecutable: tmuxURL.path,
            gitExecutable: gitURL.path,
            hookGlobalPaths: HookGlobalConfigPaths(
                antigravityGlobalHooksFile: hookGlobalsDir.appendingPathComponent("agy.json").path,
                cursorGlobalHooksFile: hookGlobalsDir.appendingPathComponent("cursor.json").path,
                opencodeGlobalPluginsDir: hookGlobalsDir.appendingPathComponent("opencode").path
            ),
            hostName: "CorePilotTest",
            hostBundleIdentifier: "com.niclassslua.flotilla.tests",
            baseEnvironment: baseEnv
        )

        return IsolatedHarness(
            root: root,
            supportDir: supportDir,
            dbPath: dbPath,
            worktreeDir: worktreeDir,
            hookGlobalsDir: hookGlobalsDir,
            binDir: binDir,
            fakeHome: fakeHome,
            socketName: socketName,
            tmuxURL: tmuxURL,
            gitURL: gitURL,
            config: config,
            priorSocket: priorSocket,
            priorSupportDir: priorSupportDir,
            priorTestMode: priorTestMode,
            priorHome: priorHome
        )
    }

    private func makeGitRepo(at path: URL, gitURL: URL) throws {
        try FileManager.default.createDirectory(at: path, withIntermediateDirectories: true)
        try runGit(["init", "-b", "main"], at: path, gitURL: gitURL)
        try "# Repo\n".write(to: path.appendingPathComponent("README.md"), atomically: true, encoding: .utf8)
        try runGit(["add", "README.md"], at: path, gitURL: gitURL)
        try runGit(
            ["-c", "user.name=Flotilla Tests", "-c", "user.email=tests@example.com", "commit", "-m", "init"],
            at: path,
            gitURL: gitURL
        )
    }

    private func runGit(_ arguments: [String], at path: URL, gitURL: URL) throws {
        let process = Process()
        process.executableURL = gitURL
        process.arguments = arguments
        process.currentDirectoryURL = path
        process.standardOutput = FileHandle.nullDevice
        let errPipe = Pipe()
        process.standardError = errPipe
        try process.run()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else {
            let err = String(decoding: errPipe.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
            XCTFail("git \(arguments.joined(separator: " ")) failed (\(process.terminationStatus)): \(err)")
            throw NSError(domain: "CorePilotDriverTests", code: Int(process.terminationStatus))
        }
    }

    private func makeStore(harness: IsolatedHarness) async throws -> (store: AppStore, adapter: CoreProjectionAdapter) {
        let adapter = try CoreProjectionAdapter(config: harness.config)
        let driver = CorePilotDriver(projection: adapter)
        let repository = try GRDBSessionRepository(path: harness.dbPath)
        let store = AppStore(
            repository: repository,
            gitService: GitService(gitExecutable: harness.gitURL),
            worktreeBaseDirectoryProvider: { harness.worktreeDir },
            supportDirectory: harness.supportDir,
            corePilot: driver
        )
        // Yield so CorePilotDriver.attach's initial restoreAll task enqueues,
        // then flush the single-threaded Core FIFO queue before creating sessions.
        await Task.yield()
        _ = try await adapter.sendTracked(.loadFleet)
        return (store, adapter)
    }

    private func waitForRunningProcess(
        in store: AppStore,
        sessionID: UUID,
        harness: IsolatedHarness,
        timeout: TimeInterval = 10.0
    ) async throws -> PTYProcessProtocol {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if let proc = store.process(for: sessionID), proc.isRunning {
                return proc
            }
            try await Task.sleep(for: .milliseconds(50))
        }
        let ls = Process()
        ls.executableURL = harness.tmuxURL
        ls.arguments = ["-L", harness.socketName, "list-sessions"]
        let pipe = Pipe()
        ls.standardOutput = pipe
        ls.standardError = pipe
        try? ls.run()
        ls.waitUntilExit()
        let lsOut = String(decoding: pipe.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        let proc = store.process(for: sessionID)
        XCTFail("Timed out waiting for running CorePTYAdapter for session \(sessionID); procExists=\(proc != nil), isRunning=\(proc?.isRunning ?? false), lastCreationError=\(store.lastCreationError ?? "nil"), lastOperationError=\(store.lastOperationError ?? "nil"), status=\(String(describing: store.sessions.first(where: { $0.id == sessionID })?.status)), tmuxLs=\(lsOut)")
        throw NSError(domain: "CorePilotDriverTests", code: 2)
    }

    private func waitForTmuxPaneText(
        _ needle: String,
        sessionID: UUID,
        harness: IsolatedHarness,
        timeout: TimeInterval = 5.0
    ) async throws {
        let target = TmuxSessionWrapping.sessionName(for: sessionID)
        let deadline = Date().addingTimeInterval(timeout)
        var lastCapture = ""
        while Date() < deadline {
            let proc = Process()
            proc.executableURL = harness.tmuxURL
            proc.arguments = ["-L", harness.socketName, "capture-pane", "-p", "-t", target]
            let pipe = Pipe()
            proc.standardOutput = pipe
            proc.standardError = FileHandle.nullDevice
            try? proc.run()
            proc.waitUntilExit()
            if proc.terminationStatus == 0 {
                lastCapture = String(decoding: pipe.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
                if lastCapture.contains(needle) {
                    return
                }
            }
            try await Task.sleep(for: .milliseconds(50))
        }
        XCTFail("Expected tmux pane \(target) to contain '\(needle)'. Last capture:\n\(lastCapture)")
    }

    /// A non-UTF-8 client shows every non-ASCII character as `_`.
    private func waitForUTF8Client(harness: IsolatedHarness, timeout: TimeInterval = 5.0) async throws {
        let deadline = Date().addingTimeInterval(timeout)
        var flags = ""
        while Date() < deadline {
            let proc = Process()
            proc.executableURL = harness.tmuxURL
            proc.arguments = ["-L", harness.socketName, "list-clients", "-F", "#{client_utf8}"]
            let pipe = Pipe()
            proc.standardOutput = pipe
            proc.standardError = FileHandle.nullDevice
            try proc.run()
            proc.waitUntilExit()
            flags = String(decoding: pipe.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
                .trimmingCharacters(in: .whitespacesAndNewlines)
            if flags == "1" { return }
            try await Task.sleep(for: .milliseconds(50))
        }
        XCTFail("Expected one UTF-8 tmux client, got client_utf8='\(flags)'")
    }

    func testCreateSessionWithProjectAndLinkedIssuePersistsAndStartsMockAgent() async throws {
        let harness = try makeHarness()
        defer { harness.cleanup() }

        let repoDir = harness.root.appendingPathComponent("demo-repo", isDirectory: true)
        try makeGitRepo(at: repoDir, gitURL: harness.gitURL)

        let (store, _) = try await makeStore(harness: harness)

        let issue = IssueLink(
            number: 42,
            title: "Fix cutover persistence",
            url: URL(string: "https://github.com/example/flotilla/issues/42")!
        )

        let createdID = await store.createSession(
            title: "Issue 42",
            goal: "Solve #42",
            agent: .claudeCode,
            projectFolder: repoDir,
            checkoutMode: .newWorktree,
            linkedIssue: issue
        )

        let sessionID = try XCTUnwrap(createdID, "createSession failed: \(store.lastCreationError ?? "unknown")")
        XCTAssertNil(store.lastCreationError)
        XCTAssertEqual(store.selectedSessionID, sessionID)
        XCTAssertEqual(store.projects.count, 1)
        XCTAssertEqual(store.projects.first?.rootPath.standardizedFileURL, repoDir.standardizedFileURL)

        let created = try XCTUnwrap(store.sessions.first(where: { $0.id == sessionID }))
        XCTAssertEqual(created.linkedIssue, issue)
        let worktree = try XCTUnwrap(created.worktree)
        XCTAssertTrue(FileManager.default.fileExists(atPath: worktree.worktreePath.path))

        _ = try await waitForRunningProcess(in: store, sessionID: sessionID, harness: harness)
        try await waitForUTF8Client(harness: harness)
        await store.shutdown()

        // Verify persistence independently by opening a fresh adapter on the same dbPath.
        let reader = try CoreProjectionAdapter(config: harness.config)
        defer { reader.shutdown() }
        _ = try await reader.sendTracked(.loadFleet)
        try reader.refreshSnapshot()
        XCTAssertEqual(reader.projects.count, 1)
        let persisted = try XCTUnwrap(reader.sessions.first(where: { $0.id == sessionID }))
        XCTAssertEqual(persisted.linkedIssue, issue)
        XCTAssertEqual(persisted.worktree?.worktreePath.standardizedFileURL, worktree.worktreePath.standardizedFileURL)
    }

    func testDeliverMessageMoveAgentRestartAndDeletePreservesUnrelatedSession() async throws {
        let harness = try makeHarness()
        defer { harness.cleanup() }

        let repoDir = harness.root.appendingPathComponent("lifecycle-repo", isDirectory: true)
        try makeGitRepo(at: repoDir, gitURL: harness.gitURL)

        let (store, adapter) = try await makeStore(harness: harness)

        let rawWorktreeID = await store.createSession(
            title: "Primary Session",
            goal: "Test lifecycle",
            agent: .claudeCode,
            projectFolder: repoDir,
            checkoutMode: .newWorktree
        )
        let worktreeID = try XCTUnwrap(rawWorktreeID)
        _ = try await waitForRunningProcess(in: store, sessionID: worktreeID, harness: harness)

        let rawUnrelatedID = await store.createSession(
            title: "Unrelated Session",
            goal: "Stay alive",
            agent: .openCode,
            projectFolder: nil,
            checkoutMode: .mainCheckout,
            selectAfterCreating: false
        )
        let unrelatedID = try XCTUnwrap(rawUnrelatedID)

        let worktreePath = try XCTUnwrap(
            store.sessions.first(where: { $0.id == worktreeID })?.worktree?.worktreePath
        )

        // Deliver a unique probe and confirm it reaches the isolated tmux pane.
        let probe = "deliver-probe-\(UUID().uuidString.prefix(8))"
        try await store.deliverMessage(probe, to: worktreeID)
        try await waitForTmuxPaneText(probe, sessionID: worktreeID, harness: harness)

        // Delivering to an unknown session must fail.
        do {
            try await store.deliverMessage("should-fail", to: UUID())
            XCTFail("Expected deliverMessage to throw for an unknown session")
        } catch {
            // Expected
        }

        // Move session to another agent and verify Core snapshot reflects the new agent.
        await store.moveSessionToAgent(sessionID: worktreeID, agent: .codexCLI)
        XCTAssertEqual(store.sessions.first(where: { $0.id == worktreeID })?.agent, .codexCLI)
        let snapshotAfterMove = try adapter.sessionSnapshot(id: worktreeID)
        XCTAssertEqual(snapshotAfterMove?.agent, .codexCLI)
        _ = try await waitForRunningProcess(in: store, sessionID: worktreeID, harness: harness)

        // Restart session and verify a running process reattaches cleanly.
        await store.restartSession(sessionID: worktreeID)
        XCTAssertNil(store.lastOperationError)
        _ = try await waitForRunningProcess(in: store, sessionID: worktreeID, harness: harness)

        // Delete the worktree session and verify worktree removal + preservation of the unrelated session.
        await store.deleteSession(sessionID: worktreeID, deleteWorktree: true, deleteBranch: true)
        XCTAssertNil(store.lastOperationError)
        XCTAssertNil(store.sessions.first(where: { $0.id == worktreeID }))
        XCTAssertNil(store.selectedSessionID)
        XCTAssertFalse(FileManager.default.fileExists(atPath: worktreePath.path))
        XCTAssertNotNil(store.sessions.first(where: { $0.id == unrelatedID }))
        await store.shutdown()
    }

    func testCompanionHostLoopbackReadsCorePilotFleetAndDeliversPrompt() async throws {
        let harness = try makeHarness()
        defer { harness.cleanup() }

        let repoDir = harness.root.appendingPathComponent("companion-repo", isDirectory: true)
        try makeGitRepo(at: repoDir, gitURL: harness.gitURL)

        let (store, _) = try await makeStore(harness: harness)

        let rawSessionID = await store.createSession(
            title: "Companion Target",
            goal: "Echo remote prompts",
            agent: .claudeCode,
            projectFolder: repoDir,
            checkoutMode: .newWorktree
        )
        let sessionID = try XCTUnwrap(rawSessionID)
        let worktreePath = try XCTUnwrap(
            store.sessions.first(where: { $0.id == sessionID })?.worktree?.worktreePath
        )
        _ = try await waitForRunningProcess(in: store, sessionID: sessionID, harness: harness)

        let companionDir = harness.root.appendingPathComponent("companion", isDirectory: true)
        let domain = "CorePilotCompanionTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: domain))
        defer { defaults.removePersistentDomain(forName: domain) }

        let storage = CompanionHostStorage(directory: companionDir.appendingPathComponent("identity"))
        let screenReader = SessionScreenReader(
            terminalManager: TerminalManager(),
            tmuxExecutable: harness.tmuxURL,
            capture: ProcessTmuxPaneCapture(
                config: TmuxSessionWrapping.defaultConfiguration(
                    supportDirectory: harness.supportDir,
                    socketName: harness.socketName,
                    fallbackIfUnavailable: false
                )
            )
        )
        let host = CompanionHost(
            store: store,
            gitService: GitService(gitExecutable: harness.gitURL),
            screenReader: screenReader,
            supportDirectory: companionDir,
            storage: storage,
            defaults: defaults
        )
        defer { host.shutdown() }

        host.isEnabled = true
        let listenDeadline = Date().addingTimeInterval(5)
        while Date() < listenDeadline {
            if case .listening = host.status { break }
            try await Task.sleep(for: .milliseconds(25))
        }
        guard case let .listening(port) = host.status else {
            return XCTFail("CompanionHost did not start listening")
        }

        host.beginPairing()
        let payload = try XCTUnwrap(host.pairing?.payload)
        let phoneIdentity = CompanionIdentity()
        let connection = try await CompanionClient.connect(
            to: [ConnectTarget(
                path: .lan,
                label: "loopback",
                endpoint: .hostPort(host: "127.0.0.1", port: .init(rawValue: port)!)
            )],
            hello: {
                try Handshake.makeClientHello(
                    mode: .pair,
                    macID: payload.macID,
                    deviceID: "core-test-phone",
                    deviceName: "Test iPhone",
                    identity: phoneIdentity,
                    pairingSecret: payload.secret
                )
            },
            pinnedMacKey: payload.macKey
        )
        defer { connection.session.close() }

        let probe = "companion-core-probe-\(UUID().uuidString.prefix(8))"
        var sawSessionInFleet = false
        var sawPromptResponse = false
        var sawDeleteResponse = false

        let receiveTask = Task {
            for try await message in connection.session.messages {
                switch message {
                case .fleet(let snapshot):
                    if snapshot.sessions.contains(where: { $0.id == sessionID && $0.title == "Companion Target" }) {
                        sawSessionInFleet = true
                        if !sawPromptResponse {
                            try connection.session.send(.request(id: 1, .sendPrompt(sessionID: sessionID, text: probe)))
                        }
                    }
                case .response(id: 1, let response):
                    XCTAssertEqual(response, .ok)
                    sawPromptResponse = true
                    try connection.session.send(.request(id: 2, .delete(sessionID: sessionID, removeWorktree: true)))
                case .response(id: 2, let response):
                    XCTAssertEqual(response, .ok)
                    sawDeleteResponse = true
                    return
                default:
                    break
                }
            }
        }

        let responseDeadline = Date().addingTimeInterval(5)
        while !sawDeleteResponse, Date() < responseDeadline {
            try await Task.sleep(for: .milliseconds(25))
        }
        receiveTask.cancel()

        XCTAssertTrue(sawSessionInFleet, "CompanionHost must publish CorePilot-created session in FleetSnapshot")
        XCTAssertTrue(sawPromptResponse, "CompanionHost must acknowledge sendPrompt over loopback")
        XCTAssertTrue(sawDeleteResponse, "CompanionHost must acknowledge delete over loopback")
        XCTAssertNil(store.sessions.first(where: { $0.id == sessionID }))
        XCTAssertFalse(FileManager.default.fileExists(atPath: worktreePath.path))
        await store.shutdown()
    }
}
