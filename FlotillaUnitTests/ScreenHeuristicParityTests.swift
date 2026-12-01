import FlotillaCore
import SessionKit
import XCTest

/// Exercises the Rust screen classifier and Cursor dialog parser across all 10
/// provider screen fixtures and 5,000 seeded screens.
final class ScreenHeuristicParityTests: XCTestCase {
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
            .deletingLastPathComponent()
            .appendingPathComponent("ProviderFixtures", isDirectory: true)
        let files = FileManager.default.enumerator(at: root, includingPropertiesForKeys: nil)!
            .compactMap { $0 as? URL }.filter { $0.path.contains("/screens/") && $0.pathExtension == "txt" }
        XCTAssertEqual(files.count, 10, "screen fixtures not found at \(root.path)")
        return try files.map { try String(contentsOf: $0, encoding: .utf8) }
    }

    func testScreenHeuristicCoversAllReachableOutcomes() throws {
        var screens = try Self.fixtureScreens()
        var rng = SplitMix64(seed: 0xF107_111A)
        for _ in 0..<5_000 {
            let count = Int(rng.next() % 30) + 1
            screens.append((0..<count).map { _ in Self.vocabulary[Int(rng.next() % UInt64(Self.vocabulary.count))] }
                .joined(separator: "\n"))
        }
        let agents: [SessionKit.AgentKind?] = [nil] + SessionKit.AgentKind.allCases
        var outcomes = Set<String>()
        var dialogKinds = Set<String>()
        for screen in screens {
            if let dialog = CoreCursorDialog.parse(screen) {
                switch dialog {
                case .approval: dialogKinds.insert("approval")
                case .plan: dialogKinds.insert("plan")
                case .typing: dialogKinds.insert("typing")
                }
            }
            for agent in agents {
                let observation = CoreHooks.observeScreen(screen, agent: agent)
                outcomes.insert("\(observation?.status.rawValue ?? "nil")/\(observation?.waitingReason?.rawValue ?? "-")")
            }
        }
        XCTAssertEqual(outcomes.count, 6, "outcomes covered: \(outcomes.sorted())")
        XCTAssertEqual(dialogKinds, ["approval", "plan", "typing"])
    }
}

/// Deterministic PRNG so the screen sweep reproduces exactly.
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
