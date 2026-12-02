import Foundation
import SessionKit

/// Starts and stops an agent when a handoff replaces the process for a session.
@MainActor
protocol SessionProcessStarting: AnyObject {
    /// Launches `session` under the agent it currently names.
    func startSession(_ session: Session, deliverGoal: Bool) async throws

    /// Stops the client and any server-side pane before reusing its name.
    func terminate(sessionID: UUID, includingDetached: Bool) async -> Bool
}

/// Used only for demo/in-memory `AppStore` instances that have no `CorePilotDriver`.
@MainActor
final class NoOpSessionProcessStarter: SessionProcessStarting {
    func startSession(_ session: Session, deliverGoal: Bool) async throws {}
    func terminate(sessionID: UUID, includingDetached: Bool) async -> Bool { true }
}

enum MessageDeliveryError: LocalizedError, Equatable {
    case emptyMessage
    case noLiveProcess
    case reliableTransportUnavailable

    var errorDescription: String? {
        switch self {
        case .emptyMessage: "The review message is empty."
        case .noLiveProcess: "The session has no running agent."
        case .reliableTransportUnavailable: "Reliable message delivery requires a tmux-backed session."
        }
    }
}
