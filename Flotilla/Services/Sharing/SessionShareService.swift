import Foundation
import SessionKit
import GitKit
import TranscriptKit

/// The sender's side of session sharing: turn a session into a snapshot
/// commit on `refs/flotilla/shares/…`, keep its PR comment current, and take
/// both down again.
///
/// Mirrors `HandoffService`'s shape: no persistence of its own, returns what
/// changed and lets `AppStore` save it. See `docs/session-sharing.md`.
@MainActor
final class SessionShareService {
    /// Everything the Share sheet shows, computed before anything leaves the
    /// Mac. Publishing it is a separate step so the user sees what goes out.
    struct Draft: Identifiable, Sendable {
        let id = UUID()
        let session: Session
        let shareID: String
        let refName: String
        let login: String
        /// `owner/repo` of `origin`, for display.
        let repository: String
        let gitName: String?
        let gitEmail: String?
        /// Sliced at the last compaction and already redacted.
        let entries: [CanonicalEntry]
        let hits: [SecretRedactor.Hit]
        let slicedAtCompaction: Bool
        let headBranch: String
        let uncommittedFileCount: Int
        /// What the sheet preselects: the PR already linked, else the branch's.
        let pullRequest: Int?
        /// `pullRequest` first when it is open, then the repository's other open PRs.
        let pullRequestChoices: [GhPullRequestSummary]
        let visibility: RepositoryVisibility?
        let warnings: [String]

        var isUpdate: Bool { session.share != nil }
        var userTurns: Int { entries.filter { if case .userMessage = $0 { true } else { false } }.count }
        var redactionCounts: [String: Int] { hits.reduce(into: [:]) { $0[$1.rule, default: 0] += 1 } }
    }

    enum ShareError: LocalizedError, Equatable {
        case noProject
        case ghUnavailable
        case agentNotReadable(AgentKind)
        case noOrigin
        case emptyConversation
        case lfsMissing
        case notShared

        var errorDescription: String? {
            switch self {
            case .noProject: "Only sessions in a git project can be shared."
            case .ghUnavailable: "Sharing needs the GitHub CLI (gh), signed in, to name the share after your GitHub login."
            case let .agentNotReadable(agent): "\(agent.displayName) sessions can't be shared yet."
            case .noOrigin: "This repository has no origin remote to share to."
            case .emptyConversation: "This session has no conversation to share yet."
            case .lfsMissing: "This repository uses Git LFS; install git-lfs to share it."
            case .notShared: "This session isn't shared."
            }
        }
    }

    static let remote = "origin"

    private let registry: TranscriptCodecRegistry
    private let shareGit: ShareGit
    private let ghService: (any GhServiceProtocol)?
    private let environment: () -> [String: String]
    private let homePath: String
    private let now: () -> Date
    private var cachedLogin: String?

    init(
        registry: TranscriptCodecRegistry = .flotilla(),
        shareGit: ShareGit,
        ghService: (any GhServiceProtocol)?,
        environment: @escaping () -> [String: String] = { ProcessInfo.processInfo.environment },
        homePath: String = FileManager.default.homeDirectoryForCurrentUser.path,
        now: @escaping () -> Date = { Date() }
    ) {
        self.registry = registry
        self.shareGit = shareGit
        self.ghService = ghService
        self.environment = environment
        self.homePath = homePath
        self.now = now
    }

    /// Why Share is disabled for `session`, or `nil` when it can be offered.
    /// Cheap and synchronous, for menu enablement; `prepare` checks the rest.
    func unavailableReason(for session: Session) -> String? {
        if session.projectID == nil { return ShareError.noProject.errorDescription }
        if ghService == nil { return ShareError.ghUnavailable.errorDescription }
        if registry.reader(for: session.agent) == nil { return ShareError.agentNotReadable(session.agent).errorDescription }
        return nil
    }

    func prepare(_ session: Session) async throws -> Draft {
        guard session.projectID != nil else { throw ShareError.noProject }
        guard let ghService else { throw ShareError.ghUnavailable }
        guard let reader = registry.reader(for: session.agent) else { throw ShareError.agentNotReadable(session.agent) }
        let repo = session.workingDirectory
        guard let remoteURL = await shareGit.remoteURL(Self.remote, at: repo) else { throw ShareError.noOrigin }
        if shareGit.usesLFS(at: repo), await !shareGit.lfsInstalled(at: repo) { throw ShareError.lfsMissing }

        let (_, transcriptURL) = try HandoffService.resolveSource(for: session, reader: reader)
        let resumable = try reader.readForResume(at: transcriptURL)
        guard resumable.hasConversationalContent else { throw ShareError.emptyConversation }
        let sliced = try reader.readNative(at: transcriptURL).count != resumable.count

        let login = try await login(using: ghService, at: repo)
        let redaction = SecretRedactor(environment: environment(), worktreePath: repo.path, homePath: homePath)
            .redact(resumable)
        let shareID = session.share?.shareID ?? Self.mintShareID()
        let headBranch = await shareGit.currentBranch(at: repo) ?? "HEAD"

        var warnings: [String] = []
        if session.status == .working {
            warnings.append("The agent is still working; the share captures this moment.")
        }
        for path in await shareGit.modifiedSubmodules(at: repo) {
            warnings.append("Changes inside submodule \(path) are not included.")
        }

        let branchPullRequest = headBranch == "HEAD" ? nil : try? await ghService.pullRequestNumber(forBranch: headBranch, at: repo)
        let suggestedPullRequest = session.share?.pullRequest ?? branchPullRequest
        let openPullRequests = (try? await ghService.openPullRequests(limit: Self.pullRequestChoiceLimit, at: repo)) ?? []

        return Draft(
            session: session,
            shareID: shareID,
            refName: session.share?.refName ?? Self.refName(login: login, title: session.title, shareID: shareID),
            login: login,
            repository: Self.repositoryName(remoteURL),
            gitName: await shareGit.config("user.name", at: repo),
            gitEmail: await shareGit.config("user.email", at: repo),
            entries: redaction.entries,
            hits: redaction.hits,
            slicedAtCompaction: sliced,
            headBranch: headBranch,
            uncommittedFileCount: await shareGit.uncommittedFileCount(at: repo),
            pullRequest: suggestedPullRequest,
            pullRequestChoices: Self.orderedChoices(openPullRequests, first: suggestedPullRequest),
            visibility: try? await ghService.repositoryVisibility(at: repo),
            warnings: warnings
        )
    }

    /// `git@github.com:a/b.git` and `https://github.com/a/b` → `a/b`.
    static func repositoryName(_ remoteURL: String) -> String {
        var value = remoteURL.trimmingCharacters(in: .whitespacesAndNewlines)
        if value.hasSuffix(".git") { value.removeLast(4) }
        let parts = value.split(whereSeparator: { $0 == "/" || $0 == ":" })
        return parts.suffix(2).joined(separator: "/")
    }

    /// How many open pull requests the picker offers.
    static let pullRequestChoiceLimit = 50

    static func orderedChoices(_ open: [GhPullRequestSummary], first number: Int?) -> [GhPullRequestSummary] {
        open.filter { $0.number == number } + open.filter { $0.number != number }
    }

    /// The pull request to prompt about, if any: a collaborative project's
    /// session that isn't linked to a PR, has stopped working, and whose
    /// branch has an open PR the user hasn't declined.
    static func pullRequestToOffer(session: Session, isCollaborative: Bool, pullRequest: GhPullRequest?) -> Int? {
        guard isCollaborative,
              session.status != .working,
              session.share?.pullRequest == nil,
              let pullRequest,
              pullRequest.state == .open,
              session.sharePromptDismissedPR != pullRequest.number else { return nil }
        return pullRequest.number
    }

    /// Snapshot, push, and (optionally) the PR comment. A failed push leaves
    /// nothing behind but an unreferenced object for `git gc`; a failed
    /// comment after a successful push still returns the share, with the
    /// error, so the caller can say "shared, comment failed".
    /// - Parameter linked: the pull request to comment on; `nil` links none.
    func publish(_ draft: Draft, linking linked: Int?) async throws -> (share: SessionShare, commentError: Error?) {
        let repo = draft.session.workingDirectory
        let sharedAt = now()
        let goal = SecretRedactor(environment: environment()).redactSecrets(in: draft.session.goal).text
        let transcript = try ShareTranscriptCodec.encode(draft.entries)

        let snapshot = try await shareGit.createSnapshot(
            at: repo,
            message: "Flotilla share \(draft.shareID): \(draft.session.title)"
        ) { headCommit, isDirty in
            let manifest = ShareManifest(
                shareID: draft.shareID,
                sharedAt: sharedAt,
                sender: .init(githubLogin: draft.login, gitName: draft.gitName, gitEmail: draft.gitEmail),
                session: .init(
                    title: draft.session.title,
                    goal: goal,
                    agent: draft.session.agent,
                    model: draft.session.model,
                    createdAt: draft.session.createdAt,
                    linkedIssueNumber: draft.session.linkedIssue?.number,
                    linkedIssueTitle: draft.session.linkedIssue?.title,
                    linkedIssueURL: draft.session.linkedIssue?.url.absoluteString
                ),
                code: .init(headCommit: headCommit, headBranch: draft.headBranch, hasUncommittedChanges: isDirty, pullRequest: linked),
                transcript: .init(
                    entryCount: draft.entries.count,
                    userTurns: draft.userTurns,
                    slicedAtCompaction: draft.slicedAtCompaction,
                    redactions: draft.redactionCounts
                )
            )
            return [SharePackage.manifestPath: try manifest.encoded(), SharePackage.transcriptPath: transcript]
        }
        try await shareGit.push(snapshot.sha, to: draft.refName, remote: Self.remote, at: repo)

        var share = SessionShare(
            shareID: draft.shareID,
            refName: draft.refName,
            lastSnapshotSHA: snapshot.sha,
            sharedAt: sharedAt,
            pullRequest: linked,
            commentID: draft.session.share?.commentID
        )
        var commentError: Error?
        if let ghService {
            do {
                // Editing in place can't move a comment to another PR.
                if let existing = share.commentID, draft.session.share?.pullRequest != linked {
                    try await ghService.deleteComment(id: existing, at: repo)
                    share.commentID = nil
                }
                if let linked {
                    share.commentID = try await ghService.upsertComment(
                        onPullRequest: linked,
                        body: Self.commentBody(draft: draft, sharedAt: sharedAt),
                        commentID: share.commentID,
                        at: repo
                    )
                }
            } catch {
                commentError = error
            }
        }
        return (share, commentError)
    }

    /// Removes the ref and the comment. The ref goes first: it is what holds
    /// the transcript, so a failure after it still leaves nothing readable.
    func unshare(_ session: Session) async throws {
        guard let share = session.share else { throw ShareError.notShared }
        try await shareGit.deleteRemoteRef(share.refName, remote: Self.remote, at: session.workingDirectory)
        if let commentID = share.commentID, let ghService {
            try await ghService.deleteComment(id: commentID, at: session.workingDirectory)
        }
    }

    // MARK: Naming

    static func mintShareID() -> String {
        String(UUID().uuidString.replacingOccurrences(of: "-", with: "").prefix(8)).lowercased()
    }

    /// `refs/flotilla/shares/<login>/<slug>-<id>`, slug from the title as
    /// branch names make it, capped so the ref stays readable.
    static func refName(login: String, title: String, shareID: String) -> String {
        let branch = BranchNaming.generate(from: title)              // flotilla/<slug>-<8hex>
        var slug = String(branch.dropFirst("flotilla/".count).dropLast(9))
        if slug.count > 40 { slug = String(slug.prefix(40)) }
        let safeLogin = login.lowercased().replacingOccurrences(of: "[^a-z0-9-]+", with: "-", options: .regularExpression)
        return "\(ShareGit.remotePrefix)\(safeLogin)/\(slug)-\(shareID)"
    }

    /// No transcript content, prompts or paths — only that a session exists
    /// and where to find it (spec Q13). The hidden marker identifies the
    /// comment if its id is ever lost.
    static func commentBody(draft: Draft, sharedAt: Date) -> String {
        let stamp = sharedAt.formatted(Date.ISO8601FormatStyle(timeZone: .gmt).year().month().day().time(includingFractionalSeconds: false))
        let prompts = draft.userTurns == 1 ? "1 prompt" : "\(draft.userTurns) prompts"
        return """
        <!-- flotilla:share ref=\(draft.refName) -->
        🛟 **Flotilla session shared** by @\(draft.login) · \(draft.session.agent.displayName) · \(prompts) · updated \(stamp) UTC

        `\(draft.refName)`

        Open in Flotilla → *Import Shared Session…* to read it or take it over.
        """
    }

    private func login(using ghService: any GhServiceProtocol, at repo: URL) async throws -> String {
        if let cachedLogin { return cachedLogin }
        do {
            let login = try await ghService.currentLogin(at: repo)
            cachedLogin = login
            return login
        } catch {
            throw ShareError.ghUnavailable
        }
    }
}
