import XCTest

@MainActor
final class GitSidebarUITests: XCTestCase {
    private func element(_ app: XCUIApplication, _ id: AXID) -> XCUIElement {
        element(app, id.rawValue)
    }

    private func element(_ app: XCUIApplication, _ identifier: String) -> XCUIElement {
        app.descendants(matching: .any)[identifier].firstMatch
    }

    func testSidebarOpensAndSwitchesAcrossAllThreeViews() {
        let app = XCUIApplication()
        app.launchArguments.append(contentsOf: ["-ApplePersistenceIgnoreState", "YES"])
        app.launchEnvironment["UI_TESTING"] = "1"
        app.launch()

        let session = element(app, AXID.sessionRow("Refactor sidebar"))
        XCTAssertTrue(session.existsOrWait(timeout: 5))
        session.click()

        let toggle = element(app, .sessionBarGitSidebarToggle)
        XCTAssertTrue(toggle.existsOrWait(timeout: 3))
        toggle.click()

        XCTAssertTrue(element(app, .gitSidebar).existsOrWait(timeout: 5))
        XCTAssertTrue(element(app, .gitSidebarChangesMode).existsOrWait(timeout: 3))

        element(app, AXID.gitSidebarTab("Branches")).click()
        XCTAssertTrue(element(app, .gitSidebarBranchesNew).existsOrWait(timeout: 3))

        element(app, AXID.gitSidebarTab("Log")).click()
        XCTAssertTrue(element(app, .gitSidebarLogBranch).existsOrWait(timeout: 3))
        XCTAssertTrue(element(app, .gitSidebarLogList).existsOrWait(timeout: 5))
    }
}
