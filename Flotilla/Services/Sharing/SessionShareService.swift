import Foundation
import SessionKit
import GitKit
import TranscriptKit
import FlotillaCore

/// The core's share types, visible app-wide without importing FlotillaCore
/// (whose generated names clash with SessionKit's).
typealias ShareManifest = FlotillaCore.ShareManifest
typealias FetchedShare = FlotillaCore.FetchedShare

/// The sender's side of session sharing, over the core's `ShareService`
/// (`core/flotilla-core/src/share/service.rs`). No persistence of its own:
/// returns what changed and lets `AppStore` save it. See `docs/session-sharing.md`.
@MainActor
final class SessionShareService {
    /// Everything the Share sheet shows, computed before anything leaves the
    /// Mac. Publishing it is a separate step so the user sees what goes out.
    struct Draft: Identifiable, Sendable {
        struct Hit: Identifiable, Sendable {
            let id: Int
            let rule: String
            let context: String
        }

        let id = UUID()
        let core: ShareDraft
        let session: SessionKit.Session
        let entries: [TranscriptKit.CanonicalEntry]
        let hits: [Hit]

        var shareID: String { core.shareId }
        var refName: String { core.refName }
        var login: String { core.login }
        var repository: String { core.repository }
        var slicedAtCompaction: Bool { core.slicedAtCompaction }
        var headBranch: String { core.headBranch }
        var uncommittedFileCount: Int { Int(core.uncommittedFileCount) }
        var pullRequest: Int? { core.pullRequest.map(Int.init) }
        var pullRequestChoices: [GitKit.GhPullRequestSummary] {
            core.pullRequestChoices.map { .init(number: Int($0.number), title: $0.title, headRefName: $0.headRefName) }
        }
        var visibility: RepositoryVisibility? { core.visibility.flatMap(RepositoryVisibility.init(rawValue:)) }
        var warnings: [String] { core.warnings }
        var isUpdate: Bool { session.share != nil }
        var userTurns: Int { entries.filter { if case .userMessage = $0 { true } else { false } }.count }

        init(_ core: ShareDraft, session: Session) {
            self.core = core
            self.session = session
            entries = core.entries.map(TranscriptKit.CanonicalEntry.init)
            hits = core.hits.enumerated().map { Hit(id: $0.offset, rule: $0.element.rule, context: $0.element.context) }
        }
    }

    static let remote = "origin"

    static func failure(_ message: String) -> Error { ShareFailure(message) }
    /// How many open pull requests the picker offers (the core's limit).
    static let pullRequestChoiceLimit = 50

    private let core: FlotillaCore.ShareService
    private let ghAvailable: Bool

    /// - Parameter ghExecutable: `nil` makes Share unavailable, as without gh
    ///   the share can't be named after the GitHub login.
    init(supportDirectory: URL, ghExecutable: URL?, environment: [String: String] = ProcessInfo.processInfo.environment) {
        core = FlotillaCore.ShareService(
            supportDir: supportDirectory.path,
            environment: environment,
            gitExecutable: nil,
            ghExecutable: ghExecutable?.path
        )
        ghAvailable = ghExecutable != nil
    }

    /// Why Share is disabled for `session`, or `nil` when it can be offered.
    func unavailableReason(for session: Session) -> String? {
        if session.projectID == nil { return "Only sessions in a git project can be shared." }
        if !ghAvailable { return "Sharing needs the GitHub CLI (gh), signed in, to name the share after your GitHub login." }
        return core.unavailableReason(session: CoreStoreBridge.toRecord(session))
    }

    func prepare(_ session: Session) async throws -> Draft {
        let core = core
        let record = CoreStoreBridge.toRecord(session)
        let draft = try await Task.detached { try withShareErrors { try core.prepare(session: record) } }.value
        return Draft(draft, session: session)
    }

    /// Snapshot, push, and (optionally) the PR comment. A failed comment after
    /// a successful push still returns the share, with the error.
    /// - Parameter linked: the pull request to comment on; `nil` links none.
    func publish(_ draft: Draft, linking linked: Int?) async throws -> (share: SessionShare, commentError: String?) {
        let core = core
        let published = try await Task.detached { try withShareErrors { try core.publish(draft: draft.core, linking: linked.map(Int64.init)) } }.value
        return (CoreStoreBridge.toDomain(published.share), published.commentError)
    }

    func unshare(_ session: Session) async throws {
        let core = core
        let record = CoreStoreBridge.toRecord(session)
        try await Task.detached { try withShareErrors { try core.unshare(session: record) } }.value
    }

    func originURL(at repo: URL) async -> String? {
        let core = core
        return await Task.detached { core.originUrl(repo: repo.path) }.value
    }

    /// `git@github.com:a/b.git` and `https://github.com/a/b` → `a/b`.
    static func repositoryName(_ remoteURL: String) -> String {
        shareRepositoryName(remoteUrl: remoteURL)
    }

    /// The pull request to prompt about, if any: a collaborative project's
    /// session that isn't linked to a PR, has stopped working, and whose
    /// branch has an open PR the user hasn't declined.
    static func pullRequestToOffer(session: Session, isCollaborative: Bool, pullRequest: GhPullRequest?) -> Int? {
        guard let pullRequest, pullRequest.state == .open else { return nil }
        return sharePullRequestToOffer(
            session: CoreStoreBridge.toRecord(session),
            isCollaborative: isCollaborative,
            openPullRequest: Int64(pullRequest.number)
        ).map(Int.init)
    }

    /// Shared with the recipient side, which reads through the same core service.
    var coreService: FlotillaCore.ShareService { core }
}
