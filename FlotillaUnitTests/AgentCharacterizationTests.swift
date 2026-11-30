import XCTest
import AgentKit
import HooksKit
import ProcessKit
import SessionKit
import SettingsKit
import SQLite3
import TranscriptKit
@testable import Flotilla

/// P0 characterization tests (`docs/rust-core-agents.md`).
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
            resumeIntent: ResumeIntent = .none,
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

        let resumeOptions: [ResumeIntent] = [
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
            let resumeIntent: ResumeIntent = switch input.resumeKind {
            case "none": .none
            case "freshWithAssignedIdentity": .freshWithAssignedIdentity(input.resumeID!)
            case "resume": .resume(input.resumeID!)
            default: fatalError("unexpected resumeKind \(input.resumeKind)")
            }

            var settings = AppSettings()
            let key = AgentCatalog.descriptor(for: agent).settingsKey
            if !input.extraArguments.isEmpty {
                settings.agentOverrides.arguments[key] = input.extraArguments
            }
            if !input.configuredPath.isEmpty {
                settings.agentOverrides.paths[key] = input.configuredPath
            }

            let plan = CLIAgentProvider(kind: agent).launchPlan(
                goal: input.goal,
                model: input.model,
                effort: effort,
                mode: mode,
                resumeIntent: resumeIntent,
                settings: settings,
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

    // MARK: - SessionProcessManager final argv matrix

    @MainActor
    func testProcessManagerFinalArgvMatrixFixtures() throws {
        let matrixURL = Self.fixturesDir.appendingPathComponent("process-manager-matrix.json")
        let shouldRecord = ProcessInfo.processInfo.environment["FLOTILLA_RECORD_AGENT_FIXTURES"] == "1"

        let tempRoot = FileManager.default.temporaryDirectory
            .appendingPathComponent("flotilla-p0-pm-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempRoot, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempRoot) }

        let hookSupportDir = URL(fileURLWithPath: "/tmp/flotilla-p0-matrix-hooks", isDirectory: true)
        let blockedSupportFile = URL(fileURLWithPath: "/tmp/flotilla-p0-matrix-blocked-hooks", isDirectory: false)
        try? FileManager.default.removeItem(at: hookSupportDir)
        try? FileManager.default.removeItem(at: blockedSupportFile)
        defer {
            try? FileManager.default.removeItem(at: hookSupportDir)
            try? FileManager.default.removeItem(at: blockedSupportFile)
        }

        let fixedSessionID = UUID(uuidString: "11111111-2222-3333-4444-555555555555")!
        let host = HostAppAwareness.Host.current

        struct CaseSpec {
            let agent: AgentKind
            let title: String
            let goal: String
            let model: String?
            let effort: AgentEffort?
            let mode: SessionMode
            let agentSessionID: String?
            let deliverGoal: Bool
            let selfReportInstructions: String?
            let hooksConfigured: Bool
        }

        var specs: [CaseSpec] = []
        for agent in AgentKind.allCases {
            for mode in SessionMode.allCases {
                for agentSessionID in [nil, "native-resume-99"] as [String?] {
                    specs.append(CaseSpec(
                        agent: agent,
                        title: "  Fix Bug  ",
                        goal: "Solve issue",
                        model: "model-x",
                        effort: .high,
                        mode: mode,
                        agentSessionID: agentSessionID,
                        deliverGoal: true,
                        selfReportInstructions: nil,
                        hooksConfigured: true
                    ))
                }
            }
            specs.append(CaseSpec(
                agent: agent,
                title: "",
                goal: "User task",
                model: nil,
                effort: nil,
                mode: .act,
                agentSessionID: nil,
                deliverGoal: true,
                selfReportInstructions: "SELF REPORT\n",
                hooksConfigured: false
            ))
            specs.append(CaseSpec(
                agent: agent,
                title: "Quiet",
                goal: "Ignored",
                model: nil,
                effort: nil,
                mode: .plan,
                agentSessionID: nil,
                deliverGoal: false,
                selfReportInstructions: "SELF REPORT\n",
                hooksConfigured: true
            ))
        }

        var recordedEntries: [ProcessManagerMatrixEntry] = []
        for spec in specs {
            let factory = RecordingProcessFactory()
            let workingHookWriter = HookConfigurationWriter(
                antigravityGlobalHooksFile: tempRoot.appendingPathComponent("agy-hooks.json"),
                cursorGlobalHooksFile: tempRoot.appendingPathComponent("cursor-hooks.json"),
                openCodeGlobalPluginsDirectory: tempRoot.appendingPathComponent("opencode-plugins")
            )
            // When hooksConfigured == false, point hookSupportDirectory at a regular file so configureHooks fails closed.
            let supportURL: URL
            if spec.hooksConfigured {
                supportURL = hookSupportDir
                try? FileManager.default.removeItem(at: hookSupportDir)
                try FileManager.default.createDirectory(at: hookSupportDir, withIntermediateDirectories: true)
            } else {
                supportURL = blockedSupportFile
                try? FileManager.default.removeItem(at: blockedSupportFile)
                try Data().write(to: supportURL)
            }

            let manager = SessionProcessManager(
                locator: AppLayerExecutableLocator(executable: URL(fileURLWithPath: "/usr/bin/env")),
                processFactory: factory,
                environmentProvider: { ["PATH": "/usr/bin:/bin"] },
                tmuxServerProbe: AppLayerTmuxServerProbe(usable: false),
                hookConfigurationWriter: workingHookWriter,
                hookSupportDirectory: supportURL,
                antigravityWorkspaceTruster: nil
            )
            var session = Session(
                id: fixedSessionID,
                title: spec.title,
                goal: spec.goal,
                agent: spec.agent,
                model: spec.model,
                effort: spec.effort,
                projectID: nil,
                workingDirectory: tempRoot,
                startingMode: spec.mode,
                agentSessionID: spec.agentSessionID
            )

            let proc = try manager.start(
                session: session,
                deliverGoal: spec.deliverGoal,
                selfReportInstructions: spec.selfReportInstructions
            )
            let mock = try XCTUnwrap(proc as? MockPTYProcess)
            let hookArgs = spec.hooksConfigured
                ? workingHookWriter.launchArguments(for: spec.agent, supportDirectory: hookSupportDir)
                : []
            let input = ProcessManagerMatrixEntry.Input(
                agent: spec.agent.rawValue,
                sessionID: fixedSessionID.uuidString,
                title: spec.title,
                goal: spec.goal,
                model: spec.model,
                effort: spec.effort?.rawValue,
                mode: spec.mode.rawValue,
                agentSessionID: spec.agentSessionID,
                deliverGoal: spec.deliverGoal,
                selfReportInstructions: spec.selfReportInstructions,
                hooksConfigured: spec.hooksConfigured,
                hookSupportDirectory: supportURL.path,
                hookArguments: hookArgs,
                hostName: host.name,
                hostBundleIdentifier: host.bundleIdentifier
            )
            let joinedInput = Data(mock.sentInput.joined())
            let output = ProcessManagerMatrixEntry.Output(
                arguments: mock.startedArguments,
                initialInputUTF8: joinedInput.isEmpty ? nil : String(data: joinedInput, encoding: .utf8)
            )
            recordedEntries.append(ProcessManagerMatrixEntry(input: input, output: output))
        }

        if shouldRecord {
            try FileManager.default.createDirectory(at: Self.fixturesDir, withIntermediateDirectories: true)
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            let data = try encoder.encode(recordedEntries)
            try data.write(to: matrixURL, options: .atomic)
        } else {
            let data = try Data(contentsOf: matrixURL)
            let expected = try JSONDecoder().decode([ProcessManagerMatrixEntry].self, from: data)
            XCTAssertEqual(recordedEntries, expected)
        }
    }

    // MARK: - Item 3: Two sessions in one worktree characterization

    /// Characterizes the P0 discovery discrepancy (`docs/rust-core-agents.md`, item 3):
    /// when two sessions share one worktree (e.g. a newly launched session B and an
    /// older session A that receives new output), AgentKit's providers pick the
    /// most recently modified session (and Claude's also matches folder names by
    /// loose substring `contains`), whereas TranscriptKit's `discoverSession`
    /// picks the earliest session created after launch with exact cwd.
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
        // Because ClaudeSessionProvider uses `name.contains(workingDirectory.lastPathComponent)`
        // and sorts by mtime, `ClaudeSessionProvider` picks the unrelated `my-app-2` session.
        let claudeBase = tempRoot.appendingPathComponent(".claude", isDirectory: true)
        let appSlug = claudeBase.appendingPathComponent("projects/-tmp-app", isDirectory: true)
        let siblingSlug = claudeBase.appendingPathComponent("projects/-tmp-my-app-2", isDirectory: true)
        try FileManager.default.createDirectory(at: appSlug, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: siblingSlug, withIntermediateDirectories: true)

        let realClaudeFile = appSlug.appendingPathComponent("real-app-session.jsonl")
        try #"{"type":"user","cwd":"\#(worktree.path)","message":{"role":"user","content":"Fix app"}}"#
            .appending("\n")
            .write(to: realClaudeFile, atomically: true, encoding: .utf8)
        let siblingClaudeFile = siblingSlug.appendingPathComponent("sibling-session.jsonl")
        try #"{"type":"user","cwd":"\#(siblingWorktree.path)","message":{"role":"user","content":"Sibling"}}"#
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

        let claudeProvider = ClaudeSessionProvider(claudeBaseURL: claudeBase)
        let claudeFound = try await claudeProvider.fetchLatestSession(for: worktree, since: launchTime)
        XCTAssertEqual(claudeFound?.id, "sibling-session", "Documents current ClaudeSessionProvider substring+mtime bug")

        // 2. Codex: two rollout files in the same worktree; older thread gets touched after launch,
        // newer thread created after launch. CodexSessionProvider uses createdAt >= since (earliest),
        // matching CodexTranscriptCodec.discoverSession.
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

        let rolloutLaunch = Date(timeIntervalSince1970: 1_796_033_000) // 2026-11-30T10:03:20Z (approx)
        let codexCodec = CodexTranscriptCodec(homeDirectory: tempRoot)
        let codexDiscovered = try codexCodec.discoverSession(
            workingDirectory: worktree,
            since: ISO8601DateFormatter().date(from: "2026-11-30T10:02:00Z")!
        )
        XCTAssertEqual(codexDiscovered?.sessionID, "22222222-2222-2222-2222-222222222222")
        _ = rolloutLaunch

        // 3. Cursor: two chats in the same worktree bucket; older chat updated after launch,
        // newer chat created after launch. CursorSessionProvider picks newest mtime (older chat!),
        // while CursorTranscriptCodec.discoverSession picks earliest created >= since (newer chat).
        let cursorHome = tempRoot.appendingPathComponent(".cursor", isDirectory: true)
        let realWorktreePath = worktree.resolvingSymlinksInPath().path
        let bucket = cursorHome.appendingPathComponent("chats/\(CursorSessionProvider.chatBucketHash(for: realWorktreePath))", isDirectory: true)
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

        let cursorProvider = CursorSessionProvider(cursorHomeURL: cursorHome)
        let cursorProviderFound = try await cursorProvider.fetchLatestSession(for: worktree, since: launchTime)
        XCTAssertEqual(cursorProviderFound?.id, "chat-old", "Documents CursorSessionProvider picking older updated chat")

        let cursorCodec = CursorTranscriptCodec(homeDirectory: tempRoot)
        let cursorCodecFound = try cursorCodec.discoverSession(workingDirectory: worktree, since: launchTime)
        XCTAssertEqual(cursorCodecFound?.sessionID, "chat-new", "Transcript codec picks the session created after launch")

        // 4. Antigravity: two sessions in the same worktree; older session has transcript modified later,
        // newer session has folder created after launch.
        let agyBrain = tempRoot.appendingPathComponent(".gemini/antigravity-cli/brain", isDirectory: true)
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

        let agyProvider = ExperimentalAntigravitySessionProvider(brainURL: agyBrain)
        let agyFound = try await agyProvider.fetchLatestSession(for: worktree, since: launchTime)
        XCTAssertEqual(agyFound?.id, "conv-old", "Documents ExperimentalAntigravitySessionProvider picking older modified session")
    }
}
