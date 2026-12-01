import Darwin
import Foundation
import GRDB
import GitKit
@testable import HooksKit
import ProcessKit
import SessionKit
import SettingsKit
import TerminalKit
import XCTest
@testable import PersistenceKit
@testable import Flotilla

/// S0 characterization and bug-reproduction tests (`docs/rust-core-sessions.md`).
///
/// Pins current Swift behavior across:
/// - Hook event parsing (`SessionFixtures/hook-corpus.json`)
/// - Provider hook configuration (`SessionFixtures/provider-config-matrix.json`)
/// - SQLite migrations, WAL handling, and permission log (`SessionFixtures/db/`)
/// - Settings decoding and migration (`SessionFixtures/settings-fixtures.json`)
/// - Missing-resume-ID CLI errors (`SessionFixtures/resume-missing-errors.json`)
/// - Bug reproductions for B12, B13, B16, B17, B18, B21, and B22.
final class SessionCharacterizationTests: XCTestCase {
    private static let testsDir: URL = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()

    private static let fixturesDir: URL = testsDir
        .appendingPathComponent("SessionFixtures", isDirectory: true)

    private static let providerFixturesDir: URL = testsDir
        .appendingPathComponent("ProviderFixtures", isDirectory: true)

    private static var shouldRecord: Bool {
        ProcessInfo.processInfo.environment["FLOTILLA_RECORD_SESSION_FIXTURES"] == "1"
    }

    private static let fixedDate = Date(timeIntervalSince1970: 1_700_000_000)
    private static let laterDate = Date(timeIntervalSince1970: 1_700_003_600)

    // MARK: - Codable Fixture Shapes

    private struct HookCorpus: Codable, Equatable {
        struct PermissionExpectation: Codable, Equatable {
            let toolName: String
            let primaryArgument: String?
        }

        struct IdentityExpectation: Codable, Equatable {
            let nativeSessionID: String
            let source: String?
        }

        struct Case: Codable, Equatable {
            let name: String
            let agent: String
            let line: String
            let expectedStatus: String?
            let expectedWaitingReason: String?
            let expectedCause: String?
            let expectedPermission: PermissionExpectation?
            let expectedIdentity: IdentityExpectation?
        }

        let cases: [Case]
    }

    private struct ProviderConfigMatrix: Codable, Equatable {
        struct LaunchArgumentsCase: Codable, Equatable {
            let agent: String
            let arguments: [String]
            let parsedClaudeSettings: String?
        }

        struct ScriptCase: Codable, Equatable {
            let agent: String
            let relativePath: String
            let contents: String
            let isExecutable: Bool
        }

        struct SharedMergeCase: Codable, Equatable {
            let name: String
            let agent: String
            let initialGlobalJSON: String?
            let initialLegacyProjectJSON: String?
            let legacyProjectRelativePath: String?
            let expectedConfigureResult: Bool
            let expectedGlobalJSON: String?
            let expectedLegacyProjectExists: Bool
            let expectedLegacyProjectJSON: String?
        }

        struct LegacyCleanupCase: Codable, Equatable {
            let name: String
            let kind: String
            let initialFiles: [String: String]
            let expectedChanged: Bool?
            let expectedRemainingFiles: [String: String]
        }

        let supportPlaceholder: String
        let launchArguments: [LaunchArgumentsCase]
        let scripts: [ScriptCase]
        let sharedMerges: [SharedMergeCase]
        let legacyCleanups: [LegacyCleanupCase]
    }

    private struct SettingsFixtures: Codable, Equatable {
        let currentPayloadJSON: String
        let preVersionStampPayloadJSON: String
        let unknownEnumValuePayloadJSON: String
    }

    private struct ResumeMissingErrors: Codable, Equatable {
        struct ProviderError: Codable, Equatable {
            let agent: String
            let invocation: [String]
            let cliVersion: String?
            let exitCode: Int?
            let exitsImmediately: Bool
            let output: String?
            let notes: String
        }

        let documentedAt: String
        let purpose: String
        let providers: [ProviderError]
    }

    // MARK: - 1. Hook Corpus

    func testHookCorpusFixtures() throws {
        let corpusURL = Self.fixturesDir.appendingPathComponent("hook-corpus.json")
        if Self.shouldRecord {
            let corpus = try buildHookCorpus()
            try writeJSON(corpus, to: corpusURL)
        }

        let corpus = try readJSON(HookCorpus.self, from: corpusURL)
        XCTAssertGreaterThanOrEqual(corpus.cases.count, 100)

        let coveredAgents = Set(corpus.cases.compactMap { AgentKind(rawValue: $0.agent) })
        XCTAssertEqual(coveredAgents, Set(AgentKind.allCases))

        for entry in corpus.cases {
            let agent = try XCTUnwrap(AgentKind(rawValue: entry.agent), "Unknown agent \(entry.agent)")
            let parsed = RustCoreHooks.parseHookLine(entry.line, agent: agent)
            let observation = parsed.status
            let permission = parsed.permission
            let identity = parsed.identity

            XCTAssertEqual(observation?.status.rawValue, entry.expectedStatus, "status mismatch for \(entry.name)")
            XCTAssertEqual(observation?.waitingReason?.rawValue, entry.expectedWaitingReason, "waitingReason mismatch for \(entry.name)")
            XCTAssertEqual(observation?.cause, entry.expectedCause, "cause mismatch for \(entry.name)")

            if let expectedPermission = entry.expectedPermission {
                let actual = try XCTUnwrap(permission, "expected permission for \(entry.name)")
                XCTAssertEqual(actual.toolName, expectedPermission.toolName, entry.name)
                XCTAssertEqual(actual.primaryArgument, expectedPermission.primaryArgument, entry.name)
            } else {
                XCTAssertNil(permission, "unexpected permission for \(entry.name)")
            }

            if let expectedIdentity = entry.expectedIdentity {
                let actual = try XCTUnwrap(identity, "expected identity for \(entry.name)")
                XCTAssertEqual(actual.nativeSessionID, expectedIdentity.nativeSessionID, entry.name)
                XCTAssertEqual(actual.source, expectedIdentity.source, entry.name)
            } else {
                XCTAssertNil(identity, "unexpected identity for \(entry.name)")
            }
        }
    }

    private func buildHookCorpus() throws -> HookCorpus {
        var rawCases: [(name: String, agent: AgentKind, line: String)] = []

        // 1. All captured ProviderFixtures hook files.
        let providerDirs = try FileManager.default.contentsOfDirectory(
            at: Self.providerFixturesDir,
            includingPropertiesForKeys: [.isDirectoryKey]
        ).filter { (try? $0.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true }
            .sorted { $0.lastPathComponent < $1.lastPathComponent }

        struct ProviderManifest: Decodable {
            struct Fixture: Decodable {
                let file: String
                let source: String
            }
            let agent: AgentKind
            let fixtures: [Fixture]
        }

        for dir in providerDirs {
            let manifestData = try Data(contentsOf: dir.appendingPathComponent("manifest.json"))
            let manifest = try JSONDecoder().decode(ProviderManifest.self, from: manifestData)
            for fixture in manifest.fixtures where fixture.source == "hook" {
                let fileData = try Data(contentsOf: dir.appendingPathComponent(fixture.file))
                let obj = try JSONSerialization.jsonObject(with: fileData)
                let compactData = try JSONSerialization.data(withJSONObject: obj, options: [.sortedKeys])
                let line = String(decoding: compactData, as: UTF8.self)
                rawCases.append(("fixture:\(dir.lastPathComponent)/\(fixture.file)", manifest.agent, line))
            }
        }

        // 2. Documented and edge-case hook lines per provider.
        let synthetic: [(String, AgentKind, String)] = [
            // Claude Code
            ("claude-background-helper-ignored", .claudeCode, #"{"hook_event_name":"PostToolUse","agent_id":"helper-1","tool_name":"Read"}"#),
            ("claude-background-helper-empty-type-ignored", .claudeCode, #"{"hook_event_name":"Stop","agent_id":"helper-1","agent_type":""}"#),
            ("claude-real-subagent-counted", .claudeCode, #"{"hook_event_name":"PreToolUse","agent_id":"sub-1","agent_type":"research","tool_name":"Read"}"#),
            ("claude-notification-idle-prompt", .claudeCode, #"{"hook_event_name":"Notification","notification_type":"idle_prompt","message":"Waiting for input"}"#),
            ("claude-notification-permission-plan", .claudeCode, #"{"hook_event_name":"Notification","notification_type":"permission_prompt","message":"Claude Code needs your approval for the plan"}"#),
            ("claude-notification-permission-tool", .claudeCode, #"{"hook_event_name":"Notification","notification_type":"permission_prompt","message":"Claude needs your permission to use Bash"}"#),
            ("claude-notification-elicitation-dialog", .claudeCode, #"{"hook_event_name":"Notification","notification_type":"elicitation_dialog","message":"Need input"}"#),
            ("claude-notification-elicitation-url", .claudeCode, #"{"hook_event_name":"Notification","notification_type":"elicitation_url_dialog"}"#),
            ("claude-notification-agent-needs-input", .claudeCode, #"{"hook_event_name":"Notification","notification_type":"agent_needs_input"}"#),
            ("claude-notification-elicitation-complete", .claudeCode, #"{"hook_event_name":"Notification","notification_type":"elicitation_complete"}"#),
            ("claude-notification-elicitation-response", .claudeCode, #"{"hook_event_name":"Notification","notification_type":"elicitation_response"}"#),
            ("claude-notification-quota-auto-resume", .claudeCode, #"{"hook_event_name":"Notification","notification_type":"quota_auto_resume_fired"}"#),
            ("claude-notification-auth-success-ignored", .claudeCode, #"{"hook_event_name":"Notification","notification_type":"auth_success"}"#),
            ("claude-user-prompt-submit", .claudeCode, #"{"hook_event_name":"UserPromptSubmit","session_id":"c-1"}"#),
            ("claude-stop-failure", .claudeCode, #"{"hook_event_name":"StopFailure","error":"rate_limit","error_details":"429 too many requests"}"#),
            ("claude-post-tool-use-failure-interrupt", .claudeCode, #"{"hook_event_name":"PostToolUseFailure","is_interrupt":true,"tool_name":"Bash"}"#),
            ("claude-post-tool-use-failure-non-interrupt", .claudeCode, #"{"hook_event_name":"PostToolUseFailure","is_interrupt":false,"tool_name":"Bash"}"#),
            ("claude-permission-denied", .claudeCode, #"{"hook_event_name":"PermissionDenied","tool_name":"Write"}"#),
            ("claude-pre-compact", .claudeCode, #"{"hook_event_name":"PreCompact"}"#),
            ("claude-subagent-start", .claudeCode, #"{"hook_event_name":"SubagentStart"}"#),
            ("claude-post-compact-manual", .claudeCode, #"{"hook_event_name":"PostCompact","trigger":"manual"}"#),
            ("claude-post-compact-auto", .claudeCode, #"{"hook_event_name":"PostCompact","trigger":"auto"}"#),
            ("claude-pre-tool-use-read", .claudeCode, #"{"hook_event_name":"PreToolUse","tool_name":"Read","tool_input":{"file_path":"/tmp/a.swift","limit":100,"recursive":true,"tags":["a","b"],"meta":{"x":1}}}"#),
            ("claude-permission-request-edit", .claudeCode, #"{"hook_event_name":"PermissionRequest","tool_name":"Edit","tool_input":{"file_path":"/tmp/a.swift","old_string":"a","new_string":"b"}}"#),
            ("claude-permission-request-write-path", .claudeCode, #"{"hook_event_name":"PermissionRequest","tool_name":"Write","tool_input":{"path":"/tmp/b.swift"}}"#),
            ("claude-permission-request-webfetch", .claudeCode, #"{"hook_event_name":"PermissionRequest","tool_name":"WebFetch","tool_input":{"url":"https://example.com"}}"#),
            ("claude-permission-request-exit-plan", .claudeCode, #"{"hook_event_name":"PermissionRequest","tool_name":"ExitPlanMode"}"#),
            ("claude-permission-request-ask-question", .claudeCode, #"{"hook_event_name":"PermissionRequest","tool_name":"AskUserQuestion"}"#),
            ("claude-session-start-startup", .claudeCode, #"{"hook_event_name":"SessionStart","session_id":"claude-sess-1","source":"startup"}"#),
            ("claude-session-start-clear", .claudeCode, #"{"hook_event_name":"SessionStart","session_id":"claude-sess-2","source":"clear"}"#),
            ("claude-session-start-empty-id", .claudeCode, #"{"hook_event_name":"SessionStart","session_id":"","source":"startup"}"#),
            ("claude-long-summary-truncation", .claudeCode, #"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":""# + String(repeating: "x", count: 250) + #""}}"#),
            ("claude-unknown-event", .claudeCode, #"{"hook_event_name":"FutureEvent"}"#),
            ("claude-malformed-json", .claudeCode, "not json at all"),

            // Antigravity
            ("agy-pre-tool-use-ask-question", .antigravity, #"{"event":"PreToolUse","payload":{"toolCall":{"name":"ask_question","args":{"questions":[{"question":"Proceed?"}]}}}}"#),
            ("agy-pre-tool-use-run-command", .antigravity, #"{"event":"PreToolUse","payload":{"toolCall":{"name":"run_command","args":{"CommandLine":"ls -la"}}}}"#),
            ("agy-post-tool-use-plan-feedback", .antigravity, #"{"event":"PostToolUse","payload":{"toolCall":{"name":"write_to_file","args":{"ArtifactMetadata":{"RequestFeedback":true},"TargetFile":"/tmp/plan.md"}}}}"#),
            ("agy-post-tool-use-plan-no-feedback", .antigravity, #"{"event":"PostToolUse","payload":{"toolCall":{"name":"write_to_file","args":{"ArtifactMetadata":{"RequestFeedback":false}}}}}"#),
            ("agy-pre-invocation", .antigravity, #"{"event":"PreInvocation","payload":{"invocationNum":3}}"#),
            ("agy-stop-not-idle", .antigravity, #"{"event":"Stop","payload":{"fullyIdle":false,"error":""}}"#),
            ("agy-stop-fully-idle-with-error", .antigravity, #"{"event":"Stop","payload":{"fullyIdle":true,"terminationReason":"ERROR","error":"timeout"}}"#),
            ("agy-unknown-event", .antigravity, #"{"event":"FutureEvent","payload":{}}"#),

            // Codex CLI
            ("codex-user-prompt-submit", .codexCLI, #"{"hook_event_name":"UserPromptSubmit"}"#),
            ("codex-interrupt", .codexCLI, #"{"hook_event_name":"Interrupt"}"#),
            ("codex-pre-tool-use-request-input", .codexCLI, #"{"hook_event_name":"PreToolUse","tool_name":"request_user_input"}"#),
            ("codex-pre-tool-use-ask-question", .codexCLI, #"{"hook_event_name":"PreToolUse","tool_name":"AskUserQuestion"}"#),
            ("codex-pre-tool-use-shell", .codexCLI, #"{"hook_event_name":"PreToolUse","tool_name":"shell","tool_input":{"command":"ls"}}"#),
            ("codex-post-tool-use", .codexCLI, #"{"hook_event_name":"PostToolUse","tool_name":"shell"}"#),
            ("codex-permission-request-bash", .codexCLI, #"{"hook_event_name":"PermissionRequest","tool_name":"local_shell","tool_input":{"command":"rm -rf build"}}"#),
            ("codex-stop-plan-null", .codexCLI, #"{"hook_event_name":"Stop","last_assistant_message":null}"#),
            ("codex-stop-message", .codexCLI, #"{"hook_event_name":"Stop","last_assistant_message":"Done"}"#),

            // OpenCode
            ("opencode-tool-before", .openCode, #"{"event":"tool.execute.before","tool":"bash"}"#),
            ("opencode-tool-after", .openCode, #"{"event":"tool.execute.after","tool":"edit"}"#),
            ("opencode-session-status-busy", .openCode, #"{"event":"session.status","status":"busy"}"#),
            ("opencode-session-status-retry", .openCode, #"{"event":"session.status","status":"retry","attempt":2}"#),
            ("opencode-session-status-idle", .openCode, #"{"event":"session.status","status":"idle"}"#),
            ("opencode-session-idle", .openCode, #"{"event":"session.idle"}"#),
            ("opencode-permission-asked", .openCode, #"{"event":"permission.asked","permission":"bash","patterns":["git status"]}"#),
            ("opencode-permission-v2-asked", .openCode, #"{"event":"permission.v2.asked","permission":"edit"}"#),
            ("opencode-question-asked", .openCode, #"{"event":"question.asked"}"#),
            ("opencode-question-v2-asked", .openCode, #"{"event":"question.v2.asked"}"#),
            ("opencode-permission-replied", .openCode, #"{"event":"permission.replied"}"#),
            ("opencode-question-replied", .openCode, #"{"event":"question.replied"}"#),
            ("opencode-question-rejected", .openCode, #"{"event":"question.v2.rejected"}"#),
            ("opencode-session-error", .openCode, #"{"event":"session.error","message":"Rate limit"}"#),
            ("opencode-session-compacted", .openCode, #"{"event":"session.compacted"}"#),
            ("opencode-session-created", .openCode, #"{"event":"session.created","sessionID":"ses_abc123"}"#),

            // Cursor Agent
            ("cursor-before-submit-prompt", .cursorAgent, #"{"flotilla_provider":"cursor","hook_event_name":"beforeSubmitPrompt","payload":{"prompt":"hi"}}"#),
            ("cursor-pre-tool-use-ask-question", .cursorAgent, #"{"hook_event_name":"preToolUse","payload":{"tool_name":"AskQuestion"}}"#),
            ("cursor-before-shell-execution", .cursorAgent, #"{"hook_event_name":"beforeShellExecution","payload":{"command":"echo hi"}}"#),
            ("cursor-before-mcp-execution", .cursorAgent, #"{"hook_event_name":"beforeMCPExecution","payload":{"toolName":"mcp_search"}}"#),
            ("cursor-post-tool-use-flat", .cursorAgent, #"{"hook_event_name":"postToolUse","tool_name":"Read"}"#),
            ("cursor-post-tool-use-failure-interrupt", .cursorAgent, #"{"hook_event_name":"postToolUseFailure","payload":{"is_interrupt":true}}"#),
            ("cursor-post-tool-use-failure-non-interrupt", .cursorAgent, #"{"hook_event_name":"postToolUseFailure","payload":{"is_interrupt":false}}"#),
            ("cursor-after-shell-execution", .cursorAgent, #"{"hook_event_name":"afterShellExecution","payload":{"command":"echo hi"}}"#),
            ("cursor-after-file-edit", .cursorAgent, #"{"hook_event_name":"afterFileEdit"}"#),
            ("cursor-subagent-start", .cursorAgent, #"{"hook_event_name":"subagentStart"}"#),
            ("cursor-pre-compact", .cursorAgent, #"{"hook_event_name":"preCompact"}"#),
            ("cursor-after-agent-thought", .cursorAgent, #"{"hook_event_name":"afterAgentThought","payload":{"text":"thinking"}}"#),
            ("cursor-after-agent-response", .cursorAgent, #"{"hook_event_name":"afterAgentResponse","payload":{"text":"done"}}"#),
            ("cursor-session-end", .cursorAgent, #"{"hook_event_name":"sessionEnd"}"#),
            ("cursor-stop-request-summary", .cursorAgent, #"{"hook_event_name":"stop","request":{"status":"completed"}}"#),
        ]
        rawCases.append(contentsOf: synthetic)

        let built: [HookCorpus.Case] = rawCases.map { name, agent, line in
            let parsed = RustCoreHooks.parseHookLine(line, agent: agent)
            let obs = parsed.status
            let perm = parsed.permission
            let ident = parsed.identity
            return HookCorpus.Case(
                name: name,
                agent: agent.rawValue,
                line: line,
                expectedStatus: obs?.status.rawValue,
                expectedWaitingReason: obs?.waitingReason?.rawValue,
                expectedCause: obs?.cause,
                expectedPermission: perm.map { .init(toolName: $0.toolName, primaryArgument: $0.primaryArgument) },
                expectedIdentity: ident.map { .init(nativeSessionID: $0.nativeSessionID, source: $0.source) }
            )
        }
        return HookCorpus(cases: built)
    }

    // MARK: - 2. Provider Config Matrix

    func testProviderConfigMatrixFixtures() throws {
        let matrixURL = Self.fixturesDir.appendingPathComponent("provider-config-matrix.json")
        if Self.shouldRecord {
            let matrix = try buildProviderConfigMatrix()
            try writeJSON(matrix, to: matrixURL)
        }

        let matrix = try readJSON(ProviderConfigMatrix.self, from: matrixURL)
        let supportDir = URL(fileURLWithPath: matrix.supportPlaceholder, isDirectory: true)

        // Launch arguments
        for expected in matrix.launchArguments {
            let agent = try XCTUnwrap(AgentKind(rawValue: expected.agent))
            let actual = RustCoreHooks.launchArguments(for: agent, supportDirectory: supportDir)
            XCTAssertEqual(actual, expected.arguments, "launchArguments mismatch for \(agent.rawValue)")
            if let expectedParsed = expected.parsedClaudeSettings {
                XCTAssertEqual(actual.count, 2)
                XCTAssertEqual(actual[0], "--settings")
                let normalized = try canonicalSortedJSON(actual[1])
                XCTAssertEqual(normalized, expectedParsed)
            }
        }

        // Wrapper scripts & OpenCode plugin
        for script in matrix.scripts {
            let agent = try XCTUnwrap(AgentKind(rawValue: script.agent))
            let tempRoot = try makeTempDir("flotilla-s0-script")
            defer { try? FileManager.default.removeItem(at: tempRoot) }
            let tempSupport = tempRoot.appendingPathComponent("support", isDirectory: true)
            let tempWork = tempRoot.appendingPathComponent("work", isDirectory: true)
            let tempPlugins = tempRoot.appendingPathComponent("opencode/plugins", isDirectory: true)
            try FileManager.default.createDirectory(at: tempWork, withIntermediateDirectories: true)

            let paths = RustHookGlobalConfigPaths(
                antigravityGlobalHooksFile: tempRoot.appendingPathComponent("gemini/hooks.json"),
                cursorGlobalHooksFile: tempRoot.appendingPathComponent("cursor/hooks.json"),
                openCodeGlobalPluginsDirectory: tempPlugins
            )
            XCTAssertTrue(
                RustCoreHooks.prepareHooks(
                    for: agent,
                    sessionID: UUID(),
                    workingDirectory: tempWork,
                    supportDirectory: tempSupport,
                    paths: paths
                ).succeeded
            )

            let baseDir = agent == .openCode ? tempPlugins : tempSupport
            let fileURL = baseDir.appendingPathComponent(script.relativePath)
            let actualContent = try String(contentsOf: fileURL, encoding: .utf8)
                .replacingOccurrences(of: tempSupport.path, with: matrix.supportPlaceholder)
            XCTAssertEqual(actualContent, script.contents, "script content mismatch for \(script.agent)")
            let attrs = try FileManager.default.attributesOfItem(atPath: fileURL.path)
            let mode = (attrs[.posixPermissions] as? NSNumber)?.intValue ?? 0
            XCTAssertEqual((mode & 0o111) != 0, script.isExecutable, "executable bit mismatch for \(script.agent)")
        }

        // Shared config merges
        for merge in matrix.sharedMerges {
            let agent = try XCTUnwrap(AgentKind(rawValue: merge.agent))
            let tempRoot = try makeTempDir("flotilla-s0-merge")
            defer { try? FileManager.default.removeItem(at: tempRoot) }
            let tempSupport = tempRoot.appendingPathComponent("support", isDirectory: true)
            let tempWork = tempRoot.appendingPathComponent("work", isDirectory: true)
            try FileManager.default.createDirectory(at: tempWork, withIntermediateDirectories: true)

            let globalURL = tempRoot.appendingPathComponent("global/hooks.json")
            if let initialGlobal = merge.initialGlobalJSON {
                try FileManager.default.createDirectory(at: globalURL.deletingLastPathComponent(), withIntermediateDirectories: true)
                try Data(initialGlobal.utf8).write(to: globalURL)
            }
            var legacyURL: URL?
            if let rel = merge.legacyProjectRelativePath, let initialLegacy = merge.initialLegacyProjectJSON {
                let target = tempWork.appendingPathComponent(rel)
                try FileManager.default.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
                try Data(initialLegacy.utf8).write(to: target)
                legacyURL = target
            }

            let paths = RustHookGlobalConfigPaths(
                antigravityGlobalHooksFile: agent == .antigravity ? globalURL : tempRoot.appendingPathComponent("unused-agy.json"),
                cursorGlobalHooksFile: agent == .cursorAgent ? globalURL : tempRoot.appendingPathComponent("unused-cursor.json"),
                openCodeGlobalPluginsDirectory: tempRoot.appendingPathComponent("unused-opencode", isDirectory: true)
            )
            let ok = RustCoreHooks.prepareHooks(
                for: agent,
                sessionID: UUID(),
                workingDirectory: tempWork,
                supportDirectory: tempSupport,
                paths: paths
            ).succeeded
            XCTAssertEqual(ok, merge.expectedConfigureResult, merge.name)

            if let expectedGlobal = merge.expectedGlobalJSON {
                let actualGlobal = try String(contentsOf: globalURL, encoding: .utf8)
                XCTAssertEqual(actualGlobal, expectedGlobal, merge.name)
            }
            if let legacyURL {
                XCTAssertEqual(FileManager.default.fileExists(atPath: legacyURL.path), merge.expectedLegacyProjectExists, merge.name)
                if let expectedLegacy = merge.expectedLegacyProjectJSON {
                    XCTAssertEqual(try String(contentsOf: legacyURL, encoding: .utf8), expectedLegacy, merge.name)
                }
            }
        }

        // Legacy cleanups (OpenCode & Claude)
        for cleanup in matrix.legacyCleanups {
            let tempWork = try makeTempDir("flotilla-s0-cleanup")
            defer { try? FileManager.default.removeItem(at: tempWork) }
            for (rel, content) in cleanup.initialFiles {
                let target = tempWork.appendingPathComponent(rel)
                try FileManager.default.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
                try Data(content.utf8).write(to: target)
            }

            let changed: Bool?
            switch cleanup.kind {
            case "claudeLegacyProject":
                changed = RustCoreHooks.removeLegacyClaudeHookGroups(in: tempWork)
            case "openCodeLegacyProject":
                RustCoreHooks.removeLegacyOpenCodeProjectPlugins(in: tempWork)
                changed = nil
            default:
                XCTFail("Unknown cleanup kind \(cleanup.kind)")
                return
            }
            XCTAssertEqual(changed, cleanup.expectedChanged, cleanup.name)

            let remaining = try collectRelativeFiles(under: tempWork)
            XCTAssertEqual(remaining, cleanup.expectedRemainingFiles, cleanup.name)
        }
    }

    private func buildProviderConfigMatrix() throws -> ProviderConfigMatrix {
        let placeholder = "/SUPPORT"
        let supportPlaceholderURL = URL(fileURLWithPath: placeholder, isDirectory: true)

        let launchCases: [ProviderConfigMatrix.LaunchArgumentsCase] = try AgentKind.allCases.map { agent in
            let args = RustCoreHooks.launchArguments(for: agent, supportDirectory: supportPlaceholderURL)
            let parsedClaude: String? = (agent == .claudeCode && args.count == 2) ? try canonicalSortedJSON(args[1]) : nil
            return .init(agent: agent.rawValue, arguments: args, parsedClaudeSettings: parsedClaude)
        }

        // Capture scripts written by prepareHooks
        var scripts: [ProviderConfigMatrix.ScriptCase] = []
        let scriptSpecs: [(AgentKind, String, Bool)] = [
            (.codexCLI, "hooks/flotilla-codex.sh", true),
            (.antigravity, "hooks/flotilla-antigravity.sh", true),
            (.cursorAgent, "hooks/flotilla-cursor.sh", true),
            (.openCode, "flotilla-status.js", false),
        ]
        for (agent, relPath, _) in scriptSpecs {
            let tempRoot = try makeTempDir("flotilla-s0-rec-script")
            defer { try? FileManager.default.removeItem(at: tempRoot) }
            let tempSupport = tempRoot.appendingPathComponent("support", isDirectory: true)
            let tempWork = tempRoot.appendingPathComponent("work", isDirectory: true)
            let tempPlugins = tempRoot.appendingPathComponent("opencode/plugins", isDirectory: true)
            try FileManager.default.createDirectory(at: tempWork, withIntermediateDirectories: true)

            let paths = RustHookGlobalConfigPaths(
                antigravityGlobalHooksFile: tempRoot.appendingPathComponent("gemini/hooks.json"),
                cursorGlobalHooksFile: tempRoot.appendingPathComponent("cursor/hooks.json"),
                openCodeGlobalPluginsDirectory: tempPlugins
            )
            XCTAssertTrue(
                RustCoreHooks.prepareHooks(
                    for: agent,
                    sessionID: UUID(),
                    workingDirectory: tempWork,
                    supportDirectory: tempSupport,
                    paths: paths
                ).succeeded
            )
            let base = agent == .openCode ? tempPlugins : tempSupport
            let target = base.appendingPathComponent(relPath)
            let raw = try String(contentsOf: target, encoding: .utf8)
                .replacingOccurrences(of: tempSupport.path, with: placeholder)
            let attrs = try FileManager.default.attributesOfItem(atPath: target.path)
            let mode = (attrs[.posixPermissions] as? NSNumber)?.intValue ?? 0
            scripts.append(.init(agent: agent.rawValue, relativePath: relPath, contents: raw, isExecutable: (mode & 0o111) != 0))
        }

        // Capture shared config merge results
        let mergeSpecs: [(name: String, agent: AgentKind, global: String?, legacyRel: String?, legacyJSON: String?)] = [
            ("antigravity-fresh", .antigravity, nil, nil, nil),
            ("antigravity-preserve-other-and-clean-legacy", .antigravity,
             #"{"customKey":{"enabled":true},"flotilla-status":{"stale":true}}"#,
             ".agents/hooks.json",
             #"{"flotilla-status":{"old":true},"team-hook":{"cmd":"echo hi"}}"#),
            ("antigravity-malformed-global-untouched", .antigravity, "{not valid json", nil, nil),
            ("cursor-fresh", .cursorAgent, nil, ".cursor/hooks.json", #"{"version":1,"hooks":{"stop":[{"command":"wrapper $(dirname \"$FLOTILLA_HOOK_EVENT_FILE\")/flotilla-cursor.sh"}]}}"#),
            ("cursor-preserve-other-strip-obsolete-flotilla", .cursorAgent,
             #"{"version":2,"hooks":{"sessionStart":[{"command":"exec flotilla-cursor.sh"}],"stop":[{"command":"other-tool"},{"command":"old flotilla-cursor.sh"}]}}"#,
             ".cursor/hooks.json",
             #"{"version":1,"hooks":{"stop":[{"command":"other-tool"},{"command":"old flotilla-cursor.sh"}]}}"#),
            ("cursor-malformed-global-untouched", .cursorAgent, "{bad json", nil, nil),
        ]

        var merges: [ProviderConfigMatrix.SharedMergeCase] = []
        for spec in mergeSpecs {
            let tempRoot = try makeTempDir("flotilla-s0-rec-merge")
            defer { try? FileManager.default.removeItem(at: tempRoot) }
            let tempSupport = tempRoot.appendingPathComponent("support", isDirectory: true)
            let tempWork = tempRoot.appendingPathComponent("work", isDirectory: true)
            try FileManager.default.createDirectory(at: tempWork, withIntermediateDirectories: true)

            let globalURL = tempRoot.appendingPathComponent("global/hooks.json")
            if let g = spec.global {
                try FileManager.default.createDirectory(at: globalURL.deletingLastPathComponent(), withIntermediateDirectories: true)
                try Data(g.utf8).write(to: globalURL)
            }
            var legacyURL: URL?
            if let rel = spec.legacyRel, let l = spec.legacyJSON {
                let target = tempWork.appendingPathComponent(rel)
                try FileManager.default.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
                try Data(l.utf8).write(to: target)
                legacyURL = target
            }
            let paths = RustHookGlobalConfigPaths(
                antigravityGlobalHooksFile: spec.agent == .antigravity ? globalURL : tempRoot.appendingPathComponent("unused-agy.json"),
                cursorGlobalHooksFile: spec.agent == .cursorAgent ? globalURL : tempRoot.appendingPathComponent("unused-cursor.json"),
                openCodeGlobalPluginsDirectory: tempRoot.appendingPathComponent("unused-opencode", isDirectory: true)
            )
            let ok = RustCoreHooks.prepareHooks(
                for: spec.agent,
                sessionID: UUID(),
                workingDirectory: tempWork,
                supportDirectory: tempSupport,
                paths: paths
            ).succeeded
            let outGlobal = try? String(contentsOf: globalURL, encoding: .utf8)
            let legacyExists = legacyURL.map { FileManager.default.fileExists(atPath: $0.path) } ?? false
            let outLegacy = legacyURL.flatMap { try? String(contentsOf: $0, encoding: .utf8) }
            merges.append(.init(
                name: spec.name,
                agent: spec.agent.rawValue,
                initialGlobalJSON: spec.global,
                initialLegacyProjectJSON: spec.legacyJSON,
                legacyProjectRelativePath: spec.legacyRel,
                expectedConfigureResult: ok,
                expectedGlobalJSON: outGlobal,
                expectedLegacyProjectExists: legacyExists,
                expectedLegacyProjectJSON: outLegacy
            ))
        }

        // Legacy cleanups
        let legacyUUID = "11111111-2222-3333-4444-555555555555"
        let cleanupSpecs: [(String, String, [String: String])] = [
            ("claude-removes-legacy-keeps-env-and-user", "claudeLegacyProject", [
                ".claude/settings.json": """
                {
                  "permissions": {"allow": ["Bash(git status)"]},
                  "hooks": {
                    "Stop": [
                      {"hooks": [{"type": "command", "command": "cat >> '/tmp/hooks/\(legacyUUID).jsonl'"}]},
                      {"hooks": [{"type": "command", "command": "echo user-hook"}]}
                    ],
                    "PreToolUse": [
                      {"hooks": [{"type": "command", "command": "cat >> \\"$FLOTILLA_HOOK_EVENT_FILE\\""}]}
                    ]
                  }
                }
                """
            ]),
            ("claude-removes-empty-hooks-key", "claudeLegacyProject", [
                ".claude/settings.json": """
                {
                  "model": "sonnet",
                  "hooks": {
                    "Stop": [{"hooks": [{"type": "command", "command": "cat >> '/tmp/hooks/\(legacyUUID).jsonl'"}]}]
                  }
                }
                """
            ]),
            ("opencode-removes-legacy-plugins", "openCodeLegacyProject", [
                ".opencode/plugins/flotilla-status.js": "// old",
                ".opencode/plugins/flotilla-status-\(legacyUUID).js": "// older",
                ".opencode/plugins/user-plugin.js": "// keep",
            ]),
        ]

        var cleanups: [ProviderConfigMatrix.LegacyCleanupCase] = []
        for (name, kind, initial) in cleanupSpecs {
            let tempWork = try makeTempDir("flotilla-s0-rec-cleanup")
            defer { try? FileManager.default.removeItem(at: tempWork) }
            for (rel, content) in initial {
                let target = tempWork.appendingPathComponent(rel)
                try FileManager.default.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
                try Data(content.utf8).write(to: target)
            }
            let changed: Bool?
            if kind == "claudeLegacyProject" {
                changed = RustCoreHooks.removeLegacyClaudeHookGroups(in: tempWork)
            } else {
                RustCoreHooks.removeLegacyOpenCodeProjectPlugins(in: tempWork)
                changed = nil
            }
            let remaining = try collectRelativeFiles(under: tempWork)
            cleanups.append(.init(name: name, kind: kind, initialFiles: initial, expectedChanged: changed, expectedRemainingFiles: remaining))
        }

        return ProviderConfigMatrix(
            supportPlaceholder: placeholder,
            launchArguments: launchCases,
            scripts: scripts,
            sharedMerges: merges,
            legacyCleanups: cleanups
        )
    }

    // MARK: - 3. Database Fixtures

    func testDatabaseFixtures() throws {
        let dbDir = Self.fixturesDir.appendingPathComponent("db", isDirectory: true)
        if Self.shouldRecord {
            try generateDatabaseFixtures(in: dbDir)
        }

        // A. pre-v13.sqlite (stopped at v14_sessionStartingMode, before v13_scopeAttributionSessionsToRepository)
        do {
            let workDir = try makeTempDir("flotilla-s0-prev13")
            defer { try? FileManager.default.removeItem(at: workDir) }
            let copyURL = workDir.appendingPathComponent("pre-v13.sqlite")
            try FileManager.default.copyItem(at: dbDir.appendingPathComponent("pre-v13.sqlite"), to: copyURL)

            let rawQueue = try DatabaseQueue(path: copyURL.path)
            let appliedBefore = try rawQueue.read { db in
                try String.fetchAll(db, sql: "SELECT identifier FROM grdb_migrations")
            }
            XCTAssertFalse(appliedBefore.contains("v13_scopeAttributionSessionsToRepository"))
            XCTAssertTrue(appliedBefore.contains("v14_sessionStartingMode"))

            let repo = try GRDBSessionRepository(path: copyURL)
            let (projects, sessions) = try repo.loadAll()
            XCTAssertEqual(projects.map(\.name), ["PreV13Project"])
            XCTAssertEqual(sessions.map(\.title), ["PreV13Session"])
            XCTAssertEqual(sessions.first?.startingMode, .plan)
            XCTAssertEqual(try repo.loadAttributionSessions(repositoryKey: "repo-prev13").count, 1)
            XCTAssertEqual(try repo.loadAttributedCommits(repositoryKey: "repo-prev13").count, 1)
            XCTAssertEqual(try repo.loadAttributedCommitLinks(repositoryKey: "repo-prev13").count, 1)
        }

        // B. v18-populated.sqlite with live WAL
        do {
            let workDir = try makeTempDir("flotilla-s0-v18")
            defer { try? FileManager.default.removeItem(at: workDir) }
            let dbCopy = workDir.appendingPathComponent("v18-populated.sqlite")
            let walCopy = workDir.appendingPathComponent("v18-populated.sqlite-wal")
            try FileManager.default.copyItem(at: dbDir.appendingPathComponent("v18-populated.sqlite"), to: dbCopy)
            try FileManager.default.copyItem(at: dbDir.appendingPathComponent("v18-populated.sqlite-wal"), to: walCopy)

            // Verify the WAL actually carries uncheckpointed commits: without -wal only 1 session exists.
            let noWalDir = try makeTempDir("flotilla-s0-v18-nowal")
            defer { try? FileManager.default.removeItem(at: noWalDir) }
            let noWalDB = noWalDir.appendingPathComponent("v18-populated.sqlite")
            try FileManager.default.copyItem(at: dbDir.appendingPathComponent("v18-populated.sqlite"), to: noWalDB)
            let withoutWalRepo = try GRDBSessionRepository(path: noWalDB)
            XCTAssertEqual(try withoutWalRepo.loadAll().sessions.count, 1, "main file alone should only hold batch 1")

            let repo = try GRDBSessionRepository(path: dbCopy)
            XCTAssertFalse(repo.recoveredFromCorruption)
            let (projects, sessions) = try repo.loadAll()
            XCTAssertEqual(projects.count, 2)
            XCTAssertEqual(sessions.count, 2, "live WAL must supply batch 2 session")
            let s1 = try XCTUnwrap(sessions.first { $0.title == "Full V18 Session" })
            XCTAssertEqual(s1.linkedIssue?.number, 42)
            XCTAssertEqual(s1.pendingHandoff?.sourceAgent, .claudeCode)
            XCTAssertEqual(s1.pendingHandoff?.sourceModel, "sonnet")
            XCTAssertEqual(s1.pendingHandoff?.sourceEffort, .high)
            XCTAssertEqual(try repo.loadKanbanBoards().count, 1)
            XCTAssertEqual(try repo.loadReviewComments(sessionID: s1.id).count, 2)
            XCTAssertEqual(try repo.loadReviewedFiles(sessionID: s1.id).count, 1)
            XCTAssertEqual(try repo.loadAttributionSessions(repositoryKey: "repo-v18").count, 1)
            XCTAssertEqual(try repo.loadAttributedCommits(repositoryKey: "repo-v18").count, 1)
            XCTAssertEqual(try repo.loadAttributedCommitLinks(repositoryKey: "repo-v18").count, 1)
        }

        // C. unknown-migration.sqlite (S2 Rust store refuses unknown migrations without modifying the file)
        do {
            let workDir = try makeTempDir("flotilla-s0-unknown-mig")
            defer { try? FileManager.default.removeItem(at: workDir) }
            let dbCopy = workDir.appendingPathComponent("unknown-migration.sqlite")
            try FileManager.default.copyItem(at: dbDir.appendingPathComponent("unknown-migration.sqlite"), to: dbCopy)

            let beforeData = try Data(contentsOf: dbCopy)
            let rawQueue = try DatabaseQueue(path: dbCopy.path)
            let ids = try rawQueue.read { db in try String.fetchAll(db, sql: "SELECT identifier FROM grdb_migrations") }
            XCTAssertTrue(ids.contains("v99_futureFeature"))

            XCTAssertThrowsError(try GRDBSessionRepository(path: dbCopy)) { err in
                XCTAssertFalse(GRDBSessionRepository.isCorruptionError(err))
            }
            XCTAssertEqual(try Data(contentsOf: dbCopy), beforeData, "Unknown migration must leave the DB untouched")
        }

        // D. permissions-v1.sqlite
        do {
            let workDir = try makeTempDir("flotilla-s0-perms")
            defer { try? FileManager.default.removeItem(at: workDir) }
            let dbCopy = workDir.appendingPathComponent("permissions-v1.sqlite")
            try FileManager.default.copyItem(at: dbDir.appendingPathComponent("permissions-v1.sqlite"), to: dbCopy)

            let store = try PermissionLogStore(path: dbCopy)
            let top = try store.topPatterns(since: Date(timeIntervalSince1970: 1_699_000_000))
            XCTAssertEqual(top.first?.pattern, "git status")
            XCTAssertEqual(top.first?.count, 2)
        }
    }

    private func generateDatabaseFixtures(in dbDir: URL) throws {
        try FileManager.default.createDirectory(at: dbDir, withIntermediateDirectories: true)

        let projectID = UUID(uuidString: "AAAAAAAA-1111-4111-8111-111111111111")!
        let project2ID = UUID(uuidString: "AAAAAAAA-2222-4222-8222-222222222222")!
        let session1ID = UUID(uuidString: "BBBBBBBB-1111-4111-8111-111111111111")!
        let session2ID = UUID(uuidString: "BBBBBBBB-2222-4222-8222-222222222222")!
        let boardID = UUID(uuidString: "CCCCCCCC-1111-4111-8111-111111111111")!
        let colID = UUID(uuidString: "DDDDDDDD-1111-4111-8111-111111111111")!
        let comment1ID = UUID(uuidString: "EEEEEEEE-1111-4111-8111-111111111111")!
        let comment2ID = UUID(uuidString: "EEEEEEEE-2222-4222-8222-222222222222")!
        let commitID = UUID(uuidString: "FFFFFFFF-1111-4111-8111-111111111111")!

        // 1. pre-v13.sqlite (stopped at v14_sessionStartingMode, right before v13)
        do {
            let url = dbDir.appendingPathComponent("pre-v13.sqlite")
            try removeSQLiteFiles(at: url)
            try GRDBSessionRepository.migrateDatabase(at: url, upTo: "v14_sessionStartingMode")
            let queue = try DatabaseQueue(path: url.path)
            try queue.write { db in
                try db.execute(
                    sql: "INSERT INTO project (id, name, rootPath) VALUES (?, ?, ?)",
                    arguments: [projectID.uuidString, "PreV13Project", "/tmp/prev13"]
                )
                try db.execute(
                    sql: """
                    INSERT INTO session (
                        id, title, goal, agent, projectID, workingDirectory, status,
                        terminalScrollback, startingMode, createdAt, lastActiveAt
                    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                    """,
                    arguments: [
                        session1ID.uuidString, "PreV13Session", "Ship feature", "claudeCode",
                        projectID.uuidString, "/tmp/prev13", "working", Data("prev13\n".utf8),
                        "plan", Self.fixedDate, Self.fixedDate
                    ]
                )
                try db.execute(
                    sql: """
                    INSERT INTO attribution_session (sessionID, projectID, repositoryKey, agent, model, title, prompt, createdAt)
                    VALUES (?, ?, 'repo-prev13', 'claudeCode', 'sonnet', 'PreV13Session', 'Ship feature', ?)
                    """,
                    arguments: [session1ID.uuidString, projectID.uuidString, Self.fixedDate]
                )
                try db.execute(
                    sql: """
                    INSERT INTO attributed_commit (id, sessionID, repositoryKey, authorEmail, authorTime, originalSHA, agent, model, recordedAt)
                    VALUES (?, ?, 'repo-prev13', 'dev@example.com', 1700000000, 'abc1234', 'claudeCode', 'sonnet', ?)
                    """,
                    arguments: [commitID.uuidString, session1ID.uuidString, Self.fixedDate]
                )
                try db.execute(
                    sql: "INSERT INTO attributed_commit_link (commitID, sha, source, verifiedAt) VALUES (?, 'abc1234', 'recorded', ?)",
                    arguments: [commitID.uuidString, Self.fixedDate]
                )
            }
        }

        // 2. v18-populated.sqlite + live -wal
        do {
            let tempDir = try makeTempDir("flotilla-s0-gen-v18")
            defer { try? FileManager.default.removeItem(at: tempDir) }
            let tempURL = tempDir.appendingPathComponent("v18.sqlite")

            // Batch 1 (checkpointed into main DB file)
            do {
                let repo = try GRDBSessionRepository(path: tempURL)
                try repo.save(Project(id: projectID, name: "Project One", rootPath: URL(fileURLWithPath: "/tmp/p1"), icon: .symbol(name: "folder"), accentColor: "blue"))
                try repo.save(Project(id: project2ID, name: "Project Two", rootPath: URL(fileURLWithPath: "/tmp/p2"), icon: .custom(data: Data([0x89, 0x50, 0x4E, 0x47])), accentColor: "green"))
                let s1 = Session(
                    id: session1ID,
                    title: "Full V18 Session",
                    goal: "Complete migration",
                    agent: .codexCLI,
                    model: "gpt-5.6",
                    effort: .high,
                    projectID: projectID,
                    workingDirectory: URL(fileURLWithPath: "/tmp/p1-wt"),
                    worktree: WorktreeInfo(
                        branchName: "flotilla/v18-test",
                        worktreePath: URL(fileURLWithPath: "/tmp/p1-wt"),
                        baseCheckoutPath: URL(fileURLWithPath: "/tmp/p1")
                    ),
                    status: .waitingForInput,
                    waitingReason: .permission,
                    statusChangedAt: Self.laterDate,
                    kanbanColumnID: colID,
                    workflowStage: .inProgress,
                    startingMode: .act,
                    agentSessionID: "codex-thread-99",
                    nativeTranscriptPath: URL(fileURLWithPath: "/tmp/rollout.jsonl"),
                    pendingHandoff: PendingHandoff(
                        sourceAgent: .claudeCode,
                        sourceSessionID: "claude-src-1",
                        sourceTranscriptPath: URL(fileURLWithPath: "/tmp/claude-src.jsonl"),
                        sourceModel: "sonnet",
                        sourceEffort: .high,
                        startedAt: Self.fixedDate
                    ),
                    linkedIssue: IssueLink(number: 42, title: "Fix DB", url: URL(string: "https://github.com/acme/flotilla/issues/42")!),
                    terminalScrollback: Data("batch-1-scrollback\n".utf8),
                    createdAt: Self.fixedDate,
                    lastActiveAt: Self.laterDate
                )
                try repo.save(s1)

                let board = KanbanBoard(
                    id: boardID,
                    projectID: projectID,
                    name: "Board",
                    columnMode: .custom,
                    customColumns: [KanbanColumn(id: colID, title: "Doing", order: 0, statusFilter: .working, agentFilter: .codexCLI, workflowStageFilter: .inProgress, color: "orange")],
                    cardOrder: [session1ID.uuidString: 0],
                    updatedAt: Self.fixedDate
                )
                try repo.saveKanbanBoard(board)

                try repo.saveReviewComment(ReviewComment(
                    id: comment1ID,
                    sessionID: session1ID,
                    filePath: "Sources/App.swift",
                    anchor: .line(side: .new, number: 12),
                    body: "Check edge case",
                    createdAt: Self.fixedDate,
                    updatedAt: Self.fixedDate,
                    sentAt: Self.laterDate
                ))
                try repo.saveReviewedFile(ReviewedFile(
                    sessionID: session1ID,
                    scope: .branch,
                    filePath: "Sources/App.swift",
                    diffFingerprint: "fp-123",
                    viewedAt: Self.fixedDate
                ))
                try repo.saveAttributionSession(AttributionSessionSnapshot(
                    sessionID: session1ID,
                    projectID: projectID,
                    repositoryKey: "repo-v18",
                    agent: .codexCLI,
                    model: "gpt-5.6",
                    title: "Full V18 Session",
                    prompt: "Complete migration",
                    combinedPatchID: "patch-1",
                    createdAt: Self.fixedDate
                ))
                try repo.saveAttributedCommits(
                    [AttributedCommit(
                        id: commitID,
                        sessionID: session1ID,
                        repositoryKey: "repo-v18",
                        authorEmail: "dev@example.com",
                        authorTime: 1_700_000_100,
                        patchID: "patch-commit-1",
                        originalSHA: "deadbeef",
                        agent: .codexCLI,
                        model: "gpt-5.6",
                        recordedAt: Self.fixedDate
                    )],
                    links: [AttributedCommitLink(commitID: commitID, sha: "deadbeef", source: .recorded, verifiedAt: Self.fixedDate)]
                )
            }

            // Batch 2 written with autocheckpoint disabled and copied before closing so frames live ONLY in -wal.
            var config = Configuration()
            config.journalMode = .wal
            let queue = try DatabaseQueue(path: tempURL.path, configuration: config)
            try queue.write { db in
                try db.execute(sql: "PRAGMA wal_autocheckpoint = 0")
                try db.execute(
                    sql: """
                    INSERT INTO session (id, title, goal, agent, workingDirectory, status, terminalScrollback, createdAt, lastActiveAt)
                    VALUES (?, 'WAL Only Session', 'Live WAL verification', 'openCode', '/tmp/general', 'readyForReview', ?, ?, ?)
                    """,
                    arguments: [session2ID.uuidString, Data("wal-scrollback\n".utf8), Self.laterDate, Self.laterDate]
                )
                try db.execute(
                    sql: """
                    INSERT INTO review_comment (id, sessionID, filePath, body, createdAt, updatedAt)
                    VALUES (?, ?, 'README.md', 'WAL comment', ?, ?)
                    """,
                    arguments: [comment2ID.uuidString, session1ID.uuidString, Self.laterDate, Self.laterDate]
                )
            }

            let destDB = dbDir.appendingPathComponent("v18-populated.sqlite")
            let destWAL = dbDir.appendingPathComponent("v18-populated.sqlite-wal")
            try removeSQLiteFiles(at: destDB)
            try FileManager.default.copyItem(at: tempURL, to: destDB)
            try FileManager.default.copyItem(at: URL(fileURLWithPath: tempURL.path + "-wal"), to: destWAL)
            _ = queue
        }

        // 3. unknown-migration.sqlite
        do {
            let url = dbDir.appendingPathComponent("unknown-migration.sqlite")
            try removeSQLiteFiles(at: url)
            do {
                let repo = try GRDBSessionRepository(path: url)
                try repo.save(Session(
                    id: session1ID,
                    title: "Newer DB Session",
                    goal: "Goal",
                    agent: .claudeCode,
                    projectID: nil,
                    workingDirectory: URL(fileURLWithPath: "/tmp"),
                    status: .working,
                    createdAt: Self.fixedDate,
                    lastActiveAt: Self.fixedDate
                ))
            }
            do {
                let queue = try DatabaseQueue(path: url.path)
                try queue.write { db in
                    try db.execute(sql: "INSERT INTO grdb_migrations (identifier) VALUES ('v99_futureFeature')")
                }
                try queue.inDatabase { db in
                    try db.execute(sql: "PRAGMA journal_mode = DELETE")
                }
            }
            for suffix in ["-wal", "-shm"] {
                try? FileManager.default.removeItem(atPath: url.path + suffix)
            }
        }

        // 4. permissions-v1.sqlite
        do {
            let url = dbDir.appendingPathComponent("permissions-v1.sqlite")
            try removeSQLiteFiles(at: url)
            let store = try PermissionLogStore(path: url)
            try store.record(sessionID: session1ID.uuidString, agent: "claudeCode", tool: "Bash", pattern: "git status", at: Self.fixedDate)
            try store.record(sessionID: session1ID.uuidString, agent: "claudeCode", tool: "Bash", pattern: "git status", at: Self.laterDate)
            try store.record(sessionID: session2ID.uuidString, agent: "codexCLI", tool: "Edit", pattern: "Sources/App.swift", at: Self.laterDate)
        }
    }

    // MARK: - 4. Settings Fixtures

    func testSettingsFixtures() throws {
        let fixtures = try loadOrRecordSettingsFixtures()

        // Current payload round-trips
        let currentData = Data(fixtures.currentPayloadJSON.utf8)
        let current = try JSONDecoder().decode(AppSettings.self, from: currentData)
        XCTAssertEqual(current.appearance, .dark)
        XCTAssertEqual(current.openCodeSubscription, .zen)
        XCTAssertEqual(current.sessionDefaults.namingSource, .promptDerived)
        XCTAssertEqual(current.git.worktreeOnSessionDelete, .remove)
        XCTAssertEqual(current.git.projectCommitAttribution["proj-1"], .shared)
        XCTAssertEqual(current.workspace.homeWidgets?.count, 1)

        // Pre-version-stamp legacy payload decodes cleanly and stamps version
        let defaults = makeIsolatedDefaults()
        let key = "com.flotilla.appSettings"
        defaults.set(Data(fixtures.preVersionStampPayloadJSON.utf8), forKey: key)
        let store = UserDefaultsSettingsStore(defaults: defaults, defaultWorktreeBaseDirectory: "/tmp/default-wt")
        let legacyLoaded = store.load()
        XCTAssertEqual(legacyLoaded.agentOverrides.paths["claudeCode"], "/opt/homebrew/bin/claude")
        XCTAssertEqual(legacyLoaded.agentOverrides.arguments["codexCLI"], ["--search"])
        XCTAssertEqual(legacyLoaded.sessionDefaults.namingSource, .agentManaged)
        XCTAssertEqual(legacyLoaded.git.defaultCommitAttribution, .off)
        XCTAssertEqual(defaults.integer(forKey: "\(key).schemaVersion"), 1)
    }

    private func loadOrRecordSettingsFixtures() throws -> SettingsFixtures {
        let url = Self.fixturesDir.appendingPathComponent("settings-fixtures.json")
        if Self.shouldRecord {
            let fixtures = try buildSettingsFixtures()
            try writeJSON(fixtures, to: url)
        }
        return try readJSON(SettingsFixtures.self, from: url)
    }

    private func buildSettingsFixtures() throws -> SettingsFixtures {
        let current = AppSettings(
            agentOverrides: AgentOverrides(
                paths: ["claudeCode": "/opt/homebrew/bin/claude"],
                arguments: ["codexCLI": ["--model", "gpt-5"]]
            ),
            openCodeSubscription: .zen,
            worktreeBaseDirectory: "/Users/dev/Library/Application Support/Flotilla/Worktrees",
            appearance: .dark,
            liquidGlassEnabled: true,
            accentColor: "amber",
            workspace: WorkspacePreferences(
                gridColumnCount: 2,
                gridRowCount: 2,
                gridSelectedSessionIDs: ["11111111-1111-4111-8111-111111111111"],
                gridDimEnabled: true,
                gridDimIntensity: 0.55,
                sidebarRailLabels: true,
                sessionGroup: "general",
                homeWidgets: [
                    HomeWidgetEntry(
                        id: UUID(uuidString: "12345678-1234-4123-8123-123456789012")!,
                        kind: "activity",
                        size: "medium",
                        config: HomeWidgetConfig(projectID: "proj-1", timeWindowDays: 14, agent: "claudeCode")
                    )
                ]
            ),
            sessionDefaults: SessionDefaults(
                createWorktreeByDefault: false,
                defaultAgentRawValue: "codexCLI",
                namingSource: .promptDerived,
                enabledAgentRawValues: ["claudeCode", "codexCLI"]
            ),
            terminal: TerminalPreferences(
                fontSize: 15,
                optionActsAsMeta: false,
                scrollSpeed: 1.25,
                gpuRendering: true,
                editorFontSize: 14,
                backgroundOpacity: 0.75
            ),
            notifications: NotificationPreferences(
                delivery: .onlyWhenNotActive,
                waitingForInputEnabled: true,
                finishedEnabled: false,
                ciFailedEnabled: true,
                dockBadgeEnabled: false,
                menuBarExtraEnabled: true
            ),
            git: GitPreferences(
                deleteBranchWithWorktree: false,
                worktreeOnSessionDelete: .remove,
                fetchBeforeCreatingWorktree: true,
                highlightUnseenCommits: false,
                defaultCommitAttribution: .shared,
                projectCommitAttribution: ["proj-1": .shared],
                showCIBeforeSessionCommits: true
            ),
            onboardingVersion: 2
        )

        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let currentJSON = String(decoding: try encoder.encode(current), as: UTF8.self)

        let preVersionStamp = """
        {
          "agentPaths": {
            "claudeCodePath": "/opt/homebrew/bin/claude",
            "codexCLIPath": "",
            "openCodePath": "",
            "antigravityPath": "",
            "cursorAgentPath": ""
          },
          "agentArguments": {
            "claudeCodeArguments": [],
            "codexCLIArguments": ["--search"],
            "openCodeArguments": [],
            "antigravityArguments": [],
            "cursorAgentArguments": []
          },
          "worktreeBaseDirectory": "/tmp/legacy-worktrees",
          "appearance": "dark",
          "git": {
            "stampAgentTrailer": false,
            "worktreeNamingSource": "agentManaged"
          }
        }
        """

        let unknownEnum = """
        {
          "worktreeBaseDirectory": "/Users/dev/custom-worktrees",
          "appearance": "highContrastFromFutureBuild",
          "terminal": { "fontSize": 18 },
          "git": { "deleteBranchWithWorktree": false },
          "futureUnknownFlag": true
        }
        """

        return SettingsFixtures(
            currentPayloadJSON: currentJSON,
            preVersionStampPayloadJSON: preVersionStamp,
            unknownEnumValuePayloadJSON: unknownEnum
        )
    }

    // MARK: - 5. Resume Missing-ID Fixture Check

    func testResumeMissingErrorsFixtureIsRecorded() throws {
        let url = Self.fixturesDir.appendingPathComponent("resume-missing-errors.json")
        let recorded = try readJSON(ResumeMissingErrors.self, from: url)
        let agents = Set(recorded.providers.compactMap { AgentKind(rawValue: $0.agent) })
        XCTAssertEqual(agents, Set(AgentKind.allCases))
    }

    // MARK: - Bug Reproductions (S0)

    /// B12 (fixed in S3): `AppStore.restoreSession` preserves `agentSessionID`
    /// on missing executable, PTY start failure, folder denial, cancellation, and
    /// `conversationAlreadyActive`, clearing it only on explicit missing-conversation exit.
    @MainActor
    func testB12_FailedRestorePreservesAgentSessionIDForNonConflictAndStartupErrors() async throws {
        // 1. Missing executable
        do {
            let repo = try GRDBSessionRepository()
            let session = Session(
                title: "Missing exe",
                goal: "Work",
                agent: .claudeCode,
                projectID: nil,
                workingDirectory: URL(fileURLWithPath: "/tmp"),
                status: .working,
                agentSessionID: "claude-conv-keep-1"
            )
            try repo.save(session)
            let pm = SessionProcessManager(
                locator: AppLayerExecutableLocator(executable: nil, tmuxExecutable: nil),
                processFactory: RecordingProcessFactory(),
                tmuxServerProbe: AppLayerTmuxServerProbe(usable: false),
                hookSupportDirectory: try makeTempDir("flotilla-b12-1")
            )
            let store = AppStore(
                repository: repo,
                gitService: MockGitService(),
                processManager: pm,
                worktreeBaseDirectoryProvider: { URL(fileURLWithPath: "/tmp/wt") }
            )
            await store.restorationTask?.value
            XCTAssertEqual(try repo.loadAll().sessions.first?.agentSessionID, "claude-conv-keep-1")
        }

        // 2. PTY start failure
        do {
            let repo = try GRDBSessionRepository()
            let session = Session(
                title: "PTY fail",
                goal: "Work",
                agent: .codexCLI,
                projectID: nil,
                workingDirectory: URL(fileURLWithPath: "/tmp"),
                status: .working,
                agentSessionID: "codex-thread-keep-2"
            )
            try repo.save(session)
            let factory = RecordingProcessFactory()
            factory.shouldFailToStart = true
            let pm = SessionProcessManager(
                locator: AppLayerExecutableLocator(executable: URL(fileURLWithPath: "/bin/echo"), tmuxExecutable: nil),
                processFactory: factory,
                tmuxServerProbe: AppLayerTmuxServerProbe(usable: false),
                hookSupportDirectory: try makeTempDir("flotilla-b12-2")
            )
            let store = AppStore(
                repository: repo,
                gitService: MockGitService(),
                processManager: pm,
                worktreeBaseDirectoryProvider: { URL(fileURLWithPath: "/tmp/wt") }
            )
            await store.restorationTask?.value
            XCTAssertEqual(try repo.loadAll().sessions.first?.agentSessionID, "codex-thread-keep-2")
        }

        // 3. Antigravity conversationAlreadyActive preserves agentSessionID too
        do {
            let repo = try GRDBSessionRepository()
            let session = Session(
                title: "Agy conflict",
                goal: "Work",
                agent: .antigravity,
                projectID: nil,
                workingDirectory: URL(fileURLWithPath: "/tmp"),
                status: .working,
                agentSessionID: "agy-conv-keep-3"
            )
            try repo.save(session)
            let pm = SessionProcessManager(
                locator: AppLayerExecutableLocator(executable: URL(fileURLWithPath: "/bin/echo"), tmuxExecutable: nil),
                processFactory: RecordingProcessFactory(),
                tmuxServerProbe: AppLayerTmuxServerProbe(usable: false),
                conversationOwnershipChecker: StubConversationOwnershipChecker(isActive: true),
                hookSupportDirectory: try makeTempDir("flotilla-b12-3")
            )
            let store = AppStore(
                repository: repo,
                gitService: MockGitService(),
                processManager: pm,
                worktreeBaseDirectoryProvider: { URL(fileURLWithPath: "/tmp/wt") }
            )
            await store.restorationTask?.value
            XCTAssertEqual(try repo.loadAll().sessions.first?.agentSessionID, "agy-conv-keep-3")
        }
    }

    /// B13 (fixed in S2 store half + S3 capture half): Session `save(_:)` leaves stored
    /// scrollback untouched, while `updateScrollback` persists trimmed buffers unconditionally.
    @MainActor
    func testB13_SavePreservesScrollbackAndUpdateScrollbackAcceptsTrimmedBuffer() throws {
        let repo = try GRDBSessionRepository()
        var session = Session(
            title: "Scrollback B13",
            goal: "Goal",
            agent: .claudeCode,
            projectID: nil,
            workingDirectory: URL(fileURLWithPath: "/tmp"),
            status: .working
        )
        try repo.save(session)

        let savedChunk = Data(repeating: UInt8(ascii: "A"), count: 300 * 1_024)
        try repo.updateScrollback(sessionID: session.id, scrollback: savedChunk)
        XCTAssertEqual(repo.loadScrollback(sessionID: session.id)?.count, 300 * 1_024)

        let trimmed = Data(repeating: UInt8(ascii: "B"), count: 256 * 1_024)
        try repo.updateScrollback(sessionID: session.id, scrollback: trimmed)
        XCTAssertEqual(repo.loadScrollback(sessionID: session.id)?.count, 256 * 1_024)
        XCTAssertEqual(repo.loadScrollback(sessionID: session.id)?.last, UInt8(ascii: "B"))

        // Saving session metadata does not touch or clobber scrollback.
        session.title = "Updated Title"
        session.terminalScrollback = Data()
        try repo.save(session)
        XCTAssertEqual(repo.loadScrollback(sessionID: session.id)?.count, 256 * 1_024)
        XCTAssertEqual(repo.loadScrollback(sessionID: session.id)?.last, UInt8(ascii: "B"))
    }

    /// B16 (fixed in S2): Undecodable session rows load as visible "unreadable"
    /// placeholders keeping their UUID so `reapOrphanTmuxSessions` spares their tmux panes.
    @MainActor
    func testB16_LoadAllEmitsUnreadablePlaceholderAndSparesLiveTmuxPane() async throws {
        let dir = try makeTempDir("flotilla-b16")
        defer { try? FileManager.default.removeItem(at: dir) }
        let dbPath = dir.appendingPathComponent("state.sqlite")
        let hiddenID = UUID()

        do {
            let repo = try GRDBSessionRepository(path: dbPath)
            _ = repo
        }
        try insertUndecodableSessionRow(at: dbPath, id: hiddenID)

        let repo = try GRDBSessionRepository(path: dbPath)
        let loaded = try repo.loadAll().sessions
        XCTAssertEqual(loaded.count, 1)
        let placeholder = try XCTUnwrap(loaded.first)
        XCTAssertEqual(placeholder.id, hiddenID)
        XCTAssertTrue(placeholder.isUnreadable)

        let terminator = MockTmuxSessionTerminator()
        let tmuxName = "flotilla-\(hiddenID.uuidString)"
        terminator.stubbedSessions = [tmuxName]
        let pm = SessionProcessManager(
            locator: AppLayerExecutableLocator(executable: URL(fileURLWithPath: "/bin/echo"), tmuxExecutable: URL(fileURLWithPath: "/usr/bin/tmux")),
            processFactory: RecordingProcessFactory(),
            tmuxTerminator: terminator,
            tmuxServerProbe: AppLayerTmuxServerProbe(usable: true),
            hookSupportDirectory: dir
        )
        let store = AppStore(
            repository: repo,
            gitService: MockGitService(),
            processManager: pm,
            worktreeBaseDirectoryProvider: { dir.appendingPathComponent("wt") }
        )
        await store.restorationTask?.value

        XCTAssertTrue(terminator.killedSessions.isEmpty, "B16: unreadable placeholder keeps ID so reaper spares its live tmux pane")
    }

    /// B17 (fixed in S2): Corruption classification matches only SQLite corruption
    /// codes (`SQLITE_CORRUPT`=11, `SQLITE_NOTADB`=26), never POSIX EAGAIN/ETXTBSY or non-SQLite domains.
    func testB17_CorruptionClassificationMatchesOnlySQLiteCorruptionCodes() throws {
        let posixEAGAIN = NSError(domain: NSPOSIXErrorDomain, code: Int(EAGAIN), userInfo: [NSLocalizedDescriptionKey: "Resource temporarily unavailable"])
        let posixETXTBSY = NSError(domain: NSPOSIXErrorDomain, code: Int(ETXTBSY), userInfo: [NSLocalizedDescriptionKey: "Text file busy"])
        XCTAssertEqual(EAGAIN, 35) // On macOS EAGAIN is 35; Linux EAGAIN is 11.
        let nonSQLite11 = NSError(domain: NSPOSIXErrorDomain, code: 11, userInfo: [NSLocalizedDescriptionKey: "POSIX error 11"])
        let nonSQLite26 = NSError(domain: NSPOSIXErrorDomain, code: 26, userInfo: [NSLocalizedDescriptionKey: "Text file busy"])
        XCTAssertFalse(GRDBSessionRepository.isCorruptionError(nonSQLite11))
        XCTAssertFalse(GRDBSessionRepository.isCorruptionError(nonSQLite26))
        XCTAssertFalse(GRDBSessionRepository.isCorruptionError(posixEAGAIN))
        XCTAssertFalse(GRDBSessionRepository.isCorruptionError(posixETXTBSY))

        let sqlite11 = NSError(domain: "SQLite", code: 11, userInfo: [NSLocalizedDescriptionKey: "database disk image is malformed"])
        let sqlite26 = NSError(domain: "SQLite", code: 26, userInfo: [NSLocalizedDescriptionKey: "file is not a database"])
        XCTAssertTrue(GRDBSessionRepository.isCorruptionError(sqlite11))
        XCTAssertTrue(GRDBSessionRepository.isCorruptionError(sqlite26))

        let dir = try makeTempDir("flotilla-b17")
        defer {
            _ = try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: dir.appendingPathComponent("locked.sqlite").path)
            try? FileManager.default.removeItem(at: dir)
        }
        let lockedDB = dir.appendingPathComponent("locked.sqlite")
        try Data("SQLite format 3\0".utf8).write(to: lockedDB)
        try FileManager.default.setAttributes([.posixPermissions: 0o000], ofItemAtPath: lockedDB.path)
        XCTAssertThrowsError(try GRDBSessionRepository(path: lockedDB)) { err in
            XCTAssertFalse(GRDBSessionRepository.isCorruptionError(err))
        }
    }

    /// B18 (fixed in S2): Unknown enum values fall back per field cleanly, preserve
    /// all valid settings and unknown keys across `save()`, and never overwrite undecodable payloads.
    func testB18_UnknownEnumInSettingsPreservesValidFieldsAndUnknownKeys() throws {
        let fixtures = try loadOrRecordSettingsFixtures()
        let defaults = makeIsolatedDefaults()
        let key = "com.flotilla.appSettings"
        defaults.set(Data(fixtures.unknownEnumValuePayloadJSON.utf8), forKey: key)

        let store = UserDefaultsSettingsStore(defaults: defaults, defaultWorktreeBaseDirectory: "/tmp/default-wt")
        let loaded = store.load()

        XCTAssertEqual(loaded.appearance, .system)
        XCTAssertEqual(loaded.worktreeBaseDirectory, "/Users/dev/custom-worktrees")
        XCTAssertEqual(loaded.terminal.fontSize, 18)
        XCTAssertFalse(loaded.git.deleteBranchWithWorktree)

        store.save(loaded)
        let rawAfterSave = try XCTUnwrap(defaults.data(forKey: key))
        let object = try XCTUnwrap(try JSONSerialization.jsonObject(with: rawAfterSave) as? [String: Any])
        XCTAssertEqual(object["futureUnknownFlag"] as? Bool, true)

        // Undecodable non-JSON payload is preserved and never overwritten by save().
        let badDefaults = makeIsolatedDefaults()
        badDefaults.set(Data("{corrupt settings".utf8), forKey: key)
        let badStore = UserDefaultsSettingsStore(defaults: badDefaults, defaultWorktreeBaseDirectory: "/tmp/default-wt")
        let fallback = badStore.load()
        XCTAssertEqual(fallback.worktreeBaseDirectory, "/tmp/default-wt")
        badStore.save(fallback)
        XCTAssertEqual(badDefaults.data(forKey: key), Data("{corrupt settings".utf8))
    }

    /// B11 (fixed in S1): Reattaching to a live tmux pane preserves side files
    /// (followups/queue/existing JSONL) and starts tailing at the current EOF.
    @MainActor
    func testB11_ReattachToLiveTmuxPanePreservesQueuedPromptsAndTailsFromEnd() async throws {
        let dir = try makeTempDir("flotilla-b11")
        defer { try? FileManager.default.removeItem(at: dir) }

        let sessionID = UUID()
        let eventFile = RustCoreHooks.eventFilePath(for: sessionID, supportDirectory: dir)
        let queueFile = URL(fileURLWithPath: eventFile.path + RustCoreHooks.antigravityQueueSuffix)
        try FileManager.default.createDirectory(at: eventFile.deletingLastPathComponent(), withIntermediateDirectories: true)
        let priorLine = #"{"event":"Stop","payload":{"fullyIdle":true,"terminationReason":"done"}}"# + "\n"
        try Data(priorLine.utf8).write(to: eventFile)
        try Data("queued prompt\n".utf8).write(to: queueFile)

        let terminator = MockTmuxSessionTerminator()
        terminator.stubbedSessions = [TmuxSessionWrapping.sessionName(for: sessionID)]
        let workDir = dir.appendingPathComponent("work", isDirectory: true)
        try FileManager.default.createDirectory(at: workDir, withIntermediateDirectories: true)
        let globalRoot = dir.appendingPathComponent("global", isDirectory: true)
        let manager = SessionProcessManager(
            locator: AppLayerExecutableLocator(
                executable: URL(fileURLWithPath: "/usr/bin/env"),
                tmuxExecutable: URL(fileURLWithPath: "/usr/local/bin/tmux")
            ),
            processFactory: RecordingProcessFactory(),
            tmuxTerminator: terminator,
            tmuxServerProbe: AppLayerTmuxServerProbe(usable: true),
            hookGlobalPaths: RustHookGlobalConfigPaths(
                antigravityGlobalHooksFile: globalRoot.appendingPathComponent("agy/hooks.json"),
                cursorGlobalHooksFile: globalRoot.appendingPathComponent("cursor/hooks.json"),
                openCodeGlobalPluginsDirectory: globalRoot.appendingPathComponent("opencode/plugins", isDirectory: true)
            ),
            hookSupportDirectory: dir
        )

        var recordedStart: RustHookTailStart?
        manager.onHooksPrepared = { (id: UUID, start: RustHookTailStart) in
            if id == sessionID { recordedStart = start }
        }

        let session = Session(
            id: sessionID,
            title: "Reattach",
            goal: "Keep working",
            agent: .antigravity,
            projectID: nil,
            workingDirectory: workDir
        )
        _ = try await manager.start(session: session, deliverGoal: false)

        let start = try XCTUnwrap(recordedStart)
        XCTAssertEqual(start.offset, UInt64(priorLine.utf8.count))
        XCTAssertNotNil(start.fileIdentity)
        XCTAssertEqual(try String(contentsOf: queueFile, encoding: .utf8), "queued prompt\n")
        XCTAssertEqual(try String(contentsOf: eventFile, encoding: .utf8), priorLine)

        let tailer = RustHookTailer(filePath: eventFile, agent: .antigravity, start: start, pollInterval: .milliseconds(20))
        tailer.start()
        defer { tailer.stop() }

        let handle = try FileHandle(forWritingTo: eventFile)
        try handle.seekToEnd()
        try handle.write(contentsOf: Data((#"{"event":"PreToolUse","payload":{"toolCall":{"name":"Edit"}}}"# + "\n").utf8))
        try handle.close()

        let firstObs: (SessionStatus, String)? = await withTaskGroup(of: (SessionStatus, String)?.self) { group in
            group.addTask {
                for await obs in tailer.observationStream {
                    return (obs.status, obs.cause)
                }
                return nil
            }
            group.addTask {
                try? await Task.sleep(for: .seconds(3))
                return nil
            }
            let result = await group.next() ?? nil
            group.cancelAll()
            return result
        }
        let obs = try XCTUnwrap(firstObs)
        XCTAssertEqual(obs.0, .working)
        XCTAssertEqual(obs.1, "hook: PreToolUse tool=Edit | Edit")
    }

    /// B21 (fixed in S1): Claude/Codex/Cursor hook forwarding uses advisory flock
    /// and a full write loop via Python, preventing 200 KB interleaved JSONL corruption.
    func testB21_ConcurrentLargeClaudeHookPayloadsStayValidJSONL() throws {
        let dir = try makeTempDir("flotilla-b21")
        defer { try? FileManager.default.removeItem(at: dir) }
        let eventFile = dir.appendingPathComponent("events.jsonl")

        let args = RustCoreHooks.launchArguments(for: .claudeCode, supportDirectory: dir)
        XCTAssertEqual(args.count, 2)
        let settingsData = Data(args[1].utf8)
        let settings = try XCTUnwrap(try JSONSerialization.jsonObject(with: settingsData) as? [String: Any])
        let hooks = try XCTUnwrap(settings["hooks"] as? [String: Any])
        let postToolGroups = try XCTUnwrap(hooks["PostToolUse"] as? [[String: Any]])
        let hookEntries = try XCTUnwrap(postToolGroups.first?["hooks"] as? [[String: Any]])
        let command = try XCTUnwrap(hookEntries.first?["command"] as? String)

        let largePayload = #"{"hook_event_name":"PostToolUse","tool_name":"Write","tool_input":{"content":""#
            + String(repeating: "A", count: 200_000) + #""}}"#
        let smallPayload = #"{"hook_event_name":"Stop","session_id":"s1"}"#

        for _ in 0..<3 {
            try Data().write(to: eventFile)
            var procs: [Process] = []
            for idx in 0..<10 {
                let p = Process()
                p.executableURL = URL(fileURLWithPath: "/bin/sh")
                p.arguments = ["-c", command]
                var env = ProcessInfo.processInfo.environment
                env[RustCoreHooks.eventFileEnvironmentKey] = eventFile.path
                p.environment = env
                let pipe = Pipe()
                p.standardInput = pipe
                try p.run()
                let data = Data((idx.isMultiple(of: 2) ? largePayload : smallPayload).utf8)
                DispatchQueue.global().async {
                    try? pipe.fileHandleForWriting.write(contentsOf: data)
                    try? pipe.fileHandleForWriting.close()
                }
                procs.append(p)
            }
            for p in procs {
                p.waitUntilExit()
                XCTAssertEqual(p.terminationStatus, 0)
            }

            let text = try String(contentsOf: eventFile, encoding: .utf8)
            let lines = text.split(separator: "\n", omittingEmptySubsequences: true).map(String.init)
            XCTAssertEqual(lines.count, 10)
            let validCount = lines.filter { RustCoreHooks.parseHookLine($0, agent: .claudeCode).status != nil }.count
            XCTAssertEqual(validCount, 10, "B21: every concurrent 200 KB hook payload must stay intact")
        }
    }

    /// B22 (fixed in S1): Antigravity hook wrapper parses stdin via json.loads
    /// and emits compact single-line JSON even for empty or multiline payloads.
    func testB22_AntigravityWrapperProducesValidSingleLineJSONForEmptyAndMultilineStdin() throws {
        let dir = try makeTempDir("flotilla-b22")
        defer { try? FileManager.default.removeItem(at: dir) }
        let tempWork = dir.appendingPathComponent("work", isDirectory: true)
        try FileManager.default.createDirectory(at: tempWork, withIntermediateDirectories: true)
        let paths = RustHookGlobalConfigPaths(
            antigravityGlobalHooksFile: dir.appendingPathComponent("gemini/hooks.json"),
            cursorGlobalHooksFile: dir.appendingPathComponent("cursor/hooks.json"),
            openCodeGlobalPluginsDirectory: dir.appendingPathComponent("opencode/plugins", isDirectory: true)
        )
        XCTAssertTrue(
            RustCoreHooks.prepareHooks(
                for: .antigravity,
                sessionID: UUID(),
                workingDirectory: tempWork,
                supportDirectory: dir,
                paths: paths
            ).succeeded
        )
        let wrapperURL = dir.appendingPathComponent("hooks/flotilla-antigravity.sh")

        func runWrapper(stdin: String, eventFile: URL) throws {
            let p = Process()
            p.executableURL = wrapperURL
            p.arguments = ["PreToolUse"]
            var env = ProcessInfo.processInfo.environment
            env[RustCoreHooks.eventFileEnvironmentKey] = eventFile.path
            p.environment = env
            let pipe = Pipe()
            p.standardInput = pipe
            try p.run()
            try pipe.fileHandleForWriting.write(contentsOf: Data(stdin.utf8))
            try pipe.fileHandleForWriting.close()
            p.waitUntilExit()
            XCTAssertEqual(p.terminationStatus, 0)
        }

        // Empty stdin -> valid single-line JSON with payload:{}
        let emptyOut = dir.appendingPathComponent("empty.jsonl")
        try runWrapper(stdin: "", eventFile: emptyOut)
        let emptyLines = try String(contentsOf: emptyOut, encoding: .utf8)
            .split(separator: "\n", omittingEmptySubsequences: true)
            .map(String.init)
        XCTAssertEqual(emptyLines.count, 1)
        let emptyParsed = RustCoreHooks.parseHookLine(emptyLines[0], agent: .antigravity)
        XCTAssertEqual(emptyParsed.status?.status, .working)
        XCTAssertEqual(emptyParsed.status?.cause, "hook: PreToolUse tool=unknown")

        // Multi-line JSON stdin -> compacted to valid single-line JSON with payload preserved
        let multilineOut = dir.appendingPathComponent("multiline.jsonl")
        try runWrapper(stdin: "{\n  \"toolCall\": {\n    \"name\": \"ask_question\"\n  }\n}", eventFile: multilineOut)
        let multilineLines = try String(contentsOf: multilineOut, encoding: .utf8)
            .split(separator: "\n", omittingEmptySubsequences: true)
            .map(String.init)
        XCTAssertEqual(multilineLines.count, 1)
        let multiParsed = RustCoreHooks.parseHookLine(multilineLines[0], agent: .antigravity)
        XCTAssertEqual(multiParsed.status?.status, .waitingForInput)
        XCTAssertEqual(multiParsed.status?.waitingReason, .question)
        XCTAssertEqual(multiParsed.status?.cause, "hook: PreToolUse ask_question | ask_question")
    }

    /// B12 (fixed in S3): Explicit provider missing-conversation exit errors trigger
    /// retry only when exitCode != 0 and stdout/scrollback matches the fixture.
    func testB12_MissingConversationOutputMatchesProviderFixtureOnlyOnNonZeroExit() throws {
        XCTAssertTrue(
            RustCoreSessionLifecycle.isMissingConversationOutput(
                agent: .claudeCode,
                exitCode: 1,
                screenText: "No conversation found with session ID: 11111111-1111-1111-1111-111111111111"
            )
        )
        XCTAssertTrue(
            RustCoreSessionLifecycle.isMissingConversationOutput(
                agent: .codexCLI,
                exitCode: 1,
                screenText: "No saved session found with ID abc"
            )
        )
        XCTAssertTrue(
            RustCoreSessionLifecycle.isMissingConversationOutput(
                agent: .openCode,
                exitCode: 1,
                screenText: "Session not found: ses_missing"
            )
        )
        XCTAssertFalse(
            RustCoreSessionLifecycle.isMissingConversationOutput(
                agent: .claudeCode,
                exitCode: 0,
                screenText: "No conversation found with session ID: 11111111-1111-1111-1111-111111111111"
            )
        )
        XCTAssertFalse(
            RustCoreSessionLifecycle.isMissingConversationOutput(
                agent: .claudeCode,
                exitCode: 1,
                screenText: "401 Unauthorized"
            )
        )
    }

    /// B19/B20/B23 (fixed in S3): Metadata discovery passes injected `supportDirectory`,
    /// clamps `since` to `max(createdAt, launchStartedAt)`, and stops once `adoptAgentSessionID` runs.
    @MainActor
    func testB19_B20_B23_MetadataDiscoverySupportDirLaunchBoundAndStopOnLiveIdentity() async throws {
        // B20: launchStartedAt later than createdAt wins.
        let created = Date(timeIntervalSince1970: 1_000)
        let launched = Date(timeIntervalSince1970: 5_000)
        XCTAssertEqual(
            RustCoreSessionLifecycle.discoverySince(createdAt: created, launchStartedAt: launched),
            launched
        )
        XCTAssertEqual(
            RustCoreSessionLifecycle.discoverySince(createdAt: launched, launchStartedAt: created),
            launched
        )

        // B19 & B23: injected supportDirectory + stopping poll once live identity is adopted.
        let support = try makeTempDir("flotilla-b19-b23")
        defer { try? FileManager.default.removeItem(at: support) }
        let repo = try GRDBSessionRepository()
        let session = Session(
            title: "Meta",
            goal: "Work",
            agent: .codexCLI,
            projectID: nil,
            workingDirectory: support,
            status: .working
        )
        try repo.save(session)

        let discovered = Box(false)
        let pollCount = Counter()
        let monitor = SessionMetadataMonitor(
            timing: SessionMetadataMonitor.Timing(
                burstDelays: [.milliseconds(15)],
                steadyInterval: .milliseconds(15),
                giveUpAfter: .seconds(5),
                fallbackAfter: .milliseconds(20),
                pollChunk: .milliseconds(10)
            ),
            dependencies: .init(discover: { _ in
                pollCount.increment()
                discovered.value = true
                return nil
            }),
            supportDirectory: support
        )
        let store = AppStore(
            repository: repo,
            gitService: MockGitService(),
            processManager: SessionProcessManager(
                locator: AppLayerExecutableLocator(executable: URL(fileURLWithPath: "/bin/echo")),
                processFactory: RecordingProcessFactory(),
                hookSupportDirectory: support
            ),
            worktreeBaseDirectoryProvider: { support.appendingPathComponent("wt") },
            metadataMonitor: monitor,
            supportDirectory: support
        )
        await store.restorationTask?.value

        store.scheduleTitleSync(forSessionID: session.id)
        try await Task.sleep(for: .milliseconds(45))
        XCTAssertTrue(discovered.value)

        // Adopt identity as if hook SessionStart / Codex AppServer fired -> loop must stop (B23).
        store.adoptAgentSessionID("thread-live-b23", forSessionID: session.id)
        let countAtAdopt = pollCount.value
        try await Task.sleep(for: .milliseconds(75))
        XCTAssertLessThanOrEqual(pollCount.value, countAtAdopt + 1)
        monitor.cancelAll()
    }

    // MARK: - Helpers

    private func insertUndecodableSessionRow(at dbPath: URL, id: UUID) throws {
        let queue = try DatabaseQueue(path: dbPath.path)
        try queue.write { db in
            try db.execute(
                sql: """
                INSERT INTO session (id, title, goal, agent, workingDirectory, status, terminalScrollback, createdAt, lastActiveAt)
                VALUES (?, 'Future Session', 'Keep running', 'claudeCode', '/tmp', 'futureStatusFromNewerBuild', x'', ?, ?)
                """,
                arguments: [id.uuidString, Self.fixedDate, Self.fixedDate]
            )
        }
    }

    private func makeIsolatedDefaults() -> UserDefaults {
        UserDefaults(suiteName: "flotilla-s0-settings-\(UUID().uuidString)")!
    }

    private func makeTempDir(_ prefix: String) throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("\(prefix)-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    private func removeSQLiteFiles(at dbURL: URL) throws {
        for suffix in ["", "-wal", "-shm"] {
            let target = URL(fileURLWithPath: dbURL.path + suffix)
            if FileManager.default.fileExists(atPath: target.path) {
                try FileManager.default.removeItem(at: target)
            }
        }
    }

    private func canonicalSortedJSON(_ raw: String) throws -> String {
        let obj = try JSONSerialization.jsonObject(with: Data(raw.utf8))
        let data = try JSONSerialization.data(withJSONObject: obj, options: [.sortedKeys])
        return String(decoding: data, as: UTF8.self)
    }

    private func collectRelativeFiles(under root: URL) throws -> [String: String] {
        var result: [String: String] = [:]
        guard let enumerator = FileManager.default.enumerator(
            at: root,
            includingPropertiesForKeys: [.isRegularFileKey],
            options: []
        ) else { return result }
        let prefix = root.standardizedFileURL.path + "/"
        for case let url as URL in enumerator {
            let values = try url.resourceValues(forKeys: [.isRegularFileKey])
            guard values.isRegularFile == true else { continue }
            let path = url.standardizedFileURL.path
            let rel = path.hasPrefix(prefix) ? String(path.dropFirst(prefix.count)) : url.lastPathComponent
            result[rel] = try String(contentsOf: url, encoding: .utf8)
        }
        return result
    }

    private func writeJSON<T: Encodable>(_ value: T, to url: URL) throws {
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let data = try encoder.encode(value)
        try data.write(to: url)
    }

    private func readJSON<T: Decodable>(_ type: T.Type, from url: URL) throws -> T {
        let data = try Data(contentsOf: url)
        return try JSONDecoder().decode(type, from: data)
    }
}
