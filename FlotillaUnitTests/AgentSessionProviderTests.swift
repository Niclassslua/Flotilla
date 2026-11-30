import XCTest
import SessionKit
import ProcessKit
import GitKit
import PersistenceKit
import SettingsKit
import SQLite3
import TranscriptKit
@testable import ProcessKit
@testable import Flotilla

private struct TestExecutableLocator: ExecutableLocating {
    let executable: URL?

    init(executable: URL? = URL(fileURLWithPath: "/usr/bin/env")) {
        self.executable = executable
    }

    func locate(_ name: String) -> URL? {
        executable
    }
}

private final class TestProcessFactory: PTYProcessCreating, @unchecked Sendable {
    func makeProcess() -> any PTYProcessProtocol {
        MockPTYProcess()
    }
}

final class AgentSessionProviderTests: XCTestCase {
    private var tempDir: URL!

    override func setUp() {
        super.setUp()
        tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("AgentSessionProviderTests-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
    }

    override func tearDown() {
        try? FileManager.default.removeItem(at: tempDir)
        super.tearDown()
    }

    // MARK: - Title Synthesis Tests

    func testTitleSynthesizerCleansFluffAndTruncates() {
        let title1 = RustCoreAgents.synthesizeTitle("Why is the codex desktop app better than the cli? Short answer only")
        XCTAssertEqual(title1, "Why is the codex desktop app better than the cli")

        let title2 = RustCoreAgents.synthesizeTitle("Can you please fix the broken login button on the settings view?")
        XCTAssertEqual(title2, "Fix the broken login button on the settings view")

        let title3 = RustCoreAgents.synthesizeTitle("I want you to add a new git worktree feature.")
        XCTAssertEqual(title3, "Add a new git worktree feature")

        let title4 = RustCoreAgents.synthesizeTitle("Hey, hope you feel good today.")
        XCTAssertEqual(title4, "Hope you feel good today")

        let literalEscape = RustCoreAgents.synthesizeTitle(#"Use regex \n to split lines"#)
        XCTAssertEqual(literalEscape, #"Use regex \n to split lines"#)
    }

    // MARK: - OutputBroadcaster Overflow Test

    func testOutputBroadcasterNeverOverflowsOnHeavyTraffic() async {
        let broadcaster = OutputBroadcaster()
        broadcaster.start()

        let subscription = broadcaster.subscribe()
        var receivedBytes = 0

        let consumeTask = Task {
            for await chunk in subscription {
                receivedBytes += chunk.count
                if receivedBytes >= 1_000_000 {
                    break
                }
            }
        }

        // Broadcast chunks that repeatedly exceed maxHistoryBytes
        for i in 0..<100 {
            let chunk = Data(repeating: UInt8(i % 256), count: 32 * 1024)
            broadcaster.broadcast(chunk)
        }

        broadcaster.finish()
        _ = await consumeTask.result
    }

    // MARK: - Claude Discovery Tests

    func testClaudeSessionProviderParsesAiTitleAndCustomTitle() throws {
        let workDir = URL(fileURLWithPath: "/Users/test/project")
        let slug = workDir.path.replacingOccurrences(of: "/", with: "-")
        let sessionFile = tempDir.appendingPathComponent(".claude/projects/\(slug)/test-session-1.jsonl")
        try FileManager.default.createDirectory(at: sessionFile.deletingLastPathComponent(), withIntermediateDirectories: true)

        let jsonlContent = """
        {"type":"state","cwd":"/Users/test/project"}
        {"type":"ai-title","aiTitle":"Implement dark mode support","sessionId":"test-session-1"}
        """
        try jsonlContent.write(to: sessionFile, atomically: true, encoding: .utf8)

        let session = RustCoreAgents.discoverSessionMetadata(
            agent: .claudeCode,
            knownSessionID: "test-session-1",
            workingDirectory: workDir,
            since: nil,
            home: tempDir,
            allowCLI: false
        )

        XCTAssertNotNil(session)
        XCTAssertEqual(session?.id, "test-session-1")
        XCTAssertEqual(session?.title, "Implement dark mode support")
        XCTAssertFalse(session?.isCustomTitle ?? true)
    }

    func testClaudeSessionProviderPrefersCustomTitleOverAiTitle() throws {
        let workDir = URL(fileURLWithPath: "/Users/test/project")
        let slug = workDir.path.replacingOccurrences(of: "/", with: "-")
        let sessionFile = tempDir.appendingPathComponent(".claude/projects/\(slug)/test-session-2.jsonl")
        try FileManager.default.createDirectory(at: sessionFile.deletingLastPathComponent(), withIntermediateDirectories: true)

        let jsonlContent = """
        {"type":"state","cwd":"/Users/test/project"}
        {"type":"ai-title","aiTitle":"Initial AI title","sessionId":"test-session-2"}
        {"type":"custom-title","customTitle":"User Renamed Session","sessionId":"test-session-2"}
        """
        try jsonlContent.write(to: sessionFile, atomically: true, encoding: .utf8)

        let session = RustCoreAgents.discoverSessionMetadata(
            agent: .claudeCode,
            knownSessionID: "test-session-2",
            workingDirectory: workDir,
            since: nil,
            home: tempDir,
            allowCLI: false
        )

        XCTAssertNotNil(session)
        XCTAssertEqual(session?.title, "User Renamed Session")
        XCTAssertTrue(session?.isCustomTitle ?? false)
    }

    // MARK: - Codex Discovery Tests

    func testCodexSessionProviderAppendOnlyLatestTitleWins() throws {
        let codexDir = tempDir.appendingPathComponent(".codex")
        try FileManager.default.createDirectory(at: codexDir, withIntermediateDirectories: true)
        let indexFile = codexDir.appendingPathComponent("session_index.jsonl")

        let indexContent = """
        {"id":"thread-123","thread_name":"Original Codex Goal","cwd":"/Users/test/codex-proj","updated_at":"2026-08-18T01:00:00.000Z"}
        {"id":"thread-456","thread_name":"Other Thread","cwd":"/Users/test/other","updated_at":"2026-08-18T02:00:00.000Z"}
        {"id":"thread-123","thread_name":"Renamed Codex Thread Title","cwd":"/Users/test/codex-proj","updated_at":"2026-08-18T03:00:00.000Z"}
        """
        try indexContent.write(to: indexFile, atomically: true, encoding: .utf8)

        let workDir = URL(fileURLWithPath: "/Users/test/codex-proj")
        let lookup123 = RustCoreAgents.sessionTitle(
            for: .codexCLI,
            sessionID: "thread-123",
            workingDirectory: workDir,
            home: tempDir,
            allowCLI: false
        )
        XCTAssertEqual(lookup123?.title, "Renamed Codex Thread Title")
        XCTAssertEqual(lookup123?.isCustomTitle, true)

        let meta123 = RustCoreAgents.discoverSessionMetadata(
            agent: .codexCLI,
            knownSessionID: "thread-123",
            workingDirectory: workDir,
            since: nil,
            home: tempDir,
            allowCLI: false
        )
        XCTAssertEqual(meta123?.title, "Renamed Codex Thread Title")
    }

    func testCodexSessionProviderIgnoresStaleSessionsBeforeSince() throws {
        let staleID = "00000000-0000-0000-0000-000000000001"
        let codexDir = tempDir.appendingPathComponent(".codex/sessions/2026/08/10", isDirectory: true)
        try FileManager.default.createDirectory(at: codexDir, withIntermediateDirectories: true)
        let rolloutFile = codexDir.appendingPathComponent("rollout-2026-08-10T01-00-00-\(staleID).jsonl")
        try #"{"type":"session_meta","payload":{"id":"\#(staleID)","cwd":"/Users/test/codex-proj"}}"#
            .appending("\n")
            .write(to: rolloutFile, atomically: true, encoding: .utf8)

        let searchSince = Date(timeIntervalSince1970: 1_787_000_000) // Later than 2026-08-10
        let session = RustCoreAgents.discoverSessionMetadata(
            agent: .codexCLI,
            knownSessionID: nil,
            workingDirectory: URL(fileURLWithPath: "/Users/test/codex-proj"),
            since: searchSince,
            home: tempDir,
            allowCLI: false
        )

        XCTAssertNil(session, "Stale rollout must not be matched when since date is later")
    }

    func testCodexSessionProviderSynthesizesPromptWhenNameIsNull() throws {
        let codexDir = tempDir.appendingPathComponent(".codex")
        try FileManager.default.createDirectory(at: codexDir, withIntermediateDirectories: true)
        let dbFile = codexDir.appendingPathComponent("state_5.sqlite")

        var db: OpaquePointer?
        XCTAssertEqual(sqlite3_open(dbFile.path, &db), SQLITE_OK)
        defer { sqlite3_close(db) }

        let createTable = """
        CREATE TABLE threads (
            id text PRIMARY KEY,
            name text,
            title text NOT NULL,
            cwd text NOT NULL,
            created_at integer NOT NULL,
            created_at_ms integer NOT NULL,
            updated_at integer NOT NULL
        );
        """
        XCTAssertEqual(sqlite3_exec(db, createTable, nil, nil, nil), SQLITE_OK)

        let insertThread = """
        INSERT INTO threads (id, name, title, cwd, created_at, created_at_ms, updated_at) VALUES
        ('thread_1', NULL, '## Fix navigation split view bar' || char(10) || 'We need to adjust padding', '/Users/test/codex-proj', 1787021948, 1787021948000, 1787021948);
        """
        XCTAssertEqual(sqlite3_exec(db, insertThread, nil, nil, nil), SQLITE_OK)

        let lookup = RustCoreAgents.sessionTitle(
            for: .codexCLI,
            sessionID: "thread_1",
            workingDirectory: URL(fileURLWithPath: "/Users/test/codex-proj"),
            home: tempDir,
            allowCLI: false
        )
        XCTAssertEqual(lookup?.title, "Fix navigation split view bar")
        XCTAssertEqual(lookup?.isCustomTitle, false)
    }

    func testCodexSessionProviderAssociatesLaunchWithFirstNewThreadInExactDirectory() throws {
        let parentID = "10000000-0000-0000-0000-000000000001"
        let firstID = "20000000-0000-0000-0000-000000000002"
        let secondID = "30000000-0000-0000-0000-000000000003"
        let codexDir = tempDir.appendingPathComponent(".codex/sessions/2026/08/18", isDirectory: true)
        try FileManager.default.createDirectory(at: codexDir, withIntermediateDirectories: true)

        try #"{"type":"session_meta","payload":{"id":"\#(parentID)","cwd":"/Users/test/project"}}"#
            .appending("\n")
            .write(to: codexDir.appendingPathComponent("rollout-2026-08-18T08-00-00-\(parentID).jsonl"), atomically: true, encoding: .utf8)
        try #"{"type":"session_meta","payload":{"id":"\#(firstID)","cwd":"/Users/test/project/worktree"}}"#
            .appending("\n")
            .write(to: codexDir.appendingPathComponent("rollout-2026-08-18T10-00-00-\(firstID).jsonl"), atomically: true, encoding: .utf8)
        try #"{"type":"session_meta","payload":{"id":"\#(secondID)","cwd":"/Users/test/project/worktree"}}"#
            .appending("\n")
            .write(to: codexDir.appendingPathComponent("rollout-2026-08-18T12-00-00-\(secondID).jsonl"), atomically: true, encoding: .utf8)

        let iso = ISO8601DateFormatter()
        let first = RustCoreAgents.discoverSessionMetadata(
            agent: .codexCLI,
            knownSessionID: nil,
            workingDirectory: URL(fileURLWithPath: "/Users/test/project/worktree"),
            since: iso.date(from: "2026-08-18T09:00:00Z")!,
            home: tempDir,
            allowCLI: false
        )
        XCTAssertEqual(first?.id, firstID, "The first rollout minted after a launch owns that Flotilla session.")

        let second = RustCoreAgents.discoverSessionMetadata(
            agent: .codexCLI,
            knownSessionID: nil,
            workingDirectory: URL(fileURLWithPath: "/Users/test/project/worktree"),
            since: iso.date(from: "2026-08-18T11:00:00Z")!,
            home: tempDir,
            allowCLI: false
        )
        XCTAssertEqual(second?.id, secondID, "A later launch must not reuse the earlier session's ID.")

        let parent = RustCoreAgents.discoverSessionMetadata(
            agent: .codexCLI,
            knownSessionID: nil,
            workingDirectory: URL(fileURLWithPath: "/Users/test/project/worktree"),
            since: iso.date(from: "2026-08-18T07:00:00Z")!,
            home: tempDir,
            allowCLI: false
        )
        XCTAssertNotEqual(parent?.id, parentID, "A parent checkout's active thread is not a worktree conversation.")
    }

    // MARK: - OpenCode Discovery Tests

    func testOpenCodeProviderExtractsPromptWhenTitleIsDefaultPlaceholder() throws {
        let opencodeDir = tempDir.appendingPathComponent(".local/share/opencode")
        try FileManager.default.createDirectory(at: opencodeDir, withIntermediateDirectories: true)
        let dbFile = opencodeDir.appendingPathComponent("opencode.db")

        var db: OpaquePointer?
        XCTAssertEqual(sqlite3_open(dbFile.path, &db), SQLITE_OK)
        defer { sqlite3_close(db) }

        let createSessionTable = """
        CREATE TABLE session (
            id text PRIMARY KEY,
            title text NOT NULL,
            directory text NOT NULL,
            time_updated integer NOT NULL
        );
        CREATE TABLE part (
            id text PRIMARY KEY,
            session_id text NOT NULL,
            data text NOT NULL,
            time_created integer NOT NULL
        );
        """
        XCTAssertEqual(sqlite3_exec(db, createSessionTable, nil, nil, nil), SQLITE_OK)

        let insertSession = """
        INSERT INTO session (id, title, directory, time_updated) VALUES
        ('ses_1', 'New session - 2026-08-18T01:00:00Z', '/Users/test/opencode-proj', 1787021948948),
        ('ses_2', 'Custom Subagent Issue Title', '/Users/test/opencode-proj-2', 1787021950000);
        INSERT INTO part (id, session_id, data, time_created) VALUES
        ('prt_1', 'ses_1', '{"type":"text","text":"Fix the sidebar navigation width"}', 1787021949000);
        """
        XCTAssertEqual(sqlite3_exec(db, insertSession, nil, nil, nil), SQLITE_OK)

        let ses1 = RustCoreAgents.discoverSessionMetadata(
            agent: .openCode,
            knownSessionID: nil,
            workingDirectory: URL(fileURLWithPath: "/Users/test/opencode-proj"),
            since: nil,
            home: tempDir,
            allowCLI: false
        )
        XCTAssertEqual(ses1?.id, "ses_1")
        XCTAssertEqual(ses1?.title, "Fix the sidebar navigation width")

        let ses2 = RustCoreAgents.sessionTitle(
            for: .openCode,
            sessionID: "ses_2",
            workingDirectory: URL(fileURLWithPath: "/Users/test/opencode-proj-2"),
            home: tempDir,
            allowCLI: false
        )
        XCTAssertEqual(ses2?.title, "Custom Subagent Issue Title")
    }

    // MARK: - Antigravity Discovery Tests

    func testAntigravityProviderExtractsCheckpointObjective() async throws {
        let agyRoot = tempDir.appendingPathComponent(".gemini/antigravity-cli")
        let brainDir = agyRoot.appendingPathComponent("brain")
        let convDir = brainDir.appendingPathComponent("conv-uuid-1/.system_generated/logs")
        try FileManager.default.createDirectory(at: convDir, withIntermediateDirectories: true)
        let workDir = URL(fileURLWithPath: "/Users/test/antigravity-ws")
        _ = try await AntigravityTranscriptCodec(brainDirectory: brainDir).writeNative(
            [.userMessage(text: "Fix login button", timestamp: Date())],
            workingDirectory: workDir,
            sessionID: "conv-uuid-1"
        )

        let transcriptFile = convDir.appendingPathComponent("transcript.jsonl")
        let transcriptContent = """
        {"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","content":"<USER_REQUEST>\\nFix login button\\n</USER_REQUEST>\\n/Users/test/antigravity-ws -> /Users/test/antigravity-ws\\n"}
        {"step_index":4,"source":"SYSTEM","type":"CHECKPOINT","status":"DONE","content":"{{ CHECKPOINT }}\\n# USER Objective:\\nFix SSO Login Button Styling\\n"}
        """
        try transcriptContent.write(to: transcriptFile, atomically: true, encoding: .utf8)

        let session = RustCoreAgents.discoverSessionMetadata(
            agent: .antigravity,
            knownSessionID: nil,
            workingDirectory: workDir,
            since: nil,
            home: tempDir,
            antigravityBrain: brainDir,
            allowCLI: false
        )

        XCTAssertEqual(session?.id, "conv-uuid-1")
        XCTAssertEqual(session?.title, "Fix SSO Login Button Styling")
    }

    func testAntigravityProviderIgnoresConversationWithoutDatabase() throws {
        let brainDir = tempDir.appendingPathComponent(".gemini/antigravity-cli/brain")
        let convDir = brainDir.appendingPathComponent("conv-uuid-1/.system_generated/logs")
        try FileManager.default.createDirectory(at: convDir, withIntermediateDirectories: true)

        let transcriptFile = convDir.appendingPathComponent("transcript.jsonl")
        let transcriptContent = """
        {"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","content":"<USER_REQUEST>\\nFix login button\\n</USER_REQUEST>\\n"}
        {"step_index":4,"source":"SYSTEM","type":"CHECKPOINT","status":"DONE","content":"{{ CHECKPOINT }}\\n# USER Objective:\\nFix SSO Login Button Styling\\n"}
        """
        try transcriptContent.write(to: transcriptFile, atomically: true, encoding: .utf8)

        let session = RustCoreAgents.discoverSessionMetadata(
            agent: .antigravity,
            knownSessionID: nil,
            workingDirectory: URL(fileURLWithPath: "/Users/test/different-ws"),
            since: nil,
            home: tempDir,
            antigravityBrain: brainDir,
            allowCLI: false
        )
        XCTAssertNil(session, "Must not discover Antigravity conversation without its conversations/<id>.db")
    }

    func testAntigravityProviderMatchesGeneralSessionWithoutWorkspace() async throws {
        let agyRoot = tempDir.appendingPathComponent(".gemini/antigravity-cli")
        let brainDir = agyRoot.appendingPathComponent("brain")
        let convDir = brainDir.appendingPathComponent("conv-uuid-general/.system_generated/logs")
        try FileManager.default.createDirectory(at: convDir, withIntermediateDirectories: true)
        let workDir = URL(fileURLWithPath: "/Users/test/.flotilla/general-session")
        _ = try await AntigravityTranscriptCodec(brainDirectory: brainDir).writeNative(
            [.userMessage(text: "Latest AI news?", timestamp: Date())],
            workingDirectory: workDir,
            sessionID: "conv-uuid-general"
        )

        let transcriptFile = convDir.appendingPathComponent("transcript.jsonl")
        let transcriptContent = """
        {"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","content":"<USER_REQUEST>\\nHey, what is the latest AI news?\\n</USER_REQUEST>"}
        {"step_index":3,"source":"SYSTEM","type":"CHECKPOINT","status":"DONE","content":"{{ CHECKPOINT 0 }}\\n# USER Objective:\\nRecent AI News Update\\n"}
        """
        try transcriptContent.write(to: transcriptFile, atomically: true, encoding: .utf8)

        let session = RustCoreAgents.discoverSessionMetadata(
            agent: .antigravity,
            knownSessionID: nil,
            workingDirectory: URL(fileURLWithPath: "/Users/test/.flotilla/general-session"),
            since: nil,
            home: tempDir,
            antigravityBrain: brainDir,
            allowCLI: false
        )
        XCTAssertEqual(session?.id, "conv-uuid-general")
        XCTAssertEqual(session?.title, "Recent AI News Update")
    }

    func testAntigravityProviderWaitsForCheckpointWithoutFlickeringPrompt() throws {
        let brainDir = tempDir.appendingPathComponent(".gemini/antigravity-cli/brain")
        let convDir = brainDir.appendingPathComponent("conv-uuid-fresh/.system_generated/logs")
        try FileManager.default.createDirectory(at: convDir, withIntermediateDirectories: true)

        let transcriptFile = convDir.appendingPathComponent("transcript.jsonl")
        let transcriptContent = """
        {"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","content":"<USER_REQUEST>\\nHey, did I ask you how you feel today already?\\n</USER_REQUEST>"}
        """
        try transcriptContent.write(to: transcriptFile, atomically: true, encoding: .utf8)

        // ID is discoverable via workspace, while title remains nil until checkpoint objective exists.
        let lookup = RustCoreAgents.sessionTitle(
            for: .antigravity,
            sessionID: "conv-uuid-fresh",
            workingDirectory: URL(fileURLWithPath: "/Users/test/.flotilla/general-session"),
            home: tempDir,
            antigravityBrain: brainDir,
            allowCLI: false
        )
        XCTAssertNil(lookup, "Should not return raw user prompt before checkpoint objective is generated")
    }

    // MARK: - AppStore Title Sync Integration Tests

    @MainActor
    func testAppStoreSyncDiscoveredTitleUpdatesSessionAndPersists() throws {
        let repo = try GRDBSessionRepository()
        let gitService = MockGitService()
        let processManager = SessionProcessManager(
            locator: TestExecutableLocator(),
            processFactory: TestProcessFactory()
        )
        let store = AppStore(
            repository: repo,
            gitService: gitService,
            processManager: processManager,
            worktreeBaseDirectoryProvider: { FileManager.default.temporaryDirectory }
        )

        let sessionID = UUID()
        let session = Session(
            id: sessionID,
            title: "Initial Heuristic Title",
            goal: "Do some task",
            agent: .claudeCode,
            projectID: nil,
            workingDirectory: FileManager.default.temporaryDirectory
        )
        try repo.save(session)
        store.reload()

        XCTAssertEqual(store.sessions.first?.title, "Initial Heuristic Title")

        // Sync new title
        store.syncDiscoveredTitle("Auto-Generated Issue Title", toSessionID: sessionID)

        XCTAssertEqual(store.sessions.first?.title, "Auto-Generated Issue Title")

        // Verify persisted to repository
        let (_, reloadedSessions) = try repo.loadAll()
        XCTAssertEqual(reloadedSessions.first?.title, "Auto-Generated Issue Title")
    }
}
