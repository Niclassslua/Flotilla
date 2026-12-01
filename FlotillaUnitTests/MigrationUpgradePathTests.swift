import XCTest
import GRDB
import SessionKit
@testable import PersistenceKit

/// Migrating a *fresh* database proves only that the final schema is reachable
/// from nothing. These tests step a database part of the way through the Rust
/// `CoreSessionStore` migrations and then forward.
final class MigrationUpgradePathTests: XCTestCase {
    private func makeTempDB(_ name: String) -> (dir: URL, path: URL) {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flotilla-mig-\(name)-\(UUID().uuidString)", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return (dir, dir.appendingPathComponent("state.sqlite"))
    }

    func testAttributionUpgradePreservesPromptCommitsAndLinks() throws {
        let (dir, dbPath) = makeTempDB("attr")
        defer { try? FileManager.default.removeItem(at: dir) }

        try GRDBSessionRepository.migrateDatabase(at: dbPath, upTo: "v12_addCommitAttribution")
        let queue = try DatabaseQueue(path: dbPath.path)
        try queue.write { db in
            try db.execute(sql: """
                INSERT INTO attribution_session
                (sessionID, repositoryKey, agent, title, prompt, createdAt)
                VALUES ('session', 'repo-a', 'claudeCode', 'Title', 'Original prompt', '2026-09-11');
                INSERT INTO attributed_commit
                (id, sessionID, repositoryKey, authorEmail, authorTime, originalSHA, agent, recordedAt)
                VALUES ('commit', 'session', 'repo-a', 'a@example.com', 1, 'sha', 'claudeCode', '2026-09-11');
                INSERT INTO attributed_commit_link VALUES ('commit', 'sha', 'recorded', '2026-09-11');
                """)
        }

        try GRDBSessionRepository.migrateDatabase(at: dbPath)
        try queue.write { db in
            XCTAssertEqual(try String.fetchOne(db, sql: "SELECT prompt FROM attribution_session"), "Original prompt")
            XCTAssertEqual(try Int.fetchOne(db, sql: "SELECT COUNT(*) FROM attributed_commit"), 1)
            XCTAssertEqual(try Int.fetchOne(db, sql: "SELECT COUNT(*) FROM attributed_commit_link"), 1)
            try db.execute(sql: """
                INSERT INTO attribution_session
                (sessionID, repositoryKey, agent, title, prompt, createdAt)
                VALUES ('session', 'repo-b', 'claudeCode', 'Other', 'Other prompt', '2026-09-11')
                """)
            XCTAssertEqual(try Int.fetchOne(db, sql: "SELECT COUNT(*) FROM attribution_session"), 2)
        }
    }

    private func columns(of table: String, in db: Database) throws -> Set<String> {
        Set(try db.columns(in: table).map(\.name))
    }

    func testFullyMigratedSchemaCarriesEveryHandoffColumn() throws {
        let (dir, dbPath) = makeTempDB("handoff-cols")
        defer { try? FileManager.default.removeItem(at: dir) }
        try GRDBSessionRepository.migrateDatabase(at: dbPath)

        let queue = try DatabaseQueue(path: dbPath.path)
        try queue.read { db in
            let columns = try self.columns(of: "session", in: db)
            for expected in [
                "nativeTranscriptPath",
                "handoffSourceAgent",
                "handoffSourceSessionID",
                "handoffSourceTranscriptPath",
                "handoffStartedAt",
                "handoffSourceModel",
                "handoffSourceEffort"
            ] {
                XCTAssertTrue(columns.contains(expected), "session is missing \(expected)")
            }
        }
    }

    func testADatabaseStoppedAtV8UpgradesToTheCurrentSchema() throws {
        let (dir, dbPath) = makeTempDB("v8")
        defer { try? FileManager.default.removeItem(at: dir) }

        try GRDBSessionRepository.migrateDatabase(at: dbPath, upTo: "v8_addHandoffOwnership")
        try DatabaseQueue(path: dbPath.path).read { db in
            let columns = try self.columns(of: "session", in: db)
            XCTAssertTrue(columns.contains("handoffSourceAgent"), "v8 should have landed")
            XCTAssertFalse(columns.contains("handoffSourceSessionID"))
        }

        try GRDBSessionRepository.migrateDatabase(at: dbPath)
        try DatabaseQueue(path: dbPath.path).read { db in
            XCTAssertTrue(try self.columns(of: "session", in: db).contains("handoffSourceSessionID"))
        }
    }

    func testADatabaseStoppedAtV9UpgradesToTheCurrentSchema() throws {
        let (dir, dbPath) = makeTempDB("v9")
        defer { try? FileManager.default.removeItem(at: dir) }

        try GRDBSessionRepository.migrateDatabase(at: dbPath, upTo: "v9_addHandoffSourceSessionID")
        try DatabaseQueue(path: dbPath.path).read { db in
            let columns = try self.columns(of: "session", in: db)
            XCTAssertTrue(columns.contains("handoffSourceSessionID"))
            XCTAssertFalse(columns.contains("handoffSourceModel"))
        }

        try GRDBSessionRepository.migrateDatabase(at: dbPath)
        try DatabaseQueue(path: dbPath.path).read { db in
            let columns = try self.columns(of: "session", in: db)
            XCTAssertTrue(columns.contains("handoffSourceModel"))
            XCTAssertTrue(columns.contains("handoffSourceEffort"))
        }
    }

    func testUpgradedAndFreshDatabasesEndWithTheSameSchema() throws {
        let (dir1, stepwisePath) = makeTempDB("stepwise")
        let (dir2, freshPath) = makeTempDB("fresh")
        defer {
            try? FileManager.default.removeItem(at: dir1)
            try? FileManager.default.removeItem(at: dir2)
        }

        try GRDBSessionRepository.migrateDatabase(at: stepwisePath, upTo: "v8_addHandoffOwnership")
        try GRDBSessionRepository.migrateDatabase(at: stepwisePath)
        try GRDBSessionRepository.migrateDatabase(at: freshPath)

        let stepwiseCols = try DatabaseQueue(path: stepwisePath.path).read { try self.columns(of: "session", in: $0) }
        let freshCols = try DatabaseQueue(path: freshPath.path).read { try self.columns(of: "session", in: $0) }
        XCTAssertEqual(stepwiseCols, freshCols)
    }

    func testV17DatabaseUpgradesAndCarriesIssueLinks() throws {
        let (dir, dbPath) = makeTempDB("v17")
        defer { try? FileManager.default.removeItem(at: dir) }

        try GRDBSessionRepository.migrateDatabase(at: dbPath, upTo: "v17_addProjectAccentColor")
        let old = Session(title: "Before issues", goal: "", agent: .claudeCode, projectID: nil, workingDirectory: URL(fileURLWithPath: "/tmp"))
        let queue = try DatabaseQueue(path: dbPath.path)
        try queue.write { db in
            try db.execute(
                sql: "INSERT INTO session (id, title, goal, agent, workingDirectory, status, terminalScrollback, createdAt, lastActiveAt) VALUES (?, ?, '', 'claudeCode', '/tmp', '', x'', ?, ?)",
                arguments: [old.id.uuidString, old.title, old.createdAt, old.lastActiveAt]
            )
        }

        let repo = try GRDBSessionRepository(path: dbPath)
        let link = IssueLink(number: 7, title: "Fix it", url: URL(string: "https://github.com/acme/app/issues/7")!)
        let linked = Session(title: "#7 Fix it", goal: "", agent: .codexCLI, projectID: nil, workingDirectory: URL(fileURLWithPath: "/tmp"), linkedIssue: link)
        try repo.save(linked)

        let (_, restored) = try repo.loadAll()
        XCTAssertNil(restored.first { $0.id == old.id }?.linkedIssue)
        XCTAssertEqual(restored.first { $0.id == old.id }?.title, "Before issues")
        XCTAssertEqual(restored.first { $0.id == linked.id }?.linkedIssue, link)
    }

    func testSavingASessionSucceedsAfterUpgradingFromV8() throws {
        let (dir, dbPath) = makeTempDB("save-v8")
        defer { try? FileManager.default.removeItem(at: dir) }

        try GRDBSessionRepository.migrateDatabase(at: dbPath, upTo: "v8_addHandoffOwnership")
        let repo = try GRDBSessionRepository(path: dbPath)

        let session = Session(
            title: "Upgraded",
            goal: "Goal",
            agent: .claudeCode,
            projectID: nil,
            workingDirectory: URL(fileURLWithPath: "/tmp"),
            status: nil
        )
        try repo.save(session)

        let (_, restored) = try repo.loadAll()
        XCTAssertEqual(restored.count, 1)
        XCTAssertNil(restored.first?.pendingHandoff)
    }
}
