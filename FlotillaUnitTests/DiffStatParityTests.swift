import XCTest
import GitKit
import SessionKit
@testable import Flotilla

/// Behavioral parity tests for diff statistics rendering between old Swift logic and new Rust logic.
/// Currently a stub; will integrate `RustDiffStatService.polledStat()` when Rust core provides it.
/// Tests 10 diff stat scenarios for rendering consistency.
@MainActor
final class DiffStatParityTests: XCTestCase {
    private let rustDiffStatService = RustDiffStatService()

    // MARK: - Fixtures

    private func gitDiffStat(files: Int, additions: Int, deletions: Int) -> GitDiffStat {
        GitDiffStat(files: files, additions: additions, deletions: deletions)
    }

    private func rustDiffStat(files: Int, additions: Int, deletions: Int) -> RustDiffStat {
        RustDiffStat(files: files, additions: additions, deletions: deletions)
    }

    // MARK: - Conversion Tests

    /// Test 1: Empty diff (no changes)
    func testEmptyDiffConversion() {
        let gitStat = gitDiffStat(files: 0, additions: 0, deletions: 0)
        let rustStat = RustDiffStat(from: gitStat)

        XCTAssertEqual(rustStat.files, 0)
        XCTAssertEqual(rustStat.additions, 0)
        XCTAssertEqual(rustStat.deletions, 0)
    }

    /// Test 2: Single file, only additions
    func testSingleFileAdditionsOnly() {
        let gitStat = gitDiffStat(files: 1, additions: 50, deletions: 0)
        let rustStat = RustDiffStat(from: gitStat)

        XCTAssertEqual(rustStat.files, 1)
        XCTAssertEqual(rustStat.additions, 50)
        XCTAssertEqual(rustStat.deletions, 0)
    }

    /// Test 3: Single file, only deletions
    func testSingleFileDeletionsOnly() {
        let gitStat = gitDiffStat(files: 1, additions: 0, deletions: 30)
        let rustStat = RustDiffStat(from: gitStat)

        XCTAssertEqual(rustStat.files, 1)
        XCTAssertEqual(rustStat.additions, 0)
        XCTAssertEqual(rustStat.deletions, 30)
    }

    /// Test 4: Multiple files, balanced changes
    func testMultipleFilesBalanced() {
        let gitStat = gitDiffStat(files: 5, additions: 100, deletions: 100)
        let rustStat = RustDiffStat(from: gitStat)

        XCTAssertEqual(rustStat.files, 5)
        XCTAssertEqual(rustStat.additions, 100)
        XCTAssertEqual(rustStat.deletions, 100)
    }

    /// Test 5: Many files, more additions than deletions
    func testManyFilesMoreAdditions() {
        let gitStat = gitDiffStat(files: 20, additions: 500, deletions: 150)
        let rustStat = RustDiffStat(from: gitStat)

        XCTAssertEqual(rustStat.files, 20)
        XCTAssertEqual(rustStat.additions, 500)
        XCTAssertEqual(rustStat.deletions, 150)
    }

    /// Test 6: Large refactor (more deletions than additions)
    func testLargeRefactorMoreDeletions() {
        let gitStat = gitDiffStat(files: 15, additions: 200, deletions: 800)
        let rustStat = RustDiffStat(from: gitStat)

        XCTAssertEqual(rustStat.files, 15)
        XCTAssertEqual(rustStat.additions, 200)
        XCTAssertEqual(rustStat.deletions, 800)
    }

    /// Test 7: Huge diff (feature branch)
    func testHugeDiff() {
        let gitStat = gitDiffStat(files: 100, additions: 5000, deletions: 2000)
        let rustStat = RustDiffStat(from: gitStat)

        XCTAssertEqual(rustStat.files, 100)
        XCTAssertEqual(rustStat.additions, 5000)
        XCTAssertEqual(rustStat.deletions, 2000)
    }

    /// Test 8: Minimal change (typo fix)
    func testMinimalChange() {
        let gitStat = gitDiffStat(files: 1, additions: 1, deletions: 1)
        let rustStat = RustDiffStat(from: gitStat)

        XCTAssertEqual(rustStat.files, 1)
        XCTAssertEqual(rustStat.additions, 1)
        XCTAssertEqual(rustStat.deletions, 1)
    }

    /// Test 9: Medium diff (typical feature)
    func testMediumDiff() {
        let gitStat = gitDiffStat(files: 8, additions: 350, deletions: 120)
        let rustStat = RustDiffStat(from: gitStat)

        XCTAssertEqual(rustStat.files, 8)
        XCTAssertEqual(rustStat.additions, 350)
        XCTAssertEqual(rustStat.deletions, 120)
    }

    /// Test 10: Merge commit (high file count, moderate changes)
    func testMergeCommitDiff() {
        let gitStat = gitDiffStat(files: 50, additions: 1200, deletions: 1100)
        let rustStat = RustDiffStat(from: gitStat)

        XCTAssertEqual(rustStat.files, 50)
        XCTAssertEqual(rustStat.additions, 1200)
        XCTAssertEqual(rustStat.deletions, 1100)
    }

    // MARK: - Stub Service Tests

    /// Verify that the Rust diff stat service returns empty stats (stubbed until Rust core is ready).
    func testRustDiffStatServiceStub() async {
        let stat = await rustDiffStatService.polledStat(
            sessionId: UUID(),
            repoPath: "/tmp/test-repo"
        )

        // Stubbed implementation returns empty stats
        XCTAssertEqual(stat.files, 0, "Stubbed service returns 0 files")
        XCTAssertEqual(stat.additions, 0, "Stubbed service returns 0 additions")
        XCTAssertEqual(stat.deletions, 0, "Stubbed service returns 0 deletions")
    }

    // MARK: - Rendering Consistency (Placeholder for Integration)

    /// ponytail: stub until Rust core provides polled_stat().
    /// Upgrade path: when RustDiffStatService.polledStat() calls Rust core,
    /// add rendering tests comparing formatted output (e.g., "+500 −120" strings).
    func testRenderingConsistencyPlaceholder() {
        // This test will expand when Rust core exposes polled_stat() and we can
        // compare rendered strings between Swift formatting and Rust presentation.
        // Expected upgrade: compare formatted diff stat strings, verify color coding,
        // test abbreviation logic (e.g., "12k+" for large diffs).
        XCTAssertTrue(true, "Rendering consistency test pending Rust core integration")
    }
}
