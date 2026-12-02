import XCTest
import SessionKit
import GitKit
import PersistenceKit
@testable import Flotilla

@MainActor
final class AppStoreLifecycleTests: XCTestCase {
    func testAddProjectCreatesAndPersistsANewProject() throws {
        let repository = try GRDBSessionRepository()
        let store = AppStore(
            repository: repository,
            gitService: MockGitService(),
            worktreeBaseDirectoryProvider: { URL(fileURLWithPath: "/tmp/worktrees") }
        )

        store.addProject(at: URL(fileURLWithPath: "/tmp/MyRepo"))

        XCTAssertEqual(store.projects.map(\.name), ["MyRepo"])
        XCTAssertEqual(try repository.loadAll().projects.map(\.name), ["MyRepo"])
    }

    func testAddProjectIsIdempotentForTheSameStandardizedPath() throws {
        let repository = try GRDBSessionRepository()
        let store = AppStore(
            repository: repository,
            gitService: MockGitService(),
            worktreeBaseDirectoryProvider: { URL(fileURLWithPath: "/tmp/worktrees") }
        )

        store.addProject(at: URL(fileURLWithPath: "/tmp/MyRepo"))
        store.addProject(at: URL(fileURLWithPath: "/tmp/MyRepo/"))

        XCTAssertEqual(store.projects.count, 1, "re-adding the same folder must not create a duplicate project")
    }

    func testRemoveProjectDeletesItButKeepsItsSessionsAsStandalone() throws {
        let repository = try GRDBSessionRepository()
        let store = AppStore(
            repository: repository,
            gitService: MockGitService(),
            worktreeBaseDirectoryProvider: { URL(fileURLWithPath: "/tmp/worktrees") }
        )
        store.addProject(at: URL(fileURLWithPath: "/tmp/MyRepo"))
        let project = try XCTUnwrap(store.projects.first)
        let session = Session(
            title: "Fix bug",
            goal: "Work",
            agent: .claudeCode,
            projectID: project.id,
            workingDirectory: URL(fileURLWithPath: "/tmp/MyRepo")
        )
        try repository.save(session)
        store.reload()
        store.selectedProjectID = project.id

        store.removeProject(id: project.id)

        XCTAssertTrue(store.projects.isEmpty)
        XCTAssertNil(store.selectedProjectID)
        XCTAssertEqual(store.sessions.map(\.id), [session.id], "the session must survive as a standalone session")
    }
}
