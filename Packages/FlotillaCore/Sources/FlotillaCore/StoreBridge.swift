import Foundation
import SessionKit

public enum CoreStoreBridge {
    private static func millis(from date: Date) -> Int64 {
        Int64((date.timeIntervalSince1970 * 1000.0).rounded())
    }

    private static func date(fromMillis ms: Int64) -> Date {
        Date(timeIntervalSince1970: Double(ms) / 1000.0)
    }

    /// B17: Only SQLite corruption codes (`SQLITE_CORRUPT`=11, `SQLITE_NOTADB`=26)
    /// from SQLite / CoreSessionStore errors trigger database recovery — never
    /// POSIX/IO errors (`EAGAIN`, `ETXTBSY`, `SQLITE_CANTOPEN`) or arbitrary messages.
    public static func isCorruptionError(_ error: Error) -> Bool {
        if let storeError = error as? StoreError {
            return matchesCaseCorruption(storeError)
        }
        let ns = error as NSError
        let domain = ns.domain.lowercased()
        let isSQLiteDomain = domain == "sqlite" || domain.contains("sqlite") || domain.contains("grdb")
        guard isSQLiteDomain else { return false }
        return isSqliteCorruptionErrorCode(code: Int32(ns.code))
    }

    private static func matchesCaseCorruption(_ error: StoreError) -> Bool {
        if case .Corruption = error { return true }
        return false
    }

    public static func migrateDatabase(at path: URL, upTo stopAfter: String? = nil) throws {
        try migrateSessionDatabaseUpToFfi(path: path.path, stopAfter: stopAfter)
    }

    public static func decodeKanbanCustomColumns(_ json: String) -> [SessionKit.KanbanColumn] {
        decodeKanbanCustomColumnsFfi(json: json).compactMap(toDomainColumn)
    }

    // MARK: - Domain <-> FFI Record Mapping

    public static func toRecord(_ project: Project) -> CoreProjectRecord {
        let icon: CoreProjectIcon? = switch project.icon {
        case .symbol(let name): .symbol(name: name)
        case .emoji(let value): .emoji(value: value)
        case .custom(let data): .custom(data: data)
        case nil: nil
        }
        return CoreProjectRecord(
            id: project.id.uuidString,
            name: project.name,
            rootPath: project.rootPath.path,
            icon: icon,
            accentColor: project.accentColor,
            isCollaborative: project.isCollaborative
        )
    }

    public static func toDomain(_ record: CoreProjectRecord) -> Project? {
        guard let id = UUID(uuidString: record.id) else { return nil }
        let icon: ProjectIcon? = switch record.icon {
        case .symbol(let name): .symbol(name: name)
        case .emoji(let value): .emoji(value)
        case .custom(let data): .custom(data: data)
        case nil: nil
        }
        return Project(
            id: id,
            name: record.name,
            rootPath: URL(fileURLWithPath: record.rootPath),
            icon: icon,
            accentColor: record.accentColor,
            isCollaborative: record.isCollaborative
        )
    }

    public static func toRecord(_ session: Session) -> CoreSessionRecord {
        CoreSessionRecord(
            id: session.id.uuidString,
            title: session.title,
            goal: session.goal,
            agent: session.agent.ffi,
            model: session.model,
            effort: session.effort.map { e in
                switch e {
                case .off: return .off
                case .minimal: return .minimal
                case .low: return .low
                case .medium: return .medium
                case .high: return .high
                case .xhigh: return .xhigh
                case .max: return .max
                case .ultra: return .ultra
                }
            },
            projectId: session.projectID?.uuidString,
            workingDirectory: session.workingDirectory.path,
            worktree: session.worktree.map {
                CoreWorktreeRecord(
                    branchName: $0.branchName,
                    worktreePath: $0.worktreePath.path,
                    baseCheckoutPath: $0.baseCheckoutPath.path
                )
            },
            status: session.status.map { s in
                switch s {
                case .working: return .working
                case .waitingForInput: return .waitingForInput
                case .readyForReview: return .readyForReview
                case .crashed: return .crashed
                }
            },
            waitingReason: session.waitingReason.map { r in
                switch r {
                case .permission: return .permission
                case .question: return .question
                case .planApproval: return .planApproval
                case .ci: return .ci
                }
            },
            statusChangedAtUnixMs: session.statusChangedAt.map(millis),
            kanbanColumnId: session.kanbanColumnID?.uuidString,
            workflowStage: session.workflowStage?.rawValue,
            startingMode: session.startingMode == .act ? .act : .plan,
            agentSessionId: session.agentSessionID,
            nativeTranscriptPath: session.nativeTranscriptPath?.path,
            pendingHandoff: session.pendingHandoff.map {
                CorePendingHandoffRecord(
                    sourceAgent: $0.sourceAgent.ffi,
                    sourceSessionId: $0.sourceSessionID,
                    sourceTranscriptPath: $0.sourceTranscriptPath.path,
                    sourceModel: $0.sourceModel,
                    sourceEffort: $0.sourceEffort.map { e in
                        switch e {
                        case .off: return .off
                        case .minimal: return .minimal
                        case .low: return .low
                        case .medium: return .medium
                        case .high: return .high
                        case .xhigh: return .xhigh
                        case .max: return .max
                        case .ultra: return .ultra
                        }
                    },
                    startedAtUnixMs: millis(from: $0.startedAt)
                )
            },
            linkedIssue: session.linkedIssue.map {
                CoreIssueLinkRecord(
                    number: Int64($0.number),
                    title: $0.title,
                    url: $0.url.absoluteString
                )
            },
            share: session.share.map(toRecord),
            sharedFrom: session.sharedFrom.map(toRecord),
            sharePromptDismissedPr: session.sharePromptDismissedPR.map(Int64.init),
            terminalScrollback: session.terminalScrollback,
            createdAtUnixMs: millis(from: session.createdAt),
            lastActiveAtUnixMs: millis(from: session.lastActiveAt),
            isUnreadable: session.isUnreadable,
            unreadableReason: session.unreadableReason
        )
    }

    public static func toDomain(_ record: CoreSessionRecord) -> Session? {
        guard let id = UUID(uuidString: record.id) else { return nil }
        let agent: SessionKit.AgentKind = switch record.agent {
        case .claudeCode: .claudeCode
        case .codexCli: .codexCLI
        case .openCode: .openCode
        case .antigravity: .antigravity
        case .cursorAgent: .cursorAgent
        case .pi: .pi
        }
        let effort: SessionKit.AgentEffort? = record.effort.map { e in
            switch e {
            case .off: return .off
            case .minimal: return .minimal
            case .low: return .low
            case .medium: return .medium
            case .high: return .high
            case .xhigh: return .xhigh
            case .max: return .max
            case .ultra: return .ultra
            }
        }
        return Session(
            id: id,
            title: record.title,
            goal: record.goal,
            agent: agent,
            model: record.model,
            effort: effort,
            projectID: record.projectId.flatMap(UUID.init(uuidString:)),
            workingDirectory: URL(fileURLWithPath: record.workingDirectory),
            worktree: record.worktree.map {
                WorktreeInfo(
                    branchName: $0.branchName,
                    worktreePath: URL(fileURLWithPath: $0.worktreePath),
                    baseCheckoutPath: URL(fileURLWithPath: $0.baseCheckoutPath)
                )
            },
            status: record.status.map { s in
                switch s {
                case .working: return .working
                case .waitingForInput: return .waitingForInput
                case .readyForReview: return .readyForReview
                case .crashed: return .crashed
                }
            },
            waitingReason: record.waitingReason.map { r in
                switch r {
                case .permission: return .permission
                case .question: return .question
                case .planApproval: return .planApproval
                case .ci: return .ci
                }
            },
            statusChangedAt: record.statusChangedAtUnixMs.map(date(fromMillis:)),
            kanbanColumnID: record.kanbanColumnId.flatMap(UUID.init(uuidString:)),
            workflowStage: record.workflowStage.flatMap(WorkflowStage.init(rawValue:)),
            startingMode: record.startingMode == .act ? .act : .plan,
            agentSessionID: record.agentSessionId,
            nativeTranscriptPath: record.nativeTranscriptPath.map { URL(fileURLWithPath: $0) },
            pendingHandoff: record.pendingHandoff.map {
                let sourceAgent: SessionKit.AgentKind = switch $0.sourceAgent {
                case .claudeCode: .claudeCode
                case .codexCli: .codexCLI
                case .openCode: .openCode
                case .antigravity: .antigravity
                case .cursorAgent: .cursorAgent
                case .pi: .pi
                }
                let sourceEffort: SessionKit.AgentEffort? = $0.sourceEffort.map { e in
                    switch e {
                    case .off: return .off
                    case .minimal: return .minimal
                    case .low: return .low
                    case .medium: return .medium
                    case .high: return .high
                    case .xhigh: return .xhigh
                    case .max: return .max
                    case .ultra: return .ultra
                    }
                }
                return PendingHandoff(
                    sourceAgent: sourceAgent,
                    sourceSessionID: $0.sourceSessionId,
                    sourceTranscriptPath: URL(fileURLWithPath: $0.sourceTranscriptPath),
                    sourceModel: $0.sourceModel,
                    sourceEffort: sourceEffort,
                    startedAt: date(fromMillis: $0.startedAtUnixMs)
                )
            },
            linkedIssue: record.linkedIssue.flatMap {
                guard let url = URL(string: $0.url) else { return nil }
                return IssueLink(number: Int($0.number), title: $0.title, url: url)
            },
            share: record.share.map(toDomain),
            sharedFrom: record.sharedFrom.map(toDomain),
            sharePromptDismissedPR: record.sharePromptDismissedPr.map(Int.init),
            terminalScrollback: record.terminalScrollback,
            createdAt: date(fromMillis: record.createdAtUnixMs),
            lastActiveAt: date(fromMillis: record.lastActiveAtUnixMs),
            isUnreadable: record.isUnreadable,
            unreadableReason: record.unreadableReason
        )
    }

    public static func toRecord(_ share: SessionShare) -> CoreSessionShareRecord {
        CoreSessionShareRecord(
            shareId: share.shareID, refName: share.refName, lastSnapshotSha: share.lastSnapshotSHA,
            sharedAtUnixMs: millis(from: share.sharedAt),
            pullRequest: share.pullRequest.map(Int64.init), commentId: share.commentID.map(Int64.init)
        )
    }

    public static func toDomain(_ record: CoreSessionShareRecord) -> SessionShare {
        SessionShare(
            shareID: record.shareId, refName: record.refName, lastSnapshotSHA: record.lastSnapshotSha,
            sharedAt: date(fromMillis: record.sharedAtUnixMs),
            pullRequest: record.pullRequest.map(Int.init), commentID: record.commentId.map(Int.init)
        )
    }

    public static func toRecord(_ origin: ShareOrigin) -> CoreShareOriginRecord {
        CoreShareOriginRecord(
            senderLogin: origin.senderLogin, refName: origin.refName, snapshotSha: origin.snapshotSHA,
            sharedAtUnixMs: millis(from: origin.sharedAt), sourceAgent: origin.sourceAgent.ffi
        )
    }

    public static func toDomain(_ record: CoreShareOriginRecord) -> ShareOrigin {
        ShareOrigin(
            senderLogin: record.senderLogin, refName: record.refName, snapshotSHA: record.snapshotSha,
            sharedAt: date(fromMillis: record.sharedAtUnixMs), sourceAgent: record.sourceAgent.swift
        )
    }

    static func toDomainColumn(_ col: CoreKanbanColumnRecord) -> KanbanColumn? {
        guard let id = UUID(uuidString: col.id) else { return nil }
        return KanbanColumn(
            id: id,
            title: col.title,
            order: Int(col.order),
            statusFilter: col.statusFilter.map { s in
                switch s {
                case .working: return .working
                case .waitingForInput: return .waitingForInput
                case .readyForReview: return .readyForReview
                case .crashed: return .crashed
                }
            },
            agentFilter: col.agentFilter.map(SessionKit.AgentKind.init),
            workflowStageFilter: col.workflowStageFilter.flatMap(WorkflowStage.init(rawValue:)),
            color: col.color
        )
    }

    static func toRecord(_ board: KanbanBoard) -> CoreKanbanBoardRecord {
        CoreKanbanBoardRecord(
            id: board.id.uuidString,
            projectId: board.projectID?.uuidString,
            name: board.name,
            columnMode: board.columnMode.rawValue,
            customColumns: board.customColumns.map {
                CoreKanbanColumnRecord(
                    id: $0.id.uuidString,
                    title: $0.title,
                    order: Int64($0.order),
                    statusFilter: $0.statusFilter.map { s in
                        switch s {
                        case .working: return .working
                        case .waitingForInput: return .waitingForInput
                        case .readyForReview: return .readyForReview
                        case .crashed: return .crashed
                        }
                    },
                    agentFilter: $0.agentFilter.map(FlotillaCore.AgentKind.init),
                    workflowStageFilter: $0.workflowStageFilter?.rawValue,
                    color: $0.color
                )
            },
            cardOrder: board.cardOrder.mapValues(Int64.init),
            updatedAtUnixMs: millis(from: board.updatedAt)
        )
    }

    static func toDomain(_ board: CoreKanbanBoardRecord) -> KanbanBoard? {
        guard let id = UUID(uuidString: board.id),
              let mode = KanbanColumnMode(rawValue: board.columnMode) else { return nil }
        return KanbanBoard(
            id: id,
            projectID: board.projectId.flatMap(UUID.init(uuidString:)),
            name: board.name,
            columnMode: mode,
            customColumns: board.customColumns.compactMap(toDomainColumn),
            cardOrder: board.cardOrder.mapValues(Int.init),
            updatedAt: date(fromMillis: board.updatedAtUnixMs)
        )
    }

    static func toRecord(_ comment: ReviewComment) -> CoreReviewCommentRecord {
        CoreReviewCommentRecord(
            id: comment.id.uuidString,
            sessionId: comment.sessionID.uuidString,
            filePath: comment.filePath,
            anchorSide: comment.anchor.side?.rawValue,
            anchorLine: comment.anchor.lineNumber.map(Int64.init),
            body: comment.body,
            createdAtUnixMs: millis(from: comment.createdAt),
            updatedAtUnixMs: millis(from: comment.updatedAt),
            sentAtUnixMs: comment.sentAt.map(millis)
        )
    }

    static func toDomain(_ record: CoreReviewCommentRecord) -> ReviewComment? {
        guard let id = UUID(uuidString: record.id),
              let sessionID = UUID(uuidString: record.sessionId) else { return nil }
        let anchor: ReviewCommentAnchor
        if let rawSide = record.anchorSide, let line = record.anchorLine {
            guard let side = ReviewSide(rawValue: rawSide) else { return nil }
            anchor = .line(side: side, number: Int(line))
        } else {
            anchor = .file
        }
        return ReviewComment(
            id: id,
            sessionID: sessionID,
            filePath: record.filePath,
            anchor: anchor,
            body: record.body,
            createdAt: date(fromMillis: record.createdAtUnixMs),
            updatedAt: date(fromMillis: record.updatedAtUnixMs),
            sentAt: record.sentAtUnixMs.map(date(fromMillis:))
        )
    }

    static func toRecord(_ file: ReviewedFile) -> CoreReviewedFileRecord {
        CoreReviewedFileRecord(
            sessionId: file.sessionID.uuidString,
            scope: file.scope.rawValue,
            filePath: file.filePath,
            diffFingerprint: file.diffFingerprint,
            viewedAtUnixMs: millis(from: file.viewedAt)
        )
    }

    static func toDomain(_ record: CoreReviewedFileRecord) -> ReviewedFile? {
        guard let sessionID = UUID(uuidString: record.sessionId),
              let scope = ReviewScope(rawValue: record.scope) else { return nil }
        return ReviewedFile(
            sessionID: sessionID,
            scope: scope,
            filePath: record.filePath,
            diffFingerprint: record.diffFingerprint,
            viewedAt: date(fromMillis: record.viewedAtUnixMs)
        )
    }

    static func toRecord(_ snap: AttributionSessionSnapshot) -> CoreAttributionSessionRecord {
        CoreAttributionSessionRecord(
            sessionId: snap.sessionID.uuidString,
            projectId: snap.projectID?.uuidString,
            repositoryKey: snap.repositoryKey,
            agent: FlotillaCore.AgentKind(snap.agent),
            model: snap.model,
            title: snap.title,
            prompt: snap.prompt,
            combinedPatchId: snap.combinedPatchID,
            createdAtUnixMs: millis(from: snap.createdAt)
        )
    }

    static func toDomain(_ record: CoreAttributionSessionRecord) -> AttributionSessionSnapshot? {
        guard let sessionID = UUID(uuidString: record.sessionId) else { return nil }
        return AttributionSessionSnapshot(
            sessionID: sessionID,
            projectID: record.projectId.flatMap(UUID.init(uuidString:)),
            repositoryKey: record.repositoryKey,
            agent: SessionKit.AgentKind(record.agent),
            model: record.model,
            title: record.title,
            prompt: record.prompt,
            combinedPatchID: record.combinedPatchId,
            createdAt: date(fromMillis: record.createdAtUnixMs)
        )
    }

    static func toRecord(_ commit: AttributedCommit) -> CoreAttributedCommitRecord {
        CoreAttributedCommitRecord(
            id: commit.id.uuidString,
            sessionId: commit.sessionID.uuidString,
            repositoryKey: commit.repositoryKey,
            authorEmail: commit.authorEmail,
            authorTime: Int64(commit.authorTime),
            patchId: commit.patchID,
            originalSha: commit.originalSHA,
            agent: FlotillaCore.AgentKind(commit.agent),
            model: commit.model,
            recordedAtUnixMs: millis(from: commit.recordedAt)
        )
    }

    static func toDomain(_ record: CoreAttributedCommitRecord) -> AttributedCommit? {
        guard let id = UUID(uuidString: record.id),
              let sessionID = UUID(uuidString: record.sessionId) else { return nil }
        return AttributedCommit(
            id: id,
            sessionID: sessionID,
            repositoryKey: record.repositoryKey,
            authorEmail: record.authorEmail,
            authorTime: Int(record.authorTime),
            patchID: record.patchId,
            originalSHA: record.originalSha,
            agent: SessionKit.AgentKind(record.agent),
            model: record.model,
            recordedAt: date(fromMillis: record.recordedAtUnixMs)
        )
    }

    static func toRecord(_ link: AttributedCommitLink) -> CoreAttributedCommitLinkRecord {
        CoreAttributedCommitLinkRecord(
            commitId: link.commitID.uuidString,
            sha: link.sha,
            source: link.source.rawValue,
            verifiedAtUnixMs: millis(from: link.verifiedAt)
        )
    }

    static func toDomain(_ record: CoreAttributedCommitLinkRecord) -> AttributedCommitLink? {
        guard let commitID = UUID(uuidString: record.commitId),
              let source = AttributedCommitLinkSource(rawValue: record.source) else { return nil }
        return AttributedCommitLink(
            commitID: commitID,
            sha: record.sha,
            source: source,
            verifiedAt: date(fromMillis: record.verifiedAtUnixMs)
        )
    }
}

public final class RustSessionRepositoryBridge: @unchecked Sendable {
    private let core: CoreSessionStore

    public var recoveredFromCorruption: Bool { core.recoveredFromCorruption() }

    public init(path: URL) throws {
        core = try CoreSessionStore.open(path: path.path)
    }

    public init() throws {
        core = try CoreSessionStore.openInMemory()
    }

    public func loadAll() throws -> (projects: [Project], sessions: [Session]) {
        let all = try core.loadAll()
        return (all.projects.compactMap(CoreStoreBridge.toDomain), all.sessions.compactMap(CoreStoreBridge.toDomain))
    }

    public func loadScrollback(sessionID: UUID) -> Data? {
        core.loadScrollback(sessionId: sessionID.uuidString)
    }

    public func updateScrollback(sessionID: UUID, scrollback: Data) throws {
        try core.updateScrollback(sessionId: sessionID.uuidString, scrollback: scrollback)
    }

    public func save(_ project: Project) throws {
        try core.saveProject(project: CoreStoreBridge.toRecord(project))
    }

    public func save(_ session: Session) throws {
        try core.saveSession(session: CoreStoreBridge.toRecord(session))
    }

    public func save(_ sessions: [Session]) throws {
        try core.saveSessions(sessions: sessions.map(CoreStoreBridge.toRecord))
    }

    public func delete(sessionID: UUID) throws {
        try core.deleteSession(sessionId: sessionID.uuidString)
    }

    public func delete(projectID: UUID) throws {
        try core.deleteProject(projectId: projectID.uuidString)
    }

    public func loadKanbanBoards() throws -> [KanbanBoard] {
        try core.loadKanbanBoards().compactMap(CoreStoreBridge.toDomain)
    }

    public func loadKanbanBoard(id: UUID) throws -> KanbanBoard? {
        try core.loadKanbanBoard(id: id.uuidString).flatMap(CoreStoreBridge.toDomain)
    }

    public func loadKanbanBoard(forProject projectID: UUID?) throws -> KanbanBoard? {
        try core.loadKanbanBoardForProject(projectId: projectID?.uuidString).flatMap(CoreStoreBridge.toDomain)
    }

    public func saveKanbanBoard(_ board: KanbanBoard) throws {
        var b = board
        b.updatedAt = Date()
        try core.saveKanbanBoard(board: CoreStoreBridge.toRecord(b))
    }

    public func deleteKanbanBoard(id: UUID) throws {
        try core.deleteKanbanBoard(id: id.uuidString)
    }

    public func loadReviewComments(sessionID: UUID) throws -> [ReviewComment] {
        try core.loadReviewComments(sessionId: sessionID.uuidString).compactMap(CoreStoreBridge.toDomain)
    }

    public func saveReviewComment(_ comment: ReviewComment) throws {
        try core.saveReviewComment(comment: CoreStoreBridge.toRecord(comment))
    }

    public func markReviewCommentsSent(sessionID: UUID, commentIDs: Set<UUID>, at date: Date) throws {
        try core.markReviewCommentsSent(
            sessionId: sessionID.uuidString,
            commentIds: commentIDs.map(\.uuidString),
            sentAtUnixMs: Int64((date.timeIntervalSince1970 * 1000.0).rounded())
        )
    }

    public func deleteReviewComment(id: UUID) throws {
        try core.deleteReviewComment(id: id.uuidString)
    }

    public func deleteReviewComments(sessionID: UUID) throws {
        try core.deleteReviewComments(sessionId: sessionID.uuidString)
    }

    public func loadReviewedFiles(sessionID: UUID) throws -> [ReviewedFile] {
        try core.loadReviewedFiles(sessionId: sessionID.uuidString).compactMap(CoreStoreBridge.toDomain)
    }

    public func saveReviewedFile(_ file: ReviewedFile) throws {
        try core.saveReviewedFile(file: CoreStoreBridge.toRecord(file))
    }

    public func deleteReviewedFile(sessionID: UUID, scope: ReviewScope, filePath: String) throws {
        try core.deleteReviewedFile(sessionId: sessionID.uuidString, scope: scope.rawValue, filePath: filePath)
    }

    public func saveAttributionSession(_ snapshot: AttributionSessionSnapshot) throws {
        try core.saveAttributionSession(snapshot: CoreStoreBridge.toRecord(snapshot))
    }

    public func loadAttributionSessions(repositoryKey: String) throws -> [AttributionSessionSnapshot] {
        try core.loadAttributionSessions(repositoryKey: repositoryKey).compactMap(CoreStoreBridge.toDomain)
    }

    public func saveAttributedCommits(_ commits: [AttributedCommit], links: [AttributedCommitLink]) throws {
        try core.saveAttributedCommits(
            commits: commits.map(CoreStoreBridge.toRecord),
            links: links.map(CoreStoreBridge.toRecord)
        )
    }

    public func loadAttributedCommits(repositoryKey: String) throws -> [AttributedCommit] {
        try core.loadAttributedCommits(repositoryKey: repositoryKey).compactMap(CoreStoreBridge.toDomain)
    }

    public func loadAttributedCommitLinks(repositoryKey: String) throws -> [AttributedCommitLink] {
        try core.loadAttributedCommitLinks(repositoryKey: repositoryKey).compactMap(CoreStoreBridge.toDomain)
    }

    public func saveAttributedCommitLinks(_ links: [AttributedCommitLink]) throws {
        try core.saveAttributedCommitLinks(links: links.map(CoreStoreBridge.toRecord))
    }

    public func deleteAllCommitAttribution() throws {
        try core.deleteAllCommitAttribution()
    }
}

public final class RustPermissionLogStoreBridge: @unchecked Sendable {
    private let core: CorePermissionLogStore

    public init(path: URL) throws {
        core = try CorePermissionLogStore.open(path: path.path)
    }

    public init() throws {
        core = try CorePermissionLogStore.openInMemory()
    }

    public func record(sessionID: String, agent: String, tool: String, pattern: String, at date: Date) throws {
        try core.record(
            sessionId: sessionID,
            agent: agent,
            tool: tool,
            pattern: pattern,
            atUnixMs: Int64((date.timeIntervalSince1970 * 1000.0).rounded())
        )
    }

    public func topPatterns(since: Date, agent: String?, sessionIDs: [String]?, limit: Int) throws -> [(pattern: String, tool: String, count: Int)] {
        try core.topPatterns(
            sinceUnixMs: Int64((since.timeIntervalSince1970 * 1000.0).rounded()),
            agent: agent,
            sessionIds: sessionIDs,
            limit: Int64(limit)
        ).map { ($0.pattern, $0.tool, Int($0.count)) }
    }

    public func pruneExpired(now: Date) throws {
        try core.pruneExpired(nowUnixMs: Int64((now.timeIntervalSince1970 * 1000.0).rounded()))
    }
}
