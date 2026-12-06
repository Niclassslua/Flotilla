import XCTest
import CryptoKit
import HooksKit
import ProcessKit
import SessionKit
import SettingsKit
import SQLite3
import TranscriptKit
@testable import Flotilla

/// Compatibility tests for agent launch and discovery behavior.
///
/// Pins the current Swift behavior (launch plans, `SessionProcessManager` final
/// argv, and two-session-per-worktree discovery behavior) in JSON fixtures
/// before porting to Rust.
final class AgentCharacterizationTests: XCTestCase {
    private static let fixturesDir: URL = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()
        .appendingPathComponent("AgentFixtures", isDirectory: true)

    private struct LaunchPlanMatrixEntry: Codable, Equatable {
        struct Input: Codable, Equatable {
            let agent: String
            let mode: String
            let resumeKind: String
            let resumeID: String?
            let model: String?
            let effort: String?
            let goal: String?
            let extraArguments: [String]
            let configuredPath: String
            let baseEnvironment: [String: String]
        }

        struct Output: Codable, Equatable {
            let binaryName: String
            let configuredPath: String
            let arguments: [String]
            let term: String?
            let colorterm: String?
            let lang: String?
            let pathIncludesAugmentedBins: Bool
            let initialInputUTF8: String?
        }

        let input: Input
        let output: Output
    }

    private struct ProcessManagerMatrixEntry: Codable, Equatable {
        struct Input: Codable, Equatable {
            let agent: String
            let sessionID: String
            let title: String
            let goal: String
            let model: String?
            let effort: String?
            let mode: String
            let agentSessionID: String?
            let deliverGoal: Bool
            let selfReportInstructions: String?
            let hooksConfigured: Bool
            let hookSupportDirectory: String
            let hookArguments: [String]
            let hostName: String
            let hostBundleIdentifier: String
        }

        struct Output: Codable, Equatable {
            let arguments: [String]
            let initialInputUTF8: String?
        }

        let input: Input
        let output: Output
    }

    // MARK: - Launch-plan matrix

    func testLaunchPlanMatrixFixtures() throws {
        let matrixURL = Self.fixturesDir.appendingPathComponent("launch-plan-matrix.json")
        let shouldRecord = ProcessInfo.processInfo.environment["FLOTILLA_RECORD_AGENT_FIXTURES"] == "1"

        var cases: [LaunchPlanMatrixEntry.Input] = []
        var seen = Set<String>()

        func appendCase(
            agent: AgentKind,
            mode: SessionMode = .act,
            resumeIntent: RustResumeIntent = .none,
            model: String? = nil,
            effort: AgentEffort? = nil,
            goal: String? = nil,
            extraArguments: [String] = [],
            configuredPath: String = "",
            baseEnvironment: [String: String] = ["PATH": "/usr/bin:/bin"]
        ) {
            let (resumeKind, resumeID): (String, String?) = switch resumeIntent {
            case .none: ("none", nil)
            case .freshWithAssignedIdentity(let id): ("freshWithAssignedIdentity", id)
            case .resume(let id): ("resume", id)
            }
            let key = [
                agent.rawValue,
                mode.rawValue,
                resumeKind,
                resumeID ?? "<nil>",
                model ?? "<nil>",
                effort?.rawValue ?? "<nil>",
                goal ?? "<nil>",
                extraArguments.joined(separator: "\u{1F}"),
                configuredPath,
                baseEnvironment.sorted(by: { $0.key < $1.key }).map { "\($0.key)=\($0.value)" }.joined(separator: "&")
            ].joined(separator: "|")
            guard seen.insert(key).inserted else { return }
            cases.append(.init(
                agent: agent.rawValue,
                mode: mode.rawValue,
                resumeKind: resumeKind,
                resumeID: resumeID,
                model: model,
                effort: effort?.rawValue,
                goal: goal,
                extraArguments: extraArguments,
                configuredPath: configuredPath,
                baseEnvironment: baseEnvironment
            ))
        }

        let resumeOptions: [RustResumeIntent] = [
            .none,
            .freshWithAssignedIdentity("assigned-1111"),
            .resume("native-2222"),
        ]

        // 1. Every agent x mode x resumeIntent
        for agent in AgentKind.allCases {
            for mode in SessionMode.allCases {
                for resume in resumeOptions {
                    appendCase(
                        agent: agent,
                        mode: mode,
                        resumeIntent: resume,
                        model: "test-model",
                        effort: .high,
                        goal: "Implement feature"
                    )
                }
            }
        }

        // 2. Every agent x every effort level (including nil and rejected levels)
        for agent in AgentKind.allCases {
            let efforts: [AgentEffort?] = [nil] + AgentEffort.allCases
            for effort in efforts {
                appendCase(agent: agent, effort: effort, goal: "Check effort")
            }
        }

        // 3. Model variants (nil, empty, whitespace, padded, set)
        for agent in AgentKind.allCases {
            for model in [nil, "", "   ", "  padded-model  "] as [String?] {
                appendCase(agent: agent, model: model)
            }
        }

        // 4. Goal variants (nil, empty, blank, multiline, quotes) x mode x resume
        for agent in AgentKind.allCases {
            for goal in [nil, "", "   \n\t  ", "Line 1\nLine 2 \"quoted\" 'single'"] as [String?] {
                appendCase(agent: agent, mode: .act, resumeIntent: .none, goal: goal)
                appendCase(agent: agent, mode: .plan, resumeIntent: .none, goal: goal)
                appendCase(agent: agent, mode: .plan, resumeIntent: .resume("native-2222"), goal: goal)
            }
        }

        // 5. Extra args, configured binary path, TERM absent or dumb
        for agent in AgentKind.allCases {
            appendCase(
                agent: agent,
                model: "m",
                effort: .medium,
                goal: "Go",
                extraArguments: ["--extra", "--flag=1"],
                configuredPath: "/custom/bin/\(agent.rawValue)",
                baseEnvironment: [:]
            )
            appendCase(
                agent: agent,
                baseEnvironment: ["TERM": "dumb", "PATH": "/bin"]
            )
            appendCase(
                agent: agent,
                baseEnvironment: ["TERM": "xterm-256color", "COLORTERM": "24bit", "LANG": "C.UTF-8", "PATH": "/bin"]
            )
        }

        let computed: [LaunchPlanMatrixEntry] = cases.map { input in
            let agent = AgentKind(rawValue: input.agent)!
            let mode = SessionMode(rawValue: input.mode)!
            let effort = input.effort.flatMap(AgentEffort.init(rawValue:))
            let resumeIntent: RustResumeIntent = switch input.resumeKind {
            case "none": .none
            case "freshWithAssignedIdentity": .freshWithAssignedIdentity(input.resumeID!)
            case "resume": .resume(input.resumeID!)
            default: fatalError("unexpected resumeKind \(input.resumeKind)")
            }

            let plan = RustCoreAgents.launchPlan(
                agent: agent,
                goal: input.goal,
                model: input.model,
                effort: effort,
                mode: mode,
                resumeIntent: resumeIntent,
                extraArguments: input.extraArguments,
                configuredPath: input.configuredPath,
                baseEnvironment: input.baseEnvironment
            )
            let path = plan.environment["PATH"] ?? ""
            let output = LaunchPlanMatrixEntry.Output(
                binaryName: plan.binaryName,
                configuredPath: plan.configuredPath,
                arguments: plan.arguments,
                term: plan.environment["TERM"],
                colorterm: plan.environment["COLORTERM"],
                lang: plan.environment["LANG"],
                pathIncludesAugmentedBins: path.contains("/opt/homebrew/bin") && path.contains("/.local/bin"),
                initialInputUTF8: plan.initialInput.flatMap { String(data: $0, encoding: .utf8) }
            )
            return LaunchPlanMatrixEntry(input: input, output: output)
        }

        if shouldRecord {
            try FileManager.default.createDirectory(at: Self.fixturesDir, withIntermediateDirectories: true)
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            let data = try encoder.encode(computed)
            try data.write(to: matrixURL, options: .atomic)
        } else {
            let data = try Data(contentsOf: matrixURL)
            let recorded = try JSONDecoder().decode([LaunchPlanMatrixEntry].self, from: data)
            XCTAssertEqual(computed, recorded)
        }
    }

    // MARK: - Item 3: Two sessions in one worktree characterization

    /// Verifies that the Rust discovery layer resolves the owning session when two
    /// sessions share one worktree or live in sibling directories:
    /// - Claude looks up by known assigned `sessionID` + exact directory slug (never picks a sibling worktree).
    /// - Codex and Cursor pick the earliest session created `>= since` in the exact worktree.
    /// - Antigravity picks the newly created conversation after `since` rather than an older modified one.
    func testTwoSessionsInOneWorktreeCharacterization() async throws {
        let tempRoot = FileManager.default.temporaryDirectory
            .appendingPathComponent("flotilla-p0-two-sessions-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempRoot, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempRoot) }

        let worktree = tempRoot.appendingPathComponent("app", isDirectory: true)
        let siblingWorktree = tempRoot.appendingPathComponent("my-app-2", isDirectory: true)
        try FileManager.default.createDirectory(at: worktree, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: siblingWorktree, withIntermediateDirectories: true)

        let launchTime = Date(timeIntervalSince1970: 1_780_000_000)

        // 1. Claude: older session in `my-app-2` modified more recently than the real session in `app`.
        // Rust looks up by assigned sessionID in the exact project folder, rejecting sibling paths.
        let realSlug = worktree.path.replacingOccurrences(of: "/", with: "-")
        let siblingSlug = siblingWorktree.path.replacingOccurrences(of: "/", with: "-")
        let realClaudeFile = tempRoot.appendingPathComponent(".claude/projects/\(realSlug)/real-app-session.jsonl")
        let siblingClaudeFile = tempRoot.appendingPathComponent(".claude/projects/\(siblingSlug)/sibling-session.jsonl")
        try FileManager.default.createDirectory(at: realClaudeFile.deletingLastPathComponent(), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: siblingClaudeFile.deletingLastPathComponent(), withIntermediateDirectories: true)

        try #"{"type":"ai-title","aiTitle":"Fix app","sessionId":"real-app-session"}"#
            .appending("\n")
            .write(to: realClaudeFile, atomically: true, encoding: .utf8)
        try #"{"type":"ai-title","aiTitle":"Sibling","sessionId":"sibling-session"}"#
            .appending("\n")
            .write(to: siblingClaudeFile, atomically: true, encoding: .utf8)

        try FileManager.default.setAttributes(
            [.modificationDate: launchTime.addingTimeInterval(2)],
            ofItemAtPath: realClaudeFile.path
        )
        try FileManager.default.setAttributes(
            [.modificationDate: launchTime.addingTimeInterval(10)],
            ofItemAtPath: siblingClaudeFile.path
        )

        let claudeFound = RustCoreAgents.discoverSessionMetadata(
            agent: .claudeCode,
            knownSessionID: "real-app-session",
            workingDirectory: worktree,
            since: launchTime,
            home: tempRoot,
            allowCLI: false
        )
        XCTAssertEqual(claudeFound?.id, "real-app-session")
        XCTAssertEqual(claudeFound?.title, "Fix app")

        // 2. Codex: two rollout files in the same worktree; older thread touched after launch,
        // newer thread created after launch. Rust picks the earliest thread created >= since.
        let codexHome = tempRoot.appendingPathComponent(".codex", isDirectory: true)
        let codexSessionsDir = codexHome.appendingPathComponent("sessions/2026/11/30", isDirectory: true)
        try FileManager.default.createDirectory(at: codexSessionsDir, withIntermediateDirectories: true)

        let olderRollout = codexSessionsDir.appendingPathComponent("rollout-2026-11-30T10-00-00-11111111-1111-1111-1111-111111111111.jsonl")
        let newerRollout = codexSessionsDir.appendingPathComponent("rollout-2026-11-30T10-05-00-22222222-2222-2222-2222-222222222222.jsonl")
        try #"{"type":"session_meta","payload":{"id":"11111111-1111-1111-1111-111111111111","cwd":"\#(worktree.path)"}}"#
            .appending("\n")
            .write(to: olderRollout, atomically: true, encoding: .utf8)
        try #"{"type":"session_meta","payload":{"id":"22222222-2222-2222-2222-222222222222","cwd":"\#(worktree.path)"}}"#
            .appending("\n")
            .write(to: newerRollout, atomically: true, encoding: .utf8)

        let codexFound = RustCoreAgents.discoverSessionMetadata(
            agent: .codexCLI,
            knownSessionID: nil,
            workingDirectory: worktree,
            since: ISO8601DateFormatter().date(from: "2026-11-30T10:02:00Z")!,
            home: tempRoot,
            allowCLI: false
        )
        XCTAssertEqual(codexFound?.id, "22222222-2222-2222-2222-222222222222")

        // 3. Cursor: two chats in the same worktree bucket; older chat updated after launch,
        // newer chat created after launch. Rust picks the chat created >= since.
        let cursorHome = tempRoot.appendingPathComponent(".cursor", isDirectory: true)
        let realWorktreePath = worktree.resolvingSymlinksInPath().path
        let bucketHash = Insecure.MD5.hash(data: Data(realWorktreePath.utf8))
            .map { String(format: "%02x", $0) }
            .joined()
        let bucket = cursorHome.appendingPathComponent("chats/\(bucketHash)", isDirectory: true)
        let oldChatDir = bucket.appendingPathComponent("chat-old", isDirectory: true)
        let newChatDir = bucket.appendingPathComponent("chat-new", isDirectory: true)
        try FileManager.default.createDirectory(at: oldChatDir, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: newChatDir, withIntermediateDirectories: true)

        let launchMs = launchTime.timeIntervalSince1970 * 1000
        let oldMeta = #"{"title":"Old chat","cwd":"\#(realWorktreePath)","createdAtMs":\#(launchMs - 60_000),"updatedAtMs":\#(launchMs + 20_000)}"#
        let newMeta = #"{"title":"New chat","cwd":"\#(realWorktreePath)","createdAtMs":\#(launchMs + 2_000),"updatedAtMs":\#(launchMs + 3_000)}"#
        try oldMeta.write(to: oldChatDir.appendingPathComponent("meta.json"), atomically: true, encoding: .utf8)
        try newMeta.write(to: newChatDir.appendingPathComponent("meta.json"), atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.modificationDate: launchTime.addingTimeInterval(20)], ofItemAtPath: oldChatDir.path)
        try FileManager.default.setAttributes([.modificationDate: launchTime.addingTimeInterval(3)], ofItemAtPath: newChatDir.path)

        let cursorFound = RustCoreAgents.discoverSessionMetadata(
            agent: .cursorAgent,
            knownSessionID: nil,
            workingDirectory: worktree,
            since: launchTime,
            home: tempRoot,
            allowCLI: false
        )
        XCTAssertEqual(cursorFound?.id, "chat-new")
        XCTAssertEqual(cursorFound?.title, "New chat")

        // 4. Antigravity: two sessions in the same brain; older session has transcript modified later,
        // newer session has folder created after launch. Rust picks the newer session.
        let agyRoot = tempRoot.appendingPathComponent(".gemini/antigravity-cli", isDirectory: true)
        let agyBrain = agyRoot.appendingPathComponent("brain", isDirectory: true)
        let agyCodec = AntigravityTranscriptCodec(brainDirectory: agyBrain)
        _ = try await agyCodec.writeNative(
            [.userMessage(text: "Old session", timestamp: launchTime)],
            workingDirectory: worktree,
            sessionID: "conv-old"
        )
        _ = try await agyCodec.writeNative(
            [.userMessage(text: "New session", timestamp: launchTime)],
            workingDirectory: worktree,
            sessionID: "conv-new"
        )
        let oldConv = agyBrain.appendingPathComponent("conv-old/.system_generated/logs", isDirectory: true)
        try FileManager.default.createDirectory(at: oldConv, withIntermediateDirectories: true)
        try FileManager.default.setAttributes([.creationDate: launchTime.addingTimeInterval(-60)], ofItemAtPath: agyBrain.appendingPathComponent("conv-old").path)
        let newConv = agyBrain.appendingPathComponent("conv-new/.system_generated/logs", isDirectory: true)
        try FileManager.default.createDirectory(at: newConv, withIntermediateDirectories: true)

        let oldLog = oldConv.appendingPathComponent("transcript.jsonl")
        let newLog = newConv.appendingPathComponent("transcript.jsonl")
        try #"{"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","content":"old\n/tmp/a -> \#(worktree.path)\n"}"#
            .appending("\n")
            .appending(#"{"step_index":1,"source":"SYSTEM","type":"CHECKPOINT","status":"DONE","content":"{{ CHECKPOINT }}\n# USER Objective:\nOld Antigravity Session\n"}"#)
            .write(to: oldLog, atomically: true, encoding: .utf8)
        try #"{"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","content":"new\n/tmp/b -> \#(worktree.path)\n"}"#
            .appending("\n")
            .appending(#"{"step_index":1,"source":"SYSTEM","type":"CHECKPOINT","status":"DONE","content":"{{ CHECKPOINT }}\n# USER Objective:\nNew Antigravity Session\n"}"#)
            .write(to: newLog, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.modificationDate: launchTime.addingTimeInterval(30)], ofItemAtPath: oldLog.path)
        try FileManager.default.setAttributes([.modificationDate: launchTime.addingTimeInterval(30)], ofItemAtPath: agyBrain.appendingPathComponent("conv-old").path)
        try FileManager.default.setAttributes([.modificationDate: launchTime.addingTimeInterval(5)], ofItemAtPath: newLog.path)

        let agyFound = RustCoreAgents.discoverSessionMetadata(
            agent: .antigravity,
            knownSessionID: nil,
            workingDirectory: worktree,
            since: launchTime,
            home: tempRoot,
            antigravityBrain: agyBrain,
            allowCLI: false
        )
        XCTAssertEqual(agyFound?.id, "conv-new")
        XCTAssertEqual(agyFound?.title, "New Antigravity Session")
    }
}
