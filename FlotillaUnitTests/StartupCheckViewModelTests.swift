import XCTest
import SessionKit
import ProcessKit
import GitKit
import PersistenceKit
import SettingsKit
import TerminalKit
import HooksKit
@testable import Flotilla

@MainActor
final class StartupCheckViewModelTests: XCTestCase {
    func testMissingOpenCodeIsDetectedButExcludedFromWarningItems() {
        let viewModel = StartupCheckViewModel(
            locator: SelectiveExecutableLocator(
                availableNames: ["git", "tmux", "gh", "claude", "codex", "agy", "agent", "pi"]
            )
        )

        XCTAssertEqual(viewModel.missingAgents, [.openCode])
        XCTAssertTrue(viewModel.warningItems(chosenAgents: nil).isEmpty)
    }

    func testOtherMissingAgentStillAppearsInWarningItems() {
        let viewModel = StartupCheckViewModel(
            locator: SelectiveExecutableLocator(
                availableNames: ["git", "tmux", "gh", "claude", "opencode", "agy", "agent", "pi"]
            )
        )

        XCTAssertEqual(viewModel.missingAgents, [.codexCLI])
        XCTAssertEqual(viewModel.warningItems(chosenAgents: nil), [AgentKind.codexCLI.displayName])
    }
    func testWarningsOnlyExpectAgentsTheUserSelected() {
        let viewModel = StartupCheckViewModel(locator: SelectiveExecutableLocator(
            availableNames: ["git", "tmux", "gh", "claude"]
        ))
        XCTAssertTrue(viewModel.warningItems(chosenAgents: [.claudeCode]).isEmpty)
        XCTAssertEqual(viewModel.warningItems(chosenAgents: [.openCode]), [AgentKind.openCode.displayName])
    }

}
