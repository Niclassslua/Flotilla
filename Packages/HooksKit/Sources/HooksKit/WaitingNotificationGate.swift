import FlotillaCore
import Foundation
import SessionKit

/// Fires only on a rising edge into `.waitingForInput`, backed by the Rust core.
public final class WaitingNotificationGate: @unchecked Sendable {
    private let core = CoreWaitingNotificationGate()

    public init() {}

    public func shouldNotify(for status: SessionKit.SessionStatus) -> Bool {
        core.shouldNotify(for: status)
    }
}
