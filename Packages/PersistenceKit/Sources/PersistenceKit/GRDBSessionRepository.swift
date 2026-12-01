import Foundation
import FlotillaCore
import SessionKit

public extension SessionKit.SessionStatus {
    static func parseLegacy(rawValue: String) -> SessionKit.SessionStatus? {
        switch rawValue {
        case "idle", "finished", "ready": .readyForReview
        default: SessionKit.SessionStatus(rawValue: rawValue)
        }
    }
}

/// Thin Swift `SessionRepository` adapter over the Rust `CoreSessionStore`.
public final class GRDBSessionRepository: SessionRepository, @unchecked Sendable {
    private let bridge: RustSessionRepositoryBridge
    public let recoveredFromCorruption: Bool

    public init(path: URL) throws {
        let store = try RustSessionRepositoryBridge(path: path)
        self.bridge = store
        self.recoveredFromCorruption = store.recoveredFromCorruption
    }

    public init() throws {
        let store = try RustSessionRepositoryBridge()
        self.bridge = store
        self.recoveredFromCorruption = store.recoveredFromCorruption
    }

    public static func isCorruptionError(_ error: Error) -> Bool {
        CoreStoreBridge.isCorruptionError(error)
    }

    public static func decodeCustomKanbanColumns(_ json: String) -> [KanbanColumn] {
        CoreStoreBridge.decodeKanbanCustomColumns(json)
    }

    public static func migrateDatabase(at path: URL, upTo stopAfter: String? = nil) throws {
        try CoreStoreBridge.migrateDatabase(at: path, upTo: stopAfter)
    }

    public func loadAll() throws -> (projects: [Project], sessions: [Session]) {
        try bridge.loadAll()
    }

    public func loadScrollback(sessionID: UUID) -> Data? {
        bridge.loadScrollback(sessionID: sessionID)
    }

    public func updateScrollback(sessionID: UUID, scrollback: Data) throws {
        try bridge.updateScrollback(sessionID: sessionID, scrollback: scrollback)
    }

    public func save(_ project: Project) throws {
        try bridge.save(project)
    }

    public func save(_ session: Session) throws {
        try bridge.save(session)
    }

    public func save(_ sessions: [Session]) throws {
        try bridge.save(sessions)
    }

    public func delete(sessionID: UUID) throws {
        try bridge.delete(sessionID: sessionID)
    }

    public func delete(projectID: UUID) throws {
        try bridge.delete(projectID: projectID)
    }

    public func loadKanbanBoards() throws -> [KanbanBoard] {
        try bridge.loadKanbanBoards()
    }

    public func loadKanbanBoard(id: UUID) throws -> KanbanBoard? {
        try bridge.loadKanbanBoard(id: id)
    }

    public func loadKanbanBoard(forProject projectID: UUID?) throws -> KanbanBoard? {
        try bridge.loadKanbanBoard(forProject: projectID)
    }

    public func saveKanbanBoard(_ board: KanbanBoard) throws {
        try bridge.saveKanbanBoard(board)
    }

    public func deleteKanbanBoard(id: UUID) throws {
        try bridge.deleteKanbanBoard(id: id)
    }

    public func getOrCreateDefaultKanbanBoard(forProject projectID: UUID?, name: String) throws -> KanbanBoard {
        if let existing = try loadKanbanBoard(forProject: projectID) {
            return existing
        }
        let board = KanbanBoard(
            projectID: projectID,
            name: name,
            columnMode: .status,
            customColumns: KanbanColumn.defaultStatusColumns()
        )
        try saveKanbanBoard(board)
        return board
    }

    public func loadReviewComments(sessionID: UUID) throws -> [ReviewComment] {
        try bridge.loadReviewComments(sessionID: sessionID)
    }

    public func saveReviewComment(_ comment: ReviewComment) throws {
        try bridge.saveReviewComment(comment)
    }

    public func markReviewCommentsSent(sessionID: UUID, commentIDs: Set<UUID>, at date: Date) throws {
        try bridge.markReviewCommentsSent(sessionID: sessionID, commentIDs: commentIDs, at: date)
    }

    public func deleteReviewComment(id: UUID) throws {
        try bridge.deleteReviewComment(id: id)
    }

    public func deleteReviewComments(sessionID: UUID) throws {
        try bridge.deleteReviewComments(sessionID: sessionID)
    }

    public func loadReviewedFiles(sessionID: UUID) throws -> [ReviewedFile] {
        try bridge.loadReviewedFiles(sessionID: sessionID)
    }

    public func saveReviewedFile(_ file: ReviewedFile) throws {
        try bridge.saveReviewedFile(file)
    }

    public func deleteReviewedFile(sessionID: UUID, scope: ReviewScope, filePath: String) throws {
        try bridge.deleteReviewedFile(sessionID: sessionID, scope: scope, filePath: filePath)
    }

    public func saveAttributionSession(_ snapshot: AttributionSessionSnapshot) throws {
        try bridge.saveAttributionSession(snapshot)
    }

    public func loadAttributionSessions(repositoryKey: String) throws -> [AttributionSessionSnapshot] {
        try bridge.loadAttributionSessions(repositoryKey: repositoryKey)
    }

    public func saveAttributedCommits(_ commits: [AttributedCommit], links: [AttributedCommitLink]) throws {
        try bridge.saveAttributedCommits(commits, links: links)
    }

    public func loadAttributedCommits(repositoryKey: String) throws -> [AttributedCommit] {
        try bridge.loadAttributedCommits(repositoryKey: repositoryKey)
    }

    public func loadAttributedCommitLinks(repositoryKey: String) throws -> [AttributedCommitLink] {
        try bridge.loadAttributedCommitLinks(repositoryKey: repositoryKey)
    }

    public func saveAttributedCommitLinks(_ links: [AttributedCommitLink]) throws {
        try bridge.saveAttributedCommitLinks(links)
    }

    public func deleteAllCommitAttribution() throws {
        try bridge.deleteAllCommitAttribution()
    }
}
