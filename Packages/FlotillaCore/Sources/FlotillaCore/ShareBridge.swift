import Foundation
import SessionKit

// Swift conveniences over the core's session sharing types
// (`core/flotilla-core/src/share/`). The format, redaction and git plumbing
// live in Rust; the Mac only presents them.

/// The generated `ShareError` describes itself with `String(reflecting:)`;
/// this carries just the core's message.
public struct ShareFailure: LocalizedError, Equatable, Sendable {
    public let message: String
    public init(_ message: String) { self.message = message }
    public var errorDescription: String? { message }
}

/// Runs a core sharing call, surfacing its error as a readable `ShareFailure`.
public func withShareErrors<T>(_ body: () throws -> T) throws -> T {
    do {
        return try body()
    } catch let ShareError.Failed(message) {
        throw ShareFailure(message)
    }
}

extension ShareManifest {
    public var sharedAt: Date { Date(timeIntervalSince1970: TimeInterval(sharedAtUnixMs) / 1000) }
    /// Only the major version matters: `flotilla-share/1.x` adds fields an older reader ignores.
    public var isSupported: Bool { format == "flotilla-share/1" || format.hasPrefix("flotilla-share/1.") }
}

extension ShareSessionInfo {
    public var swiftAgent: SessionKit.AgentKind { agent.swift }
    public var createdAt: Date { Date(timeIntervalSince1970: TimeInterval(createdAtUnixMs) / 1000) }
}

extension ShareListing: Identifiable {
    public var id: String { share.remoteRef }
    public var canOpen: Bool { manifest?.isSupported == true && problem == nil }
}

extension FetchedShare: Identifiable {
    public var id: String { remoteRef }
}
