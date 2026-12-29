import FlotillaCore
import Foundation
import SessionKit
import XCTest

final class AgentsLaunchParityTests: XCTestCase {
    private static let fixturesDir: URL = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appendingPathComponent("../../FlotillaUnitTests/AgentFixtures", isDirectory: true)
        .standardizedFileURL

    private struct LaunchPlanMatrixEntry: Decodable {
        struct Input: Decodable {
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
        struct Output: Decodable {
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

    private struct ProcessManagerMatrixEntry: Decodable {
        struct Input: Decodable {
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
            let hookArguments: [String]
            let hostName: String
            let hostBundleIdentifier: String
        }
        struct Output: Decodable {
            let arguments: [String]
            let initialInputUTF8: String?
        }
        let input: Input
        let output: Output
    }

    func testBridgeMatchesLaunchPlanMatrix() throws {
        let data = try Data(contentsOf: Self.fixturesDir.appendingPathComponent("launch-plan-matrix.json"))
        let entries = try JSONDecoder().decode([LaunchPlanMatrixEntry].self, from: data)
        XCTAssertFalse(entries.isEmpty)

        for (index, entry) in entries.enumerated() {
            let agent = try XCTUnwrap(SessionKit.AgentKind(rawValue: entry.input.agent))
            let mode = try XCTUnwrap(SessionKit.SessionMode(rawValue: entry.input.mode))
            let effort = entry.input.effort.flatMap(SessionKit.AgentEffort.init(rawValue:))
            let resumeIntent: CoreResumeIntent
            switch entry.input.resumeKind {
            case "none": resumeIntent = .none
            case "freshWithAssignedIdentity": resumeIntent = .freshWithAssignedIdentity(entry.input.resumeID!)
            case "resume": resumeIntent = .resume(entry.input.resumeID!)
            default:
                XCTFail("Unknown resumeKind \(entry.input.resumeKind)")
                return
            }

            let plan = CoreAgents.launchPlan(
                agent: agent,
                goal: entry.input.goal,
                model: entry.input.model,
                effort: effort,
                mode: mode,
                resumeIntent: resumeIntent,
                extraArguments: entry.input.extraArguments,
                configuredPath: entry.input.configuredPath,
                baseEnvironment: entry.input.baseEnvironment
            )

            XCTAssertEqual(plan.binaryName, entry.output.binaryName, "case \(index)")
            XCTAssertEqual(plan.configuredPath, entry.output.configuredPath, "case \(index)")
            XCTAssertEqual(plan.arguments, entry.output.arguments, "case \(index)")
            XCTAssertEqual(plan.environment["TERM"], entry.output.term, "case \(index)")
            XCTAssertEqual(plan.environment["COLORTERM"], entry.output.colorterm, "case \(index)")
            XCTAssertEqual(plan.environment["LANG"], entry.output.lang, "case \(index)")
            let path = plan.environment["PATH"] ?? ""
            XCTAssertEqual(
                path.contains("/opt/homebrew/bin") && path.contains("/.local/bin"),
                entry.output.pathIncludesAugmentedBins,
                "case \(index)"
            )
            XCTAssertEqual(
                plan.initialInput.flatMap { String(data: $0, encoding: .utf8) },
                entry.output.initialInputUTF8,
                "case \(index)"
            )
        }
    }

    func testBridgeMatchesProcessManagerMatrix() throws {
        let data = try Data(contentsOf: Self.fixturesDir.appendingPathComponent("process-manager-matrix.json"))
        let entries = try JSONDecoder().decode([ProcessManagerMatrixEntry].self, from: data)
        XCTAssertFalse(entries.isEmpty)

        for (index, entry) in entries.enumerated() {
            let agent = try XCTUnwrap(SessionKit.AgentKind(rawValue: entry.input.agent))
            let descriptor = CoreAgents.descriptor(for: agent)
            let resumeIntent: CoreResumeIntent
            if let nativeID = entry.input.agentSessionID, !nativeID.isEmpty {
                resumeIntent = .resume(nativeID)
            } else if descriptor.resumeKind == .assignable {
                resumeIntent = .freshWithAssignedIdentity(entry.input.sessionID)
            } else {
                resumeIntent = .none
            }
            let isResuming: Bool = if case .resume = resumeIntent { true } else { false }
            let deliver = isResuming ? false : entry.input.deliverGoal
            let effectiveGoal: String? = if deliver {
                if let prefix = entry.input.selfReportInstructions, !prefix.isEmpty {
                    prefix + entry.input.goal
                } else {
                    entry.input.goal
                }
            } else {
                nil
            }

            let plan = CoreAgents.launchPlan(
                agent: agent,
                goal: effectiveGoal,
                model: entry.input.model,
                effort: entry.input.effort.flatMap(SessionKit.AgentEffort.init(rawValue:)),
                mode: try XCTUnwrap(SessionKit.SessionMode(rawValue: entry.input.mode)),
                resumeIntent: resumeIntent,
                baseEnvironment: ["PATH": "/usr/bin:/bin"],
                hookArguments: entry.input.hookArguments,
                sessionTitle: entry.input.title,
                hostName: entry.input.hostName,
                hostBundleIdentifier: entry.input.hostBundleIdentifier
            )

            XCTAssertEqual(plan.arguments, entry.output.arguments, "pm case \(index)")
            XCTAssertEqual(
                plan.initialInput.flatMap { String(data: $0, encoding: .utf8) },
                entry.output.initialInputUTF8,
                "pm case \(index)"
            )
        }
    }

    /// The phone has no Rust core, so SessionKit mirrors these answers.
    func testSessionKitMirrorsTheCoresAgents() throws {
        XCTAssertEqual(SessionKit.AgentKind.allCases.count, 6)
        for agent in SessionKit.AgentKind.allCases {
            XCTAssertEqual(agent.supportsPlanMode, FlotillaCore.agentSupportsPlanMode(agent: agent.ffi), "\(agent)")
            XCTAssertEqual(agent.supportsEffortSelection, CoreAgents.descriptor(for: agent).supportsEffort, "\(agent)")
            XCTAssertEqual(agent.displayName, CoreAgents.descriptor(for: agent).displayName)
        }
    }

    func testPiSurvivesTheStoreRoundTrip() throws {
        let session = Session(
            title: "t", goal: "g", agent: .pi, model: "p/vendor/m", effort: .off,
            projectID: nil, workingDirectory: URL(fileURLWithPath: "/tmp")
        )
        let restored = try XCTUnwrap(CoreStoreBridge.toDomain(CoreStoreBridge.toRecord(session)))
        XCTAssertEqual(restored.agent, .pi)
        XCTAssertEqual(restored.effort, .off)
    }

    /// Opt-in smoke test (`FLOTILLA_LIVE_HELP_SMOKE=1`): verifies every CLI flag
    /// emitted by our descriptors appears in the installed CLI's `--help`.
    func testEmittedFlagsAppearInInstalledCLIHelp() throws {
        try XCTSkipUnless(
            ProcessInfo.processInfo.environment["FLOTILLA_LIVE_HELP_SMOKE"] == "1",
            "Opt-in live CLI --help smoke test (set FLOTILLA_LIVE_HELP_SMOKE=1)"
        )

        let path = CoreAgents.augmentedPATH(ProcessInfo.processInfo.environment["PATH"] ?? "")
        let dirs = path.split(separator: ":").map(String.init)
        func locate(_ binary: String) -> String? {
            for dir in dirs {
                let candidate = "\(dir)/\(binary)"
                if FileManager.default.isExecutableFile(atPath: candidate) { return candidate }
            }
            return nil
        }

        let expectedFlags: [(SessionKit.AgentKind, [String])] = [
            (.claudeCode, ["--model", "--effort", "--permission-mode", "--session-id", "--resume", "--name", "--append-system-prompt"]),
            (.codexCLI, ["--model", "--config", "resume"]),
            (.openCode, ["--model", "--agent", "--prompt", "--session"]),
            (.antigravity, ["--model", "--mode", "--prompt-interactive", "--conversation"]),
            (.cursorAgent, ["--model", "--plan", "--trust", "--resume"]),
            (.pi, ["--model", "--thinking", "--session-id", "--session", "--extension", "--append-system-prompt"]),
        ]

        for (agent, flags) in expectedFlags {
            let desc = CoreAgents.descriptor(for: agent)
            guard let exe = locate(desc.binaryName) else {
                continue
            }
            let proc = Process()
            proc.executableURL = URL(fileURLWithPath: exe)
            proc.arguments = ["--help"]
            let pipe = Pipe()
            proc.standardOutput = pipe
            proc.standardError = pipe
            try proc.run()
            proc.waitUntilExit()
            let output = String(data: pipe.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""
            for flag in flags {
                XCTAssertTrue(output.contains(flag), "\(desc.binaryName) --help missing flag \(flag)")
            }
        }
    }
}
