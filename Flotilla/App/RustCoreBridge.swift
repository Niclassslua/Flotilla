// Kept out of the files that use SessionKit's types: FlotillaCore defines
// twins of them (SessionStatus, AgentKind, …), so importing both makes those
// names ambiguous. Route Rust-backed pieces through this file instead.
import FlotillaCore
import SessionKit

extension SessionStatusMachine {
    /// Legality decided by the Rust core (docs/rust-core.md, M1).
    static let rustCore = SessionStatusMachine.core
}
