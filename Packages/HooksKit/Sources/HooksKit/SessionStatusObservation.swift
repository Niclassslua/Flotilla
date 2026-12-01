import FlotillaCore
import Foundation
import SessionKit

/// Status observation with optional waiting reason and causal trace context.
public struct SessionStatusObservation: Equatable, Sendable {
    public let status: SessionKit.SessionStatus
    public let waitingReason: SessionKit.SessionWaitingReason?
    /// Diagnostics only: excluded from `==` so de-duplication upstream
    /// (`SessionScreenMonitor` skips a repeat of the previous observation)
    /// still collapses the same status arriving from a different marker.
    public let cause: String
    /// The screen suggests the agent process exited. Part of `==`.
    public let suggestsAgentExit: Bool
    /// The screen shows the provider's interrupt line. Part of `==`.
    public let endsTurn: Bool

    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.status == rhs.status
            && lhs.waitingReason == rhs.waitingReason
            && lhs.suggestsAgentExit == rhs.suggestsAgentExit
            && lhs.endsTurn == rhs.endsTurn
    }

    public init(
        _ status: SessionKit.SessionStatus,
        waitingReason: SessionKit.SessionWaitingReason? = nil,
        cause: String = "",
        suggestsAgentExit: Bool = false,
        endsTurn: Bool = false
    ) {
        self.status = status
        self.waitingReason = status == .waitingForInput ? waitingReason : nil
        self.cause = cause
        self.suggestsAgentExit = suggestsAgentExit
        self.endsTurn = endsTurn
    }

    var core: CoreSessionStatusObservation {
        CoreSessionStatusObservation(
            status: status,
            waitingReason: waitingReason,
            cause: cause,
            suggestsAgentExit: suggestsAgentExit,
            endsTurn: endsTurn
        )
    }

    init(_ core: CoreSessionStatusObservation) {
        self.status = core.status
        self.waitingReason = core.waitingReason
        self.cause = core.cause
        self.suggestsAgentExit = core.suggestsAgentExit
        self.endsTurn = core.endsTurn
    }

    public var debugDescription: String {
        var result = status.rawValue
        if let waitingReason {
            result += "/\(waitingReason.rawValue)"
        }
        if !cause.isEmpty {
            result += " ← \(cause)"
        }
        return result
    }
}

/// Arbitrates between structured hook events and terminal screen heuristics,
/// delegated to Rust (`CoreSessionStatusArbiter`).
public struct SessionStatusObservationArbiter: @unchecked Sendable {
    public enum Source: Sendable {
        case hook
        case appServer
        case screen

        public var label: String {
            switch self {
            case .hook: "hook"
            case .appServer: "Codex app-server"
            case .screen: "screen"
            }
        }

        var core: CoreSessionObservationSource {
            switch self {
            case .hook: .hook
            case .appServer: .appServer
            case .screen: .screen
            }
        }
    }

    private let core: CoreSessionStatusArbiter

    public var lastRejectionCause: String? {
        core.lastRejectionCause
    }

    public init(sessionHasProgressed: Bool = false) {
        self.core = CoreSessionStatusArbiter(sessionHasProgressed: sessionHasProgressed)
    }

    public mutating func accept(
        _ observation: SessionStatusObservation,
        from source: Source
    ) -> SessionStatusObservation? {
        core.accept(observation.core, source: source.core).map(SessionStatusObservation.init)
    }
}
