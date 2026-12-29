import FlotillaCore
import Foundation
import SessionKit
import XCTest

private final class FixedCoreRunner: CoreAgentCommandRunner, @unchecked Sendable {
    let executablePath: String?
    let result: CoreAgentCommandResult?

    init(executablePath: String?, result: CoreAgentCommandResult?) {
        self.executablePath = executablePath
        self.result = result
    }

    func locate(binary: String) -> String? { executablePath }

    func run(executable: String, arguments: [String], input: Data?, timeoutMilliseconds: UInt64) -> CoreAgentCommandResult? {
        result
    }
}

final class AgentsCatalogParityTests: XCTestCase {
    private static let cliFixturesDir: URL = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appendingPathComponent("../../FlotillaUnitTests/AgentFixtures/cli", isDirectory: true)
        .standardizedFileURL

    func testCapturedCLIFixturesParseAndFetchThroughBridge() throws {
        // 1. Claude initialize
        let claudeRaw = try String(contentsOf: Self.cliFixturesDir.appendingPathComponent("claude-initialize.jsonl"), encoding: .utf8)
        let claudeProfiles = try XCTUnwrap(CoreModelCatalog.parseClaudeInitializeModels(claudeRaw))
        XCTAssertTrue(claudeProfiles.contains(where: { $0.slug == "sonnet" }))

        // 2. Codex debug models via CoreAgentCommandRunner bridge
        let codexRaw = try String(contentsOf: Self.cliFixturesDir.appendingPathComponent("codex-debug-models.json"), encoding: .utf8)
        let codexProfiles = CoreModelCatalog.fetchProfiles(
            for: .codexCLI,
            runner: FixedCoreRunner(
                executablePath: "/usr/bin/codex",
                result: CoreAgentCommandResult(exitCode: 0, stdout: codexRaw, stderr: "")
            )
        )
        XCTAssertEqual(codexProfiles, CoreModelCatalog.parseCodexModelCatalog(codexRaw))
        XCTAssertFalse(codexProfiles.isEmpty)

        // 3. OpenCode verbose
        let opencodeRaw = try String(contentsOf: Self.cliFixturesDir.appendingPathComponent("opencode-models-verbose.txt"), encoding: .utf8)
        let opencodeProfiles = CoreModelCatalog.parseOpenCodeVerboseModelList(opencodeRaw)
        XCTAssertFalse(opencodeProfiles.isEmpty)

        // 4. Antigravity models + help
        let agyModelsRaw = try String(contentsOf: Self.cliFixturesDir.appendingPathComponent("agy-models.txt"), encoding: .utf8)
        let agyEntries = CoreModelCatalog.parseAntigravityModelEntries(agyModelsRaw)
        XCTAssertFalse(agyEntries.isEmpty)
        XCTAssertFalse(CoreModelCatalog.groupAntigravityModels(agyEntries).isEmpty)

        let agyHelpRaw = try String(contentsOf: Self.cliFixturesDir.appendingPathComponent("agy-help.txt"), encoding: .utf8)
        XCTAssertEqual(
            CoreModelCatalog.parseAntigravityEffortLevels(agyHelpRaw),
            [.low, .medium, .high, .xhigh, .max]
        )

        // 5. Cursor list-models
        let cursorRaw = try String(contentsOf: Self.cliFixturesDir.appendingPathComponent("cursor-list-models.txt"), encoding: .utf8)
        let cursorEntries = CoreModelCatalog.parseCursorModelList(cursorRaw)
        XCTAssertFalse(cursorEntries.isEmpty)
        XCTAssertFalse(CoreModelCatalog.groupCursorModels(cursorEntries).isEmpty)
    }

    func testStaticFallbacksAndEffortInvariantsAcrossAllAgents() {
        for agent in SessionKit.AgentKind.allCases {
            let fallback = CoreModelCatalog.staticFallback(for: agent)
            let profiles = CoreModelCatalog.staticFallbackProfiles(for: agent)
            // Pi's models depend on the user's own providers; nothing is guessed.
            XCTAssertEqual(fallback.isEmpty, agent == .pi, "\(agent)")
            XCTAssertEqual(profiles.isEmpty, agent == .pi, "\(agent)")
            let families = CoreModelCatalog.staticFamilies(for: agent)
            if families.isEmpty {
                XCTAssertEqual(profiles.map(\.slug), fallback, "\(agent)")
            } else {
                XCTAssertFalse(families.isEmpty, "\(agent)")
                XCTAssertEqual(Set(profiles.map(\.slug)).count, profiles.count, "\(agent)")
            }

            let descriptor = CoreAgents.descriptor(for: agent)
            XCTAssertEqual(CoreEffortCatalog.supportedLevels(for: agent), descriptor.effortLevels, "\(agent)")
            let staticOptions = CoreEffortCatalog.staticOptions(for: agent)
            XCTAssertEqual(staticOptions.map(\.level), descriptor.effortLevels, "\(agent)")

            let candidateModels: [String?] = [nil, "", "unknown-model"] + profiles.map(\.slug)
            for model in candidateModels {
                let opts = CoreEffortCatalog.options(for: agent, model: model, profiles: profiles)
                for eff in SessionKit.AgentEffort.allCases {
                    if let clamped = CoreEffortCatalog.clamp(eff, to: opts) {
                        XCTAssertTrue(opts.contains(where: { $0.level == clamped }), "\(agent) \(eff)")
                    }
                }
            }
        }

        XCTAssertFalse(CoreModelCatalog.staticAntigravityGroups().isEmpty)
        XCTAssertFalse(CoreModelCatalog.staticCursorGroups().isEmpty)
    }

    func testSeededCatalogInputsMaintainGroupingAndSlugInvariants() {
        var rng = SplitMix64(seed: 0xA9E7_7501)

        let agyLines = [
            "", "Usage: agy models", "Available models:", "Name  Display", "---", "# comment", "agy models",
            "gemini-3.7-flash-high   Gemini 3.7 Flash (High)",
            "gemini-3.7-flash-medium Gemini 3.7 Flash (medium)",
            "gemini-3.7-flash-low    Gemini 3.7 Flash (LOW)",
            "claude-sonnet-4-6       Claude Sonnet 4.6 (Thinking)",
            "custom-fixed            Custom Fixed (high)",
            "bare-slug",
            "--invalid-flag",
        ]
        for _ in 0..<200 {
            let count = Int(rng.next() % 10) + 1
            let text = (0..<count).map { _ in agyLines[Int(rng.next() % UInt64(agyLines.count))] }.joined(separator: "\n")
            let entries = CoreModelCatalog.parseAntigravityModelEntries(text)
            XCTAssertTrue(entries.allSatisfy { !$0.slug.hasPrefix("-") })
            let groups = CoreModelCatalog.groupAntigravityModels(entries)
            for group in groups {
                XCTAssertTrue(group.soleSlug != nil || !group.variants.isEmpty)
                for eff in [nil] + SessionKit.AgentEffort.allCases.map(Optional.some) {
                    if let resolved = group.resolvedSlug(for: eff) {
                        XCTAssertTrue(group.soleSlug == resolved || group.variants.values.contains(resolved))
                    }
                }
            }
        }

        let cursorLines = [
            "", "Available models", "Usage: agent", "---",
            "auto - Auto (default)",
            "grok-4.7-high - Grok 4.7  High",
            "grok-4.7-high-fast - Grok 4.7  High Fast",
            "grok-4.7-medium - Grok 4.7  Medium",
            "gpt-5.3-codex-low - Codex 5.3 Low",
            "gpt-5.3-codex - Codex 5.3",
            "gpt-5.5-none - GPT-5.5 1M None",
            "gpt-5.5-extra-high - GPT-5.5 1M Extra High",
            "claude-opus-5-thinking-high - Claude Opus 5 1M Thinking",
            "bare-cursor-slug",
            "bad line with spaces",
        ]
        for _ in 0..<200 {
            let count = Int(rng.next() % 12) + 1
            let text = (0..<count).map { _ in cursorLines[Int(rng.next() % UInt64(cursorLines.count))] }.joined(separator: "\n")
            let entries = CoreModelCatalog.parseCursorModelList(text)
            let groups = CoreModelCatalog.groupCursorModels(entries)
            for group in groups {
                XCTAssertTrue(group.soleSlug != nil || !group.variants.isEmpty)
                for eff in [nil] + SessionKit.AgentEffort.allCases.map(Optional.some) {
                    if let resolved = group.resolvedSlug(for: eff) {
                        XCTAssertTrue(group.soleSlug == resolved || group.variants.values.contains(resolved))
                    }
                }
            }
        }
    }
}
