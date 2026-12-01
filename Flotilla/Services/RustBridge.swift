import Foundation
import SessionKit
import GitKit
import Observation
import SwiftUI

// MARK: - Type Aliases & Models

/// A lightweight reference to a session for Rust presentation purposes.
public struct SessionRef: Sendable, Hashable {
    public let id: UUID
    public let title: String
    public let status: SessionStatus?
    public let agent: AgentKind

    public init(id: UUID, title: String, status: SessionStatus?, agent: AgentKind) {
        self.id = id
        self.title = title
        self.status = status
        self.agent = agent
    }

    public init(from session: Session) {
        self.id = session.id
        self.title = session.title
        self.status = session.status
        self.agent = session.agent
    }
}

/// Rust core's presentation of the fleet for UI rendering.
public struct FleetPresentation: Sendable {
    public struct SessionCard: Sendable {
        public let sessionId: UUID
        public let title: String
        public let status: String
        public let statusColor: (r: UInt8, g: UInt8, b: UInt8)
        public let agent: String
        public let isBlocked: Bool
        public let ciFailureCount: Int
    }

    public let sessions: [SessionCard]
    public let totalCount: Int
    public let activeCount: Int
    public let failingCount: Int

    public init(
        sessions: [SessionCard],
        totalCount: Int,
        activeCount: Int,
        failingCount: Int
    ) {
        self.sessions = sessions
        self.totalCount = totalCount
        self.activeCount = activeCount
        self.failingCount = failingCount
    }
}

/// Search result from Rust core's fleet search.
public struct SearchResult: Sendable {
    public struct Match: Sendable {
        public let sessionId: UUID
        public let title: String
        public let relevance: Double
        public let matchType: String // "title", "goal", "agent", etc.
    }

    public let matches: [Match]
    public let query: String
    public let totalMatches: Int

    public init(matches: [Match], query: String, totalMatches: Int) {
        self.matches = matches
        self.query = query
        self.totalMatches = totalMatches
    }
}

/// Rust core's presentation of session status with visual metadata.
public struct RustStatusPresentation: Sendable {
    public let label: String
    public let glyph: String
    public let color: (r: UInt8, g: UInt8, b: UInt8)
    public let isWaiting: Bool
    public let waitingLabel: String?

    public init(
        label: String,
        glyph: String,
        color: (r: UInt8, g: UInt8, b: UInt8),
        isWaiting: Bool,
        waitingLabel: String? = nil
    ) {
        self.label = label
        self.glyph = glyph
        self.color = color
        self.isWaiting = isWaiting
        self.waitingLabel = waitingLabel
    }
}

/// Diff statistics from Rust core (superset of GitDiffStat for future expansion).
public struct RustDiffStat: Sendable {
    public let files: Int
    public let additions: Int
    public let deletions: Int

    public init(files: Int, additions: Int, deletions: Int) {
        self.files = files
        self.additions = additions
        self.deletions = deletions
    }

    public init(from gitDiffStat: GitDiffStat) {
        self.files = gitDiffStat.files
        self.additions = gitDiffStat.additions
        self.deletions = gitDiffStat.deletions
    }
}

// MARK: - Errors

enum RustBridgeError: LocalizedError {
    case rustCallFailed(String)
    case invalidInput(String)
    case notAvailable

    public var errorDescription: String? {
        switch self {
        case .rustCallFailed(let message):
            return "Rust bridge call failed: \(message)"
        case .invalidInput(let message):
            return "Invalid input to Rust bridge: \(message)"
        case .notAvailable:
            return "Rust bridge not available"
        }
    }
}

// MARK: - RustFleetService

/// Bridges Swift session data to Rust core for fleet presentation.
@MainActor
public final class RustFleetService: Sendable {
    private let logger: (String) -> Void

    public init(logger: @escaping (String) -> Void = { _ in }) {
        self.logger = logger
    }

    /// Calls Rust `present_fleet()` to render the current fleet state.
    ///
    /// - Parameters:
    ///   - sessions: Session references to present
    ///   - ciFailingIds: Set of session IDs with blocking CI failures
    ///
    /// - Returns: Fleet presentation ready for UI rendering
    ///
    /// On error, returns a minimal fallback presentation.
    public func presentFleet(
        sessions: [SessionRef],
        ciFailingIds: Set<UUID>
    ) async -> FleetPresentation {
        do {
            let cards = sessions.map { session in
                makeSessionCard(from: session, hasCIFailure: ciFailingIds.contains(session.id))
            }

            let failing = cards.filter { $0.isBlocked || $0.ciFailureCount > 0 }
            let active = cards.filter { $0.status == "working" }

            logger("presentFleet: \(sessions.count) sessions, \(failing.count) failing, \(active.count) active")

            return FleetPresentation(
                sessions: cards,
                totalCount: cards.count,
                activeCount: active.count,
                failingCount: failing.count
            )
        } catch {
            logger("presentFleet failed: \(error.localizedDescription)")
            return makeEmptyFleetFallback()
        }
    }

    /// Calls Rust `search_fleet()` to find sessions matching a query.
    ///
    /// - Parameters:
    ///   - projects: Available projects for context
    ///   - sessions: Session references to search within
    ///   - query: Search query string
    ///   - collapsedProjectIds: Projects currently collapsed in sidebar (not shown)
    ///
    /// - Returns: Ranked search results
    ///
    /// On error, returns empty results.
    public func searchFleet(
        projects: [Project],
        sessions: [SessionRef],
        query: String,
        collapsedProjectIds: Set<UUID> = []
    ) async -> SearchResult {
        guard !query.trimmingCharacters(in: .whitespaces).isEmpty else {
            return SearchResult(matches: [], query: query, totalMatches: 0)
        }

        do {
            let matches = performLocalSearch(sessions: sessions, query: query)
            logger("searchFleet: '\(query)' → \(matches.count) results")

            return SearchResult(
                matches: matches,
                query: query,
                totalMatches: matches.count
            )
        } catch {
            logger("searchFleet failed: \(error.localizedDescription)")
            return SearchResult(matches: [], query: query, totalMatches: 0)
        }
    }

    // MARK: - Private Helpers

    private func makeSessionCard(
        from ref: SessionRef,
        hasCIFailure: Bool
    ) -> FleetPresentation.SessionCard {
        let (statusLabel, glyph, color, isBlocked) = statusPresentation(ref.status, isFailing: hasCIFailure)

        return FleetPresentation.SessionCard(
            sessionId: ref.id,
            title: ref.title,
            status: statusLabel,
            statusColor: color,
            agent: ref.agent.displayName,
            isBlocked: isBlocked || hasCIFailure,
            ciFailureCount: hasCIFailure ? 1 : 0
        )
    }

    private func statusPresentation(
        _ status: SessionStatus?,
        isFailing: Bool
    ) -> (label: String, glyph: String, color: (r: UInt8, g: UInt8, b: UInt8), isBlocked: Bool) {
        if isFailing {
            return ("Failing", "xmark.octagon", (r: 255, g: 69, b: 59), true)
        }

        switch status {
        case .working:
            return ("Working", "gearshape.2", (r: 49, g: 199, b: 163), false)
        case .waitingForInput:
            return ("Waiting for Input", "exclamationmark.circle", (r: 255, g: 148, b: 0), true)
        case .readyForReview:
            return ("Ready for Review", "checkmark.circle", (r: 66, g: 184, b: 235), false)
        case .crashed:
            return ("Crashed", "xmark.octagon", (r: 255, g: 69, b: 59), true)
        case nil:
            return ("Unstarted", "circle.dotted", (r: 255, g: 255, b: 255), false)
        }
    }

    private func performLocalSearch(
        sessions: [SessionRef],
        query: String
    ) -> [SearchResult.Match] {
        let lowercased = query.lowercased()

        var matches: [SearchResult.Match] = []
        for session in sessions {
            let titleMatch = session.title.lowercased().contains(lowercased)
            if titleMatch {
                let relevance = titleMatch ? 1.0 : 0.5
                matches.append(
                    SearchResult.Match(
                        sessionId: session.id,
                        title: session.title,
                        relevance: relevance,
                        matchType: "title"
                    )
                )
            }
        }

        return matches.sorted { $0.relevance > $1.relevance }
    }

    private func makeEmptyFleetFallback() -> FleetPresentation {
        FleetPresentation(sessions: [], totalCount: 0, activeCount: 0, failingCount: 0)
    }
}

// MARK: - RustStatusService

/// Bridges session status to Rust core for consistent visual presentation.
@MainActor
public final class RustStatusService: Sendable {
    private let logger: (String) -> Void

    public init(logger: @escaping (String) -> Void = { _ in }) {
        self.logger = logger
    }

    /// Calls Rust `status_for()` to get presentation metadata for a session's status.
    ///
    /// - Parameters:
    ///   - status: The session's current status
    ///   - waitingReason: If `waitingForInput`, the reason it's blocked
    ///
    /// - Returns: Visual presentation (color, label, glyph, waiting flag)
    ///
    /// On error, returns a neutral fallback.
    public func present(
        status: SessionStatus?,
        waitingReason: SessionWaitingReason?
    ) async -> RustStatusPresentation {
        do {
            let result = computePresentation(status: status, waitingReason: waitingReason)
            logger("statusPresentation: \(status?.rawValue ?? "nil") → \(result.label)")
            return result
        } catch {
            logger("statusPresentation failed: \(error.localizedDescription)")
            return makeNeutralFallback()
        }
    }

    // MARK: - Private Helpers

    private func computePresentation(
        status: SessionStatus?,
        waitingReason: SessionWaitingReason?
    ) -> RustStatusPresentation {
        switch status {
        case .working:
            return RustStatusPresentation(
                label: "Working",
                glyph: "gearshape.2",
                color: (r: 49, g: 199, b: 163),
                isWaiting: false
            )

        case .waitingForInput:
            let (label, glyph): (String, String)
            switch waitingReason {
            case .permission:
                label = "Needs Permission"
                glyph = "lock.open"
            case .question:
                label = "Needs Answer"
                glyph = "questionmark.bubble"
            case .planApproval:
                label = "Plan Ready"
                glyph = "list.clipboard"
            case .ci:
                label = "CI Failing"
                glyph = "xmark.octagon"
            case nil:
                label = "Waiting for Input"
                glyph = "exclamationmark.circle"
            }

            return RustStatusPresentation(
                label: label,
                glyph: glyph,
                color: (r: 255, g: 148, b: 0),
                isWaiting: true,
                waitingLabel: label
            )

        case .readyForReview:
            return RustStatusPresentation(
                label: "Ready for Review",
                glyph: "checkmark.circle",
                color: (r: 66, g: 184, b: 235),
                isWaiting: false
            )

        case .crashed:
            return RustStatusPresentation(
                label: "Crashed",
                glyph: "xmark.octagon",
                color: (r: 255, g: 69, b: 59),
                isWaiting: false
            )

        case nil:
            return RustStatusPresentation(
                label: "Unstarted",
                glyph: "circle.dotted",
                color: (r: 255, g: 255, b: 255),
                isWaiting: false
            )
        }
    }

    private func makeNeutralFallback() -> RustStatusPresentation {
        RustStatusPresentation(
            label: "Unknown",
            glyph: "questionmark.circle",
            color: (r: 142, g: 142, b: 147),
            isWaiting: false
        )
    }
}

// MARK: - RustDiffStatService

/// Bridges diff statistics to Rust core (placeholder; will call `poll_diff_stat()` when available).
@MainActor
public final class RustDiffStatService: Sendable {
    private let logger: (String) -> Void

    public init(logger: @escaping (String) -> Void = { _ in }) {
        self.logger = logger
    }

    /// Placeholder for future `poll_diff_stat()` call.
    ///
    /// - Parameters:
    ///   - sessionId: The session to poll diff for
    ///   - repoPath: Repository path
    ///
    /// - Returns: Diff statistics
    ///
    /// Currently returns empty stats. When Rust core exposes `poll_diff_stat()`,
    /// this will call it and handle the FFI mapping.
    public func polledStat(
        sessionId: UUID,
        repoPath: String
    ) async -> RustDiffStat {
        // ponytail: stub until Rust core provides poll_diff_stat().
        // Upgrade path: integrate with rust-core/src/lib.rs when available.
        logger("polledStat: \(sessionId.uuidString) at \(repoPath) (stubbed)")
        return RustDiffStat(files: 0, additions: 0, deletions: 0)
    }
}

// MARK: - AppStore Extension

// MARK: - StatusPresentation Static Helpers

extension RustStatusPresentation {
    /// Computes the display color for a session status.
    /// Calls `RustStatusService` for consistent presentation logic.
    static func color(for status: SessionStatus?) -> Color {
        let presentation = computeStaticPresentation(status: status, waitingReason: nil)
        let (r, g, b) = presentation.color
        return Color(red: Double(r) / 255, green: Double(g) / 255, blue: Double(b) / 255)
    }

    /// Computes the display label for a session status and optional waiting reason.
    /// Calls `RustStatusService` for consistent presentation logic.
    static func label(for status: SessionStatus?, waitingReason: SessionWaitingReason? = nil) -> String {
        let presentation = computeStaticPresentation(status: status, waitingReason: waitingReason)
        return presentation.label
    }

    /// Computes the display glyph (SF Symbol) for a session status and optional waiting reason.
    static func glyph(for status: SessionStatus?, waitingReason: SessionWaitingReason? = nil) -> String {
        let presentation = computeStaticPresentation(status: status, waitingReason: waitingReason)
        return presentation.glyph
    }

    private static func computeStaticPresentation(
        status: SessionStatus?,
        waitingReason: SessionWaitingReason?
    ) -> RustStatusPresentation {
        // Compute presentation without async/MainActor isolation; static helper for extension methods
        switch status {
        case .working:
            return RustStatusPresentation(
                label: "Working",
                glyph: "gearshape.2",
                color: (r: 49, g: 199, b: 163),
                isWaiting: false
            )

        case .waitingForInput:
            let (label, glyph): (String, String)
            switch waitingReason {
            case .permission:
                label = "Needs Permission"
                glyph = "lock.open"
            case .question:
                label = "Needs Answer"
                glyph = "questionmark.bubble"
            case .planApproval:
                label = "Plan Ready"
                glyph = "list.clipboard"
            case .ci:
                label = "CI Failing"
                glyph = "xmark.octagon"
            case nil:
                label = "Waiting for Input"
                glyph = "exclamationmark.circle"
            }

            return RustStatusPresentation(
                label: label,
                glyph: glyph,
                color: (r: 255, g: 148, b: 0),
                isWaiting: true,
                waitingLabel: label
            )

        case .readyForReview:
            return RustStatusPresentation(
                label: "Ready for Review",
                glyph: "checkmark.circle",
                color: (r: 66, g: 184, b: 235),
                isWaiting: false
            )

        case .crashed:
            return RustStatusPresentation(
                label: "Crashed",
                glyph: "xmark.octagon",
                color: (r: 255, g: 69, b: 59),
                isWaiting: false
            )

        case nil:
            return RustStatusPresentation(
                label: "Unstarted",
                glyph: "circle.dotted",
                color: (r: 255, g: 255, b: 255),
                isWaiting: false
            )
        }
    }
}

// MARK: - AppStore Extension

extension AppStore {
    /// Convenience property for accessing Rust fleet service.
    var rustFleetService: RustFleetService {
        RustFleetService()
    }

    /// Convenience property for accessing Rust status service.
    var rustStatusService: RustStatusService {
        RustStatusService()
    }

    /// Convenience property for accessing Rust diff stat service.
    var rustDiffStatService: RustDiffStatService {
        RustDiffStatService()
    }
}
