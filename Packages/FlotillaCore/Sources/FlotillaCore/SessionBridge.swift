import Foundation
import SessionKit

public enum CoreSessionObservationSource: Sendable {
    case hook
    case appServer
    case screen

    var ffi: CoreObservationSource {
        switch self {
        case .hook: .hook
        case .appServer: .appServer
        case .screen: .screen
        }
    }
}

public struct CoreSessionStatusObservation: Equatable, Sendable {
    public let status: SessionKit.SessionStatus
    public let waitingReason: SessionKit.SessionWaitingReason?
    public let cause: String
    public let suggestsAgentExit: Bool
    public let endsTurn: Bool

    public init(
        status: SessionKit.SessionStatus,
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

    var ffi: FlotillaCore.CoreStatusObservation {
        FlotillaCore.CoreStatusObservation(
            status: FlotillaCore.SessionStatus(status),
            waitingReason: waitingReason.map { FlotillaCore.SessionWaitingReason($0) },
            cause: cause.isEmpty ? nil : cause,
            suggestsAgentExit: suggestsAgentExit,
            endsTurn: endsTurn
        )
    }

    init(_ ffi: FlotillaCore.CoreStatusObservation) {
        self.status = SessionKit.SessionStatus(ffi.status)
        self.waitingReason = ffi.waitingReason.map { SessionKit.SessionWaitingReason($0) }
        self.cause = ffi.cause ?? ""
        self.suggestsAgentExit = ffi.suggestsAgentExit
        self.endsTurn = ffi.endsTurn
    }
}

public struct CoreSessionObservationOutcome: Equatable, Sendable {
    public let accepted: Bool
    public let rejectionReason: String?
    public let statusChanged: Bool
    public let newStatus: SessionKit.SessionStatus?
    public let newWaitingReason: SessionKit.SessionWaitingReason?
    public let shouldNotifyWaiting: Bool
    public let acceptedCause: String?

    init(_ ffi: FlotillaCore.CoreObservationOutcome) {
        self.accepted = ffi.accepted
        self.rejectionReason = ffi.rejectionReason
        self.statusChanged = ffi.statusChanged
        self.newStatus = ffi.newStatus.map(SessionKit.SessionStatus.init)
        self.newWaitingReason = ffi.newWaitingReason.map { SessionKit.SessionWaitingReason($0) }
        self.shouldNotifyWaiting = ffi.shouldNotifyWaiting
        self.acceptedCause = ffi.acceptedCause
    }
}

public final class CoreSessionStatusArbiter: @unchecked Sendable {
    private let box: CoreArbiterBox

    public init(sessionHasProgressed: Bool = false) {
        self.box = CoreArbiterBox(sessionHasProgressed: sessionHasProgressed)
    }

    public var lastRejectionCause: String? {
        box.lastRejectionCause()
    }

    public func accept(
        _ observation: CoreSessionStatusObservation,
        source: CoreSessionObservationSource
    ) -> CoreSessionStatusObservation? {
        box.accept(observation: observation.ffi, source: source.ffi).map(CoreSessionStatusObservation.init)
    }
}

public final class CoreWaitingNotificationGate: @unchecked Sendable {
    private let box = CoreWaitingGateBox()

    public init() {}

    public func shouldNotify(for status: SessionKit.SessionStatus) -> Bool {
        box.shouldNotify(status: FlotillaCore.SessionStatus(status))
    }
}

public final class CoreSessionStatusCoordinator: @unchecked Sendable {
    private let coordinator = CoreStatusCoordinator()

    public init() {}

    public func ensureSession(_ sessionID: UUID, hasProgressed: Bool) {
        coordinator.ensureSession(sessionId: sessionID.uuidString, hasProgressed: hasProgressed)
    }

    public func resetSession(_ sessionID: UUID) {
        coordinator.resetSession(sessionId: sessionID.uuidString)
    }

    public func observe(
        sessionID: UUID,
        currentStatus: SessionKit.SessionStatus?,
        currentWaitingReason: SessionKit.SessionWaitingReason?,
        observation: CoreSessionStatusObservation,
        source: CoreSessionObservationSource
    ) -> CoreSessionObservationOutcome {
        let ffi = coordinator.observe(
            sessionId: sessionID.uuidString,
            currentStatus: currentStatus.map(FlotillaCore.SessionStatus.init),
            currentWaitingReason: currentWaitingReason.map(FlotillaCore.SessionWaitingReason.init),
            observation: observation.ffi,
            source: source.ffi
        )
        return CoreSessionObservationOutcome(ffi)
    }

    @discardableResult
    public func syncWaitingGate(sessionID: UUID, status: SessionKit.SessionStatus) -> Bool {
        coordinator.syncWaitingGate(sessionId: sessionID.uuidString, status: FlotillaCore.SessionStatus(status))
    }
}

public enum CoreRestoreFailureKind: Sendable {
    case missingConversation
    case binaryMissing
    case folderAccessDenied
    case ptyStartFailed
    case cancelled
    case conversationAlreadyActive
    case otherCrash

    var ffi: RestoreFailureKind {
        switch self {
        case .missingConversation: .missingConversation
        case .binaryMissing: .binaryMissing
        case .folderAccessDenied: .folderAccessDenied
        case .ptyStartFailed: .ptyStartFailed
        case .cancelled: .cancelled
        case .conversationAlreadyActive: .conversationAlreadyActive
        case .otherCrash: .otherCrash
        }
    }
}

public enum CoreSessionLifecycle {
    public static func canRetryRestoreError(_ kind: CoreRestoreFailureKind) -> Bool {
        FlotillaCore.canRetryRestoreError(kind: kind.ffi)
    }

    public static func isMissingConversationOutput(
        agent: SessionKit.AgentKind,
        exitCode: Int32,
        screenText: String
    ) -> Bool {
        FlotillaCore.isMissingConversationOutput(
            agent: FlotillaCore.AgentKind(agent),
            exitCode: exitCode,
            screenText: screenText
        )
    }

    public static func discoverySince(createdAt: Date, launchStartedAt: Date?) -> Date {
        let createdMs = Int64((createdAt.timeIntervalSince1970 * 1000).rounded())
        let launchMs = launchStartedAt.map { Int64(($0.timeIntervalSince1970 * 1000).rounded()) }
        let outMs = FlotillaCore.discoverySinceMs(
            createdAtUnixMs: createdMs,
            launchStartedAtUnixMs: launchMs
        )
        return Date(timeIntervalSince1970: TimeInterval(outMs) / 1000.0)
    }

    public static func shouldContinueMetadataDiscovery(
        hasAgentSessionID: Bool,
        hasResolvedTitle: Bool,
        identityReportedLive: Bool,
        sessionIsActive: Bool
    ) -> Bool {
        FlotillaCore.shouldContinueMetadataDiscovery(
            hasAgentSessionId: hasAgentSessionID,
            hasResolvedTitle: hasResolvedTitle,
            identityReportedLive: identityReportedLive,
            sessionIsActive: sessionIsActive
        )
    }

    public static func captureTmuxScrollback(
        tmuxExecutable: URL,
        config: CoreTmuxConfig,
        sessionID: UUID,
        maxBytes: UInt32? = nil
    ) -> Data? {
        FlotillaCore.captureTmuxScrollback(
            tmuxExecutable: tmuxExecutable.path,
            config: config.ffi,
            sessionId: sessionID.uuidString,
            maxBytes: maxBytes
        )
    }
}
