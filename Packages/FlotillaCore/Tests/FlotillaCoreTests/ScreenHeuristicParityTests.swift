import FlotillaCore
import HooksKit
import SessionKit
import XCTest

/// The Rust screen heuristic must read every screen exactly like HooksKit's, or
/// the Mac and Linux apps would show different statuses for the same agent.
final class ScreenHeuristicParityTests: XCTestCase {
    /// Lines agents actually draw, plus the edge cases the heuristic special-cases.
    private static let vocabulary = [
        "esc to interrupt", "Esc to cancel", "ctrl+c to stop", "Do you want to proceed?", "Do you trust the files?",
        "Yes, I trust this folder", "Permission required", "(y/n)", "Allow this command?", "approve?",
        "Plan is ready", "<proposed_plan>", "Would you like to approve this plan", "(1 unanswered)",
        "Waiting for your answer", "❯ 1. Yes", "  2. No", "> 1) Allow once", "3. Cancel", "› 2. Skip",
        "❯ ", "> ", "› ", "│ ❯ ", "┃ > type here", "─────────", "╭──────╮", "╰──────╯", "", "   ",
        "Requesting permission for:", "✻ Pondering… (12s · thought for 3s)", "I thought for a while about it",
        "[agent exited with code 0]", "[Agent exited]", "pane is dead", "Process finished", "⏺ Updated the file.",
        "some transcript text", "Run this command?", "Allow this web fetch?", "Run (y)", "Run always (tab)",
        "Skip (esc or n)", "Ready to build?", "Build (b)", "Revise (p)",
        "Saved to Users/me/.cursor/plans/Name-1a2b.plan.md", "Saved to Users/me/.cursor/", "plans/Name.plan.md",
        "→ Tell the agent what to do instead", "→ Add a follow-up", "\t tabbed line \t", "\u{3000}ideographic\u{3000}",
        "\u{A0}nbsp line", "Interrupted · What should Claude do instead?", "Ⅷ. roman numeral option",
        "ΣΑΣ ΚΑΙ ΣΟΦΟΣ", "İstanbul (Y/N)", "echo 'esc to interrupt' quoted", "...thought for 2s",
    ]

    private static func fixtureScreens() throws -> [String] {
        let root = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("../../FlotillaUnitTests/ProviderFixtures").standardizedFileURL
        let files = FileManager.default.enumerator(at: root, includingPropertiesForKeys: nil)!
            .compactMap { $0 as? URL }.filter { $0.path.contains("/screens/") && $0.pathExtension == "txt" }
        XCTAssertEqual(files.count, 10, "screen fixtures not found at \(root.path)")
        return try files.map { try String(contentsOf: $0, encoding: .utf8) }
    }

    func testScreenHeuristicMatchesHooksKit() throws {
        var screens = try Self.fixtureScreens()
        var rng = SplitMix64(seed: 0xF107_111A)
        for _ in 0..<5_000 {
            let count = Int(rng.next() % 30) + 1
            screens.append((0..<count).map { _ in Self.vocabulary[Int(rng.next() % UInt64(Self.vocabulary.count))] }
                .joined(separator: "\n"))
        }
        let agents: [SessionKit.AgentKind?] = [nil] + SessionKit.AgentKind.allCases
        var mismatches: [String] = []
        var outcomes = Set<String>()
        for screen in screens {
            let swiftDialog = CursorDialog.parse(screen).map(Self.describe)
            let rustDialog = FlotillaCore.parseCursorDialog(screen: screen).map(Self.describe)
            if swiftDialog != rustDialog {
                mismatches.append("CursorDialog\n  swift: \(swiftDialog ?? "nil")\n  rust:  \(rustDialog ?? "nil")\n  screen: \(screen.debugDescription)")
            }
            for agent in agents {
                let swiftObservation = TerminalScreenHeuristic(agent: agent).observation(forScreen: screen)
                outcomes.insert("\(swiftObservation?.status.rawValue ?? "nil")/\(swiftObservation?.waitingReason?.rawValue ?? "-")")
                let swift = swiftObservation.map(Self.describe)
                let rust = FlotillaCore.observeScreen(screen: screen, agent: agent.map(FlotillaCore.AgentKind.init)).map(Self.describe)
                if swift != rust {
                    mismatches.append("agent \(agent?.rawValue ?? "nil")\n  swift: \(swift ?? "nil")\n  rust:  \(rust ?? "nil")\n  screen: \(screen.debugDescription)")
                }
            }
        }
        // Guards the generator: every reachable outcome must be exercised. (Waiting
        // without a reason is unreachable: SessionStatusHeuristic's patterns are all
        // permission markers, which are checked first.)
        XCTAssertEqual(outcomes.count, 6, "outcomes covered: \(outcomes.sorted())")
        XCTAssertTrue(mismatches.isEmpty, "\(mismatches.count) mismatches; first:\n" + mismatches.prefix(3).joined(separator: "\n\n"))
    }

    private static func describe(_ o: SessionStatusObservation) -> String {
        "\(o.status.rawValue)|\(o.waitingReason?.rawValue ?? "-")|\(o.cause ?? "-")|exit=\(o.suggestsAgentExit)|ends=\(o.endsTurn)"
    }

    private static func describe(_ o: ScreenObservation) -> String {
        "\(SessionKit.SessionStatus(o.status).rawValue)|\(o.waitingReason.map { SessionKit.SessionWaitingReason($0).rawValue } ?? "-")|\(o.cause)|exit=\(o.suggestsAgentExit)|ends=\(o.endsTurn)"
    }

    private static func describe(_ d: HooksKit.CursorDialog) -> String {
        switch d {
        case let .approval(question, subject, always): "approval|\(question)|\(subject)|\(always)"
        case let .plan(path): "plan|\(path ?? "-")"
        case .typing: "typing"
        }
    }

    private static func describe(_ d: FlotillaCore.CursorDialog) -> String {
        switch d {
        case let .approval(question, subject, always): "approval|\(question)|\(subject)|\(always)"
        case let .plan(path): "plan|\(path ?? "-")"
        case .typing: "typing"
        }
    }
}

/// Deterministic PRNG so a parity failure reproduces exactly.
struct SplitMix64 {
    private var state: UInt64
    init(seed: UInt64) { state = seed }
    mutating func next() -> UInt64 {
        state &+= 0x9E37_79B9_7F4A_7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
        z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
        return z ^ (z >> 31)
    }
}
