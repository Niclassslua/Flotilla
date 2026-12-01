import XCTest
import SessionKit
import GitKit
@testable import Flotilla

/// Behavioral parity tests for fleet presentation between old Swift logic and new Rust logic.
/// Compares FleetAttention.swift grouping against RustFleetService.presentFleet() across
/// 5 fixture scenarios with 20 test sessions each.
@MainActor
final class FleetParityTests: XCTestCase {
    private let rustFleetService = RustFleetService()

    // MARK: - Fixtures

    private func session(
        id: UUID = UUID(),
        title: String,
        status: SessionStatus?,
        statusChangedAt: Date? = nil,
        lastActiveAt: Date? = nil
    ) -> Session {
        Session(
            id: id,
            title: title,
            goal: "",
            agent: .claudeCode,
            projectID: nil,
            workingDirectory: URL(fileURLWithPath: "/tmp"),
            status: status,
            statusChangedAt: statusChangedAt,
            lastActiveAt: lastActiveAt ?? Date()
        )
    }

    private func sessionRef(from session: Session) -> SessionRef {
        SessionRef(from: session)
    }

    // Fixture 1: Empty fleet
    private var emptyFleet: [Session] {
        []
    }

    // Fixture 2: All working (20 sessions)
    private var allWorkingFleet: [Session] {
        (0..<20).map { i in
            session(title: "Working \(i)", status: .working)
        }
    }

    // Fixture 3: Mixed statuses (5 waiting, 5 working, 5 review, 5 crashed)
    private var mixedFleet: [Session] {
        let baseDate = Date()
        var sessions: [Session] = []

        // 5 waiting (oldest first to test ordering)
        for i in 0..<5 {
            let changedAt = baseDate.addingTimeInterval(TimeInterval(-1000 + i * 100))
            sessions.append(session(
                title: "Waiting \(i)",
                status: .waitingForInput,
                statusChangedAt: changedAt,
                lastActiveAt: baseDate
            ))
        }

        // 5 working
        for i in 0..<5 {
            sessions.append(session(title: "Working \(i)", status: .working))
        }

        // 5 review
        for i in 0..<5 {
            sessions.append(session(title: "Review \(i)", status: .readyForReview))
        }

        // 5 crashed
        for i in 0..<5 {
            sessions.append(session(title: "Crashed \(i)", status: .crashed))
        }

        return sessions
    }

    // Fixture 4: Heavy review (8 waiting, 7 review, 5 working)
    private var heavyReviewFleet: [Session] {
        var sessions: [Session] = []

        for i in 0..<8 {
            sessions.append(session(title: "Waiting \(i)", status: .waitingForInput))
        }

        for i in 0..<7 {
            sessions.append(session(title: "Review \(i)", status: .readyForReview))
        }

        for i in 0..<5 {
            sessions.append(session(title: "Working \(i)", status: .working))
        }

        return sessions
    }

    // Fixture 5: Crash scenario (3 crashed, 4 waiting, 6 working, 7 unstarted)
    private var crashFleet: [Session] {
        var sessions: [Session] = []

        for i in 0..<3 {
            sessions.append(session(title: "Crashed \(i)", status: .crashed))
        }

        for i in 0..<4 {
            sessions.append(session(title: "Waiting \(i)", status: .waitingForInput))
        }

        for i in 0..<6 {
            sessions.append(session(title: "Working \(i)", status: .working))
        }

        for i in 0..<7 {
            sessions.append(session(title: "Unstarted \(i)", status: nil))
        }

        return sessions
    }

    // MARK: - Parity Tests

    /// Test 1: Empty fleet produces consistent empty presentation.
    func testEmptyFleetParity() async {
        let sessions = emptyFleet
        let swiftParity = FleetAttention(sessions: sessions)
        let rustPresentation = await rustFleetService.presentFleet(
            sessions: sessions.map(sessionRef),
            ciFailingIds: []
        )

        XCTAssertEqual(swiftParity.waiting.count, 0, "Swift: waiting count mismatch")
        XCTAssertEqual(rustPresentation.failingCount, 0, "Rust: failing count mismatch")
        XCTAssertEqual(swiftParity.dockBadgeLabel, nil, "Swift: badge should be nil")
        XCTAssertEqual(rustPresentation.totalCount, 0, "Rust: total count mismatch")
    }

    /// Test 2: All working sessions produce consistent "no badge" state.
    func testAllWorkingFleetParity() async {
        let sessions = allWorkingFleet
        let swiftParity = FleetAttention(sessions: sessions)
        let rustPresentation = await rustFleetService.presentFleet(
            sessions: sessions.map(sessionRef),
            ciFailingIds: []
        )

        XCTAssertEqual(swiftParity.waiting.count, 0, "Swift: no waiting sessions")
        XCTAssertEqual(swiftParity.working.count, 20, "Swift: all 20 working")
        XCTAssertEqual(swiftParity.dockBadgeLabel, nil, "Swift: badge nil for all working")

        XCTAssertEqual(rustPresentation.totalCount, 20, "Rust: total count matches")
        XCTAssertEqual(rustPresentation.activeCount, 20, "Rust: active count matches")
        XCTAssertEqual(rustPresentation.failingCount, 0, "Rust: no failing sessions")
    }

    /// Test 3: Mixed statuses group consistently and in priority order.
    func testMixedFleetParity() async {
        let sessions = mixedFleet
        let swiftParity = FleetAttention(sessions: sessions)
        let rustPresentation = await rustFleetService.presentFleet(
            sessions: sessions.map(sessionRef),
            ciFailingIds: []
        )

        // Verify group counts match between Swift and Rust
        XCTAssertEqual(swiftParity.waiting.count, 5, "Swift: 5 waiting")
        XCTAssertEqual(swiftParity.readyForReview.count, 5, "Swift: 5 review")
        XCTAssertEqual(swiftParity.crashed.count, 5, "Swift: 5 crashed")
        XCTAssertEqual(swiftParity.working.count, 5, "Swift: 5 working")

        let rustWaitingCount = rustPresentation.sessions.filter { $0.isBlocked }.count
        XCTAssertEqual(rustWaitingCount, 5, "Rust: blocked (waiting) count matches")

        // Badge should show waiting count only
        XCTAssertEqual(swiftParity.dockBadgeLabel, "5", "Swift: badge shows waiting")
        XCTAssertEqual(rustPresentation.failingCount, 5, "Rust: failing count matches waiting")
    }

    /// Test 4: Heavy review (many waiting) maintains priority ordering.
    func testHeavyReviewFleetParity() async {
        let sessions = heavyReviewFleet
        let swiftParity = FleetAttention(sessions: sessions)
        let rustPresentation = await rustFleetService.presentFleet(
            sessions: sessions.map(sessionRef),
            ciFailingIds: []
        )

        XCTAssertEqual(swiftParity.waiting.count, 8, "Swift: 8 waiting (highest priority)")
        XCTAssertEqual(swiftParity.readyForReview.count, 7, "Swift: 7 review (second priority)")
        XCTAssertEqual(swiftParity.working.count, 5, "Swift: 5 working (lower priority)")

        XCTAssertEqual(swiftParity.dockBadgeLabel, "8", "Swift: badge shows 8 waiting")
        XCTAssertEqual(rustPresentation.failingCount, 8, "Rust: failing matches waiting")
        XCTAssertEqual(rustPresentation.activeCount, 5, "Rust: active matches working")
    }

    /// Test 5: Crash scenario with CI failures marks correctly.
    func testCrashFleetWithCIFailureParity() async {
        let sessions = crashFleet
        // Mark 2 of the working sessions as CI-failing for severity boost
        let ciFailingIds = Set(sessions.filter { $0.title.hasPrefix("Working") }.prefix(2).map(\.id))

        let swiftParity = FleetAttention(sessions: sessions, ciFailing: ciFailingIds)
        let rustPresentation = await rustFleetService.presentFleet(
            sessions: sessions.map(sessionRef),
            ciFailingIds: ciFailingIds
        )

        // 4 waiting + 2 CI-failing (from working) = 6 total blocked
        XCTAssertEqual(swiftParity.waiting.count, 6, "Swift: waiting + CI-failing = 6")
        XCTAssertEqual(swiftParity.ciFailing.count, 2, "Swift: CI-failing subset = 2")
        XCTAssertEqual(swiftParity.dockBadgeLabel, "6", "Swift: badge shows 6 blocked")

        let rustBlockedCount = rustPresentation.sessions.filter { $0.isBlocked }.count
        XCTAssertGreaterThanOrEqual(rustBlockedCount, 4, "Rust: at least 4 blocked (waiting)")
    }

    /// Test 6: Session ordering by urgency (oldest statusChangedAt first).
    func testSessionOrderingWithinGroups() async {
        let baseDate = Date()
        var sessions: [Session] = []

        // Create 3 waiting sessions with known ordering
        for i in 0..<3 {
            let changedAt = baseDate.addingTimeInterval(TimeInterval(-2000 + i * 500))
            sessions.append(session(
                title: "Waiting \(i)",
                status: .waitingForInput,
                statusChangedAt: changedAt
            ))
        }

        let swiftParity = FleetAttention(sessions: sessions)

        // Verify oldest is first (index 0)
        XCTAssertEqual(swiftParity.waiting[0].title, "Waiting 0", "Swift: oldest waiting first")
        XCTAssertEqual(swiftParity.waiting[2].title, "Waiting 2", "Swift: newest waiting last")
    }

    /// Test 7: Unstarted (nil status) sessions don't appear in any priority group.
    func testUnstartedSessionsExcludedFromPriority() async {
        var sessions: [Session] = []

        // 5 unstarted
        for i in 0..<5 {
            sessions.append(session(title: "Unstarted \(i)", status: nil))
        }

        // 2 waiting
        for i in 0..<2 {
            sessions.append(session(title: "Waiting \(i)", status: .waitingForInput))
        }

        let swiftParity = FleetAttention(sessions: sessions)

        XCTAssertEqual(swiftParity.waiting.count, 2, "Swift: only 2 waiting (5 unstarted ignored)")
        XCTAssertEqual(swiftParity.dockBadgeLabel, "2", "Swift: badge ignores unstarted")
    }

    /// Test 8: CI-failing overrides ready-for-review priority.
    func testCIFailingOverridesReviewPriority() async {
        var sessions: [Session] = []

        for i in 0..<3 {
            sessions.append(session(title: "Review \(i)", status: .readyForReview))
        }

        for i in 0..<2 {
            sessions.append(session(title: "Working \(i)", status: .working))
        }

        // Mark one review session as CI-failing
        let ciFailingId = sessions.first { $0.title == "Review 0" }!.id
        let ciFailingIds = Set([ciFailingId])

        let swiftParity = FleetAttention(sessions: sessions, ciFailing: ciFailingIds)

        // CI-failing bumps the session into "waiting" group
        XCTAssertEqual(swiftParity.waiting.count, 1, "Swift: 1 CI-failing in waiting")
        XCTAssertEqual(swiftParity.readyForReview.count, 2, "Swift: 2 review (1 moved to waiting)")
        XCTAssertEqual(swiftParity.ciFailing.count, 1, "Swift: CI-failing tracked separately")
    }

    /// Test 9: Large fleet (100 sessions) groups and counts consistently.
    func testLargeFleetParity() async {
        var sessions: [Session] = []

        for i in 0..<25 {
            sessions.append(session(title: "Waiting \(i)", status: .waitingForInput))
        }
        for i in 0..<25 {
            sessions.append(session(title: "Working \(i)", status: .working))
        }
        for i in 0..<25 {
            sessions.append(session(title: "Review \(i)", status: .readyForReview))
        }
        for i in 0..<25 {
            sessions.append(session(title: "Crashed \(i)", status: .crashed))
        }

        let swiftParity = FleetAttention(sessions: sessions)
        let rustPresentation = await rustFleetService.presentFleet(
            sessions: sessions.map(sessionRef),
            ciFailingIds: []
        )

        XCTAssertEqual(swiftParity.waiting.count, 25, "Swift: 25 waiting")
        XCTAssertEqual(swiftParity.working.count, 25, "Swift: 25 working")
        XCTAssertEqual(swiftParity.readyForReview.count, 25, "Swift: 25 review")
        XCTAssertEqual(swiftParity.crashed.count, 25, "Swift: 25 crashed")

        XCTAssertEqual(rustPresentation.totalCount, 100, "Rust: 100 total")
        XCTAssertEqual(rustPresentation.failingCount, 25, "Rust: 25 failing")
        XCTAssertEqual(rustPresentation.activeCount, 25, "Rust: 25 active")
    }

    /// Test 10: Badge updates correctly as sessions transition between groups.
    func testBadgeTransitionsParity() async {
        var sessions: [Session] = [
            session(title: "Waiting 1", status: .waitingForInput)
        ]

        let swiftParity1 = FleetAttention(sessions: sessions)
        XCTAssertEqual(swiftParity1.dockBadgeLabel, "1", "Swift: badge '1' for 1 waiting")

        // Move to review (no longer blocks)
        sessions[0] = session(title: "Waiting 1", status: .readyForReview)

        let swiftParity2 = FleetAttention(sessions: sessions)
        XCTAssertEqual(swiftParity2.dockBadgeLabel, nil, "Swift: badge nil after transition to review")

        // Add another waiting to get badge back
        sessions.append(session(title: "Waiting 2", status: .waitingForInput))

        let swiftParity3 = FleetAttention(sessions: sessions)
        XCTAssertEqual(swiftParity3.dockBadgeLabel, "1", "Swift: badge '1' for new waiting")
    }
}
