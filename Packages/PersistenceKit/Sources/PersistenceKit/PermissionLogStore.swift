import Foundation
import FlotillaCore

/// A count for one pattern, aggregated over a window — what Home's Top
/// permissions widget renders directly.
public struct PermissionPatternCount: Sendable, Equatable {
    public var pattern: String
    public var tool: String
    public var count: Int

    public init(pattern: String, tool: String, count: Int) {
        self.pattern = pattern
        self.tool = tool
        self.count = count
    }
}

/// Thin Swift adapter over Rust `CorePermissionLogStore`.
public final class PermissionLogStore: @unchecked Sendable {
    private let bridge: RustPermissionLogStoreBridge

    public static let retention: TimeInterval = 30 * 24 * 60 * 60

    public init(path: URL) throws {
        bridge = try RustPermissionLogStoreBridge(path: path)
    }

    public init() throws {
        bridge = try RustPermissionLogStoreBridge()
    }

    public func record(sessionID: String, agent: String, tool: String, pattern: String, at date: Date = .now) throws {
        try bridge.record(sessionID: sessionID, agent: agent, tool: tool, pattern: pattern, at: date)
    }

    public func topPatterns(since: Date, agent: String? = nil, sessionIDs: [String]? = nil, limit: Int = 10) throws -> [PermissionPatternCount] {
        try bridge.topPatterns(since: since, agent: agent, sessionIDs: sessionIDs, limit: limit)
            .map { PermissionPatternCount(pattern: $0.pattern, tool: $0.tool, count: $0.count) }
    }

    public func pruneExpired(now: Date = .now) throws {
        try bridge.pruneExpired(now: now)
    }
}
