import Foundation
import SessionKit
import ProcessKit

/// The slice of `SessionProcessManager` that relaunching a session needs.
///
/// It exists so `HandoffService` can be tested without standing up a real
/// process manager, tmux probe and PTY factory to assert something as simple
/// as "the source was killed before the destination started". `SessionProcessManager`
/// is otherwise the one collaborator in the app layer with no protocol seam,
/// and this is deliberately the narrowest one that does the job rather than an
/// interface over the whole class.
@MainActor
protocol SessionProcessStarting: AnyObject {
    /// Launches `session` under the agent it currently names.
    func startSession(_ session: Session, deliverGoal: Bool) async throws

    /// Stops the client and any server-side pane before reusing its name.
    func terminate(sessionID: UUID, includingDetached: Bool) async -> Bool
}

extension SessionProcessManager: SessionProcessStarting {
    func startSession(_ session: Session, deliverGoal: Bool) async throws {
        try await start(session: session, deliverGoal: deliverGoal)
    }
}
