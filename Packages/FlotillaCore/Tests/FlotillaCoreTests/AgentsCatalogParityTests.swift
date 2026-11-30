@testable import AgentKit
import FlotillaCore
import Foundation
import ProcessKit
import SessionKit
import XCTest

private struct FixedLocator: ExecutableLocating {
    let url: URL?
    func locate(_ name: String) -> URL? { url }
}

private struct FixedRunner: CommandRunning {
    let result: CommandResult
    func run(_ arguments: [String], executable: URL, workingDirectory: URL) async throws -> CommandResult { result }
}

final class AgentsCatalogParityTests: XCTestCase {
    private static let cliFixturesDir: URL = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appendingPathComponent("../../FlotillaUnitTests/AgentFixtures/cli", isDirectory: true)
        .standardizedFileURL

    private func describe(_ o: CoreAgentEffortOption) -> String {
        "\(o.level.rawValue)|\(o.label)|\(o.summary)|\(o.isModelDefault)"
    }

    private func describe(_ o: AgentKit.AgentEffortOption) -> String {
        "\(o.level.rawValue)|\(o.label)|\(o.summary)|\(o.isModelDefault)"
    }

    private func describe(_ p: CoreAgentModelProfile) -> String {
        "\(p.slug)|\(p.displayName ?? "-")|\(p.description ?? "-")|[\(p.effortOptions.map(describe).joined(separator: ","))]"
    }

    private func describe(_ p: AgentKit.AgentModelProfile) -> String {
        "\(p.slug)|\(p.displayName ?? "-")|\(p.description ?? "-")|[\(p.effortOptions.map(describe).joined(separator: ","))]"
    }

    private func describe(_ g: CoreModelFamily) -> String {
        let v = g.variants.sorted { $0.key.rank < $1.key.rank }.map { "\($0.key.rawValue)=\($0.value)" }.joined(separator: ",")
        return "\(g.baseSlug)|\(g.displayName)|[\(v)]|\(g.soleSlug ?? "-")"
    }

    private func describe(_ g: AgentKit.AntigravityModelGroup) -> String {
        let v = g.variants.sorted { $0.key.rank < $1.key.rank }.map { "\($0.key.rawValue)=\($0.value)" }.joined(separator: ",")
        return "\(g.baseSlug)|\(g.displayName)|[\(v)]|\(g.soleSlug ?? "-")"
    }

    func testCapturedCLIFixturesMatchSwiftParsers() async throws {
        // 1. Claude initialize
        let claudeRaw = try String(contentsOf: Self.cliFixturesDir.appendingPathComponent("claude-initialize.jsonl"), encoding: .utf8)
        let swiftClaude = ModelCatalogFetcher.parseClaudeInitializeModels(claudeRaw)?.map(describe)
        let rustClaude = CoreModelCatalog.parseClaudeInitializeModels(claudeRaw)?.map(describe)
        XCTAssertEqual(rustClaude, swiftClaude)

        // 2. Codex debug models
        let codexRaw = try String(contentsOf: Self.cliFixturesDir.appendingPathComponent("codex-debug-models.json"), encoding: .utf8)
        let codexFetcher = ModelCatalogFetcher(
            locator: FixedLocator(url: URL(fileURLWithPath: "/usr/bin/codex")),
            runner: FixedRunner(result: CommandResult(exitCode: 0, stdout: codexRaw, stderr: ""))
        )
        let swiftCodex = await codexFetcher.fetchProfiles(for: .codexCLI).map(describe)
        let rustCodex = CoreModelCatalog.parseCodexModelCatalog(codexRaw)?.map(describe)
        XCTAssertEqual(rustCodex, swiftCodex)

        // 3. OpenCode verbose
        let opencodeRaw = try String(contentsOf: Self.cliFixturesDir.appendingPathComponent("opencode-models-verbose.txt"), encoding: .utf8)
        let swiftOpenCode = ModelCatalogFetcher.parseOpenCodeVerboseModelList(opencodeRaw).map(describe)
        let rustOpenCode = CoreModelCatalog.parseOpenCodeVerboseModelList(opencodeRaw).map(describe)
        XCTAssertEqual(rustOpenCode, swiftOpenCode)

        // 4. Antigravity models + help
        let agyModelsRaw = try String(contentsOf: Self.cliFixturesDir.appendingPathComponent("agy-models.txt"), encoding: .utf8)
        let swiftAgyEntries = ModelCatalogFetcher.parseAntigravityModelEntries(agyModelsRaw).map { ($0.slug, $0.displayName) }
        let rustAgyEntries = CoreModelCatalog.parseAntigravityModelEntries(agyModelsRaw)
        XCTAssertEqual(rustAgyEntries.map(\.slug), swiftAgyEntries.map(\.0))
        XCTAssertEqual(rustAgyEntries.map(\.displayName), swiftAgyEntries.map(\.1))
        XCTAssertEqual(
            CoreModelCatalog.groupAntigravityModels(rustAgyEntries).map(describe),
            ModelCatalog.groupAntigravityModels(swiftAgyEntries).map(describe)
        )

        let agyHelpRaw = try String(contentsOf: Self.cliFixturesDir.appendingPathComponent("agy-help.txt"), encoding: .utf8)
        XCTAssertEqual(
            CoreModelCatalog.parseAntigravityEffortLevels(agyHelpRaw),
            ModelCatalogFetcher.parseAntigravityEffortLevels(agyHelpRaw)
        )

        // 5. Cursor list-models
        let cursorRaw = try String(contentsOf: Self.cliFixturesDir.appendingPathComponent("cursor-list-models.txt"), encoding: .utf8)
        let swiftCursorEntries = ModelCatalogFetcher.parseCursorModelList(cursorRaw)
        let rustCursorEntries = CoreModelCatalog.parseCursorModelList(cursorRaw)
        XCTAssertEqual(rustCursorEntries.map(\.slug), swiftCursorEntries.map(\.slug))
        XCTAssertEqual(rustCursorEntries.map(\.displayName), swiftCursorEntries.map(\.displayName))
        XCTAssertEqual(
            CoreModelCatalog.groupCursorModels(rustCursorEntries).map(describe),
            ModelCatalog.groupCursorModels(swiftCursorEntries).map(describe)
        )
    }

    func testStaticFallbacksAndEffortCatalogMatchSwift() {
        for agent in SessionKit.AgentKind.allCases {
            XCTAssertEqual(CoreModelCatalog.staticFallback(for: agent), ModelCatalog.staticFallback(for: agent), "\(agent)")
            XCTAssertEqual(
                CoreModelCatalog.staticFallbackProfiles(for: agent).map(describe),
                ModelCatalog.staticFallbackProfiles(for: agent).map(describe),
                "\(agent)"
            )
            XCTAssertEqual(CoreEffortCatalog.supportedLevels(for: agent), AgentEffortCatalog.supportedLevels(for: agent), "\(agent)")
            XCTAssertEqual(
                CoreEffortCatalog.staticOptions(for: agent).map(describe),
                AgentEffortCatalog.staticOptions(for: agent).map(describe),
                "\(agent)"
            )
            XCTAssertEqual(CoreAgents.descriptor(for: agent).supportsEffort, agent.supportsEffortSelection, "\(agent)")
            for level in SessionKit.AgentEffort.allCases {
                XCTAssertEqual(CoreEffortCatalog.supports(level, agent: agent), AgentEffortCatalog.supports(level, agent: agent))
                XCTAssertEqual(CoreEffortCatalog.label(for: level, agent: agent), AgentEffortCatalog.label(for: level, agent: agent))
                XCTAssertEqual(CoreEffortCatalog.invocationHint(for: level, agent: agent), AgentEffortCatalog.invocationHint(for: level, agent: agent))
            }
        }

        XCTAssertEqual(
            CoreModelCatalog.staticAntigravityGroups().map(describe),
            ModelCatalog.staticAntigravityGroups().map(describe)
        )
        XCTAssertEqual(
            CoreModelCatalog.staticCursorGroups().map(describe),
            ModelCatalog.staticCursorGroups().map(describe)
        )
    }

    func testSeededRandomModelCatalogInputsMatchSwift() {
        var rng = SplitMix64(seed: 0xA9E7_7501)

        // Seeded Antigravity outputs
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
            let swiftEntries = ModelCatalogFetcher.parseAntigravityModelEntries(text).map { ($0.slug, $0.displayName) }
            let rustEntries = CoreModelCatalog.parseAntigravityModelEntries(text)
            XCTAssertEqual(rustEntries.map(\.slug), swiftEntries.map(\.0))
            XCTAssertEqual(rustEntries.map(\.displayName), swiftEntries.map(\.1))
            XCTAssertEqual(
                CoreModelCatalog.groupAntigravityModels(rustEntries).map(describe),
                ModelCatalog.groupAntigravityModels(swiftEntries).map(describe)
            )
        }

        // Seeded Cursor outputs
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
            let swiftEntries = ModelCatalogFetcher.parseCursorModelList(text)
            let rustEntries = CoreModelCatalog.parseCursorModelList(text)
            XCTAssertEqual(rustEntries.map(\.slug), swiftEntries.map(\.slug))
            XCTAssertEqual(rustEntries.map(\.displayName), swiftEntries.map(\.displayName))
            let swiftGroups = ModelCatalog.groupCursorModels(swiftEntries)
            let rustGroups = CoreModelCatalog.groupCursorModels(rustEntries)
            XCTAssertEqual(rustGroups.map(describe), swiftGroups.map(describe))
            for (rg, sg) in zip(rustGroups, swiftGroups) {
                for eff in [nil] + SessionKit.AgentEffort.allCases.map(Optional.some) {
                    XCTAssertEqual(rg.resolvedSlug(for: eff), sg.resolvedSlug(for: eff))
                }
            }
        }

        // Seeded effort clamping and options
        for agent in SessionKit.AgentKind.allCases {
            let swiftProfiles = ModelCatalog.staticFallbackProfiles(for: agent)
            let rustProfiles = CoreModelCatalog.staticFallbackProfiles(for: agent)
            let candidateModels: [String?] = [nil, "", "unknown-model"] + swiftProfiles.map(\.slug)
            for model in candidateModels {
                let swiftOpts = AgentEffortCatalog.options(for: agent, model: model, profiles: swiftProfiles)
                let rustOpts = CoreEffortCatalog.options(for: agent, model: model, profiles: rustProfiles)
                XCTAssertEqual(rustOpts.map(describe), swiftOpts.map(describe))
                for eff in SessionKit.AgentEffort.allCases {
                    XCTAssertEqual(
                        CoreEffortCatalog.clamp(eff, to: rustOpts),
                        AgentEffortCatalog.clamp(eff, to: swiftOpts)
                    )
                }
            }
        }
    }
}
