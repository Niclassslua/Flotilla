import Foundation
import CryptoKit
import SessionKit
import GitKit
import TranscriptKit

/// The recipient's side of session sharing: list the shares on a remote,
/// read one, and take one over as a new session in a new worktree.
///
/// A take-over is a copy (spec Q9). Nothing links back to the sender's
/// session and nothing is synced; the sender keeps working undisturbed.
@MainActor
final class SharedSessionImporter {
    /// One row of the import list. `manifest` is `nil` when the share could
    /// not be read; `problem` then says why, and the row is shown greyed out.
    struct Listing: Identifiable, Equatable {
        let share: FetchedShare
        /// The repository the share was fetched into — the project's own
        /// checkout, or a bare cache for projectless viewing.
        let repository: URL
        let manifest: ShareManifest?
        let problem: String?

        var id: String { share.id }
        var canOpen: Bool { manifest != nil && problem == nil }
    }

    enum ImportError: LocalizedError {
        case unreadable(String)
        case targetNotWritable(AgentKind)

        var errorDescription: String? {
            switch self {
            case let .unreadable(reason): reason
            case let .targetNotWritable(agent): "A shared session can't be continued in \(agent.displayName)."
            }
        }
    }

    /// What a take-over created, for `AppStore` to turn into a `Session`.
    struct TakeOver {
        let worktree: WorktreeInfo
        let handle: ResumeHandle
        let agent: AgentKind
    }

    private let registry: TranscriptCodecRegistry
    private let shareGit: ShareGit
    private let cacheDirectory: URL
    private let now: () -> Date

    init(
        registry: TranscriptCodecRegistry = .flotilla(),
        shareGit: ShareGit,
        cacheDirectory: URL,
        now: @escaping () -> Date = { Date() }
    ) {
        self.registry = registry
        self.shareGit = shareGit
        self.cacheDirectory = cacheDirectory
        self.now = now
    }

    /// Agents a share can be continued in: every writable codec except
    /// Cursor, whose writer seeds its store by running
    /// `agent --print --trust --force` — a real model call with every check
    /// off, fed someone else's transcript (spec Q6b).
    var takeOverTargets: [AgentKind] {
        AgentKind.allCases.filter { registry.writableAgents.contains($0) && $0 != .cursorAgent }
    }

    // MARK: Listing

    /// The project's `origin`, fetched into the project's own repository.
    func listShares(inProject projectRoot: URL) async throws -> [Listing] {
        try await shareGit.fetchShares(from: SessionShareService.remote, at: projectRoot)
        return try await listings(in: projectRoot)
    }

    /// Any repository URL, fetched into a bare cache under Application
    /// Support — reading without the project open (spec §7.1).
    func listShares(atRemoteURL url: String) async throws -> [Listing] {
        let cache = cacheRepository(for: url)
        try await shareGit.initBareRepository(at: cache)
        try await shareGit.fetchShares(from: url, at: cache)
        return try await listings(in: cache)
    }

    /// `owner/repo` is shorthand for its GitHub HTTPS URL; anything else is
    /// taken as a git URL or path as typed.
    static func normalizedRemote(_ input: String) -> String {
        let trimmed = input.trimmingCharacters(in: .whitespacesAndNewlines)
        let isShorthand = trimmed.range(of: #"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$"#, options: .regularExpression) != nil
        return isShorthand ? "https://github.com/\(trimmed).git" : trimmed
    }

    func cacheRepository(for url: String) -> URL {
        let digest = SHA256.hash(data: Data(url.utf8)).map { String(format: "%02x", $0) }.joined()
        return cacheDirectory.appendingPathComponent("\(digest.prefix(16)).git", isDirectory: true)
    }

    private func listings(in repository: URL) async throws -> [Listing] {
        var result: [Listing] = []
        for share in try await shareGit.fetchedShares(at: repository) {
            result.append(await listing(for: share, in: repository))
        }
        return result.sorted { ($0.manifest?.sharedAt ?? .distantPast) > ($1.manifest?.sharedAt ?? .distantPast) }
    }

    /// One already-fetched share — also how the viewer window, which only
    /// carries the ref and sha, gets its listing back.
    func listing(for share: FetchedShare, in repository: URL) async -> Listing {
        guard let data = try? await shareGit.file(SharePackage.manifestPath, at: share.sha, in: repository) else {
            return Listing(share: share, repository: repository, manifest: nil, problem: "Not a Flotilla share (no manifest).")
        }
        do {
            let manifest = try ShareManifest.decode(data)
            let problem = manifest.isSupported ? nil : "Shared with a newer Flotilla — update to open it."
            return Listing(share: share, repository: repository, manifest: manifest, problem: problem)
        } catch {
            return Listing(share: share, repository: repository, manifest: nil, problem: "The share's manifest is unreadable.")
        }
    }

    // MARK: Reading

    func transcript(of listing: Listing) async throws -> [CanonicalEntry] {
        guard listing.canOpen else { throw ImportError.unreadable(listing.problem ?? "This share can't be opened.") }
        guard let data = try await shareGit.file(SharePackage.transcriptPath, at: listing.share.sha, in: listing.repository) else {
            throw ImportError.unreadable("The share has no transcript.")
        }
        return ShareTranscriptCodec.decode(data)
    }

    // MARK: Taking over

    /// `<headBranch>-<login>`, with `-2`, `-3`… appended while taken.
    func defaultBranchName(for manifest: ShareManifest, recipientLogin: String, in projectRoot: URL) async -> String {
        let login = recipientLogin.lowercased().replacingOccurrences(of: "[^a-z0-9-]+", with: "-", options: .regularExpression)
        let head = manifest.code.headBranch == "HEAD" ? "shared-\(manifest.shareID)" : manifest.code.headBranch
        let base = "\(head)-\(login)"
        var candidate = base
        var suffix = 2
        while await shareGit.branchExists(candidate, at: projectRoot) {
            candidate = "\(base)-\(suffix)"
            suffix += 1
        }
        return candidate
    }

    /// Worktree first, transcript second — the transcript's paths are
    /// rewritten to the new worktree, so it has to exist. Everything created
    /// is removed again if a later step fails.
    func takeOver(
        _ listing: Listing,
        projectRoot: URL,
        target: AgentKind,
        branch: String,
        worktreeBaseDirectory: URL
    ) async throws -> TakeOver {
        guard let manifest = listing.manifest, listing.canOpen else {
            throw ImportError.unreadable(listing.problem ?? "This share can't be opened.")
        }
        guard takeOverTargets.contains(target), let writer = registry.writer(for: target) else {
            throw ImportError.targetNotWritable(target)
        }
        let entries = try await transcript(of: listing)

        let destination = worktreeBaseDirectory.appendingPathComponent(branch, isDirectory: true)
        try FileManager.default.createDirectory(at: destination.deletingLastPathComponent(), withIntermediateDirectories: true)
        try await shareGit.checkOutSnapshot(listing.share.sha, branch: branch, destination: destination, repo: projectRoot)

        let sessionID = UUID().uuidString.lowercased()
        do {
            let reason = "Shared by @\(manifest.sender.githubLogin) on \(manifest.sharedAt.formatted(date: .abbreviated, time: .shortened))"
            let resolved = SecretRedactor.resolvingWorktreeToken(in: entries, worktreePath: destination.path)
            let paired = ToolCallPairing.pair(resolved.appendingHandoffMarker(
                from: manifest.session.agent,
                to: target,
                reason: reason,
                at: now()
            ))
            let handle = try await writer.writeNative(
                writer.sanitize(paired.entries),
                workingDirectory: destination,
                sessionID: sessionID
            )
            return TakeOver(
                worktree: WorktreeInfo(branchName: branch, worktreePath: destination, baseCheckoutPath: projectRoot),
                handle: handle,
                agent: target
            )
        } catch {
            try? writer.removeNativeState(sessionID: sessionID, workingDirectory: destination)
            await removeTakeOverWorktree(destination: destination, branch: branch, projectRoot: projectRoot)
            throw error
        }
    }

    /// Rollback for a take-over whose session could not be created after
    /// the worktree and transcript were.
    func discard(_ takeOver: TakeOver) async {
        try? registry.writer(for: takeOver.agent)?.removeNativeState(
            sessionID: takeOver.handle.nativeSessionID,
            workingDirectory: takeOver.worktree.worktreePath
        )
        await removeTakeOverWorktree(
            destination: takeOver.worktree.worktreePath,
            branch: takeOver.worktree.branchName,
            projectRoot: takeOver.worktree.baseCheckoutPath
        )
    }

    private func removeTakeOverWorktree(destination: URL, branch: String, projectRoot: URL) async {
        let git = GitService(gitExecutable: nil)
        try? await git.removeWorktree(at: destination, in: projectRoot, branch: branch, deleteBranch: true)
        try? FileManager.default.removeItem(at: destination)
    }
}
