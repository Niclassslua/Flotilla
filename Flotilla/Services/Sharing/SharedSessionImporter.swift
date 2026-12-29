import Foundation
import SessionKit
import TranscriptKit
import FlotillaCore

/// The recipient's side of session sharing, over the core's `ShareService`:
/// list the shares on a remote, read one, and take one over as a new session
/// in a new worktree. A take-over is a copy (spec Q9).
@MainActor
final class SharedSessionImporter {
    /// One row of the import list. `manifest` is `nil` when the share could
    /// not be read; `problem` then says why, and the row is shown greyed out.
    struct Listing: Identifiable, Equatable {
        let core: ShareListing

        var id: String { core.id }
        var share: FetchedShare { core.share }
        /// The project's checkout, or a bare cache for projectless viewing.
        var repository: URL { URL(fileURLWithPath: core.repository) }
        var manifest: ShareManifest? { core.manifest }
        var problem: String? { core.problem }
        var canOpen: Bool { core.canOpen }
    }

    /// What a take-over created, for `AppStore` to turn into a `Session`.
    struct TakeOver {
        let core: ShareTakeOver
        var worktree: WorktreeInfo {
            WorktreeInfo(
                branchName: core.worktree.branchName,
                worktreePath: URL(fileURLWithPath: core.worktree.worktreePath),
                baseCheckoutPath: URL(fileURLWithPath: core.worktree.baseCheckoutPath)
            )
        }
        var handle: TranscriptKit.ResumeHandle {
            TranscriptKit.ResumeHandle(nativeSessionID: core.handle.nativeSessionId, transcriptURL: core.handle.transcriptPath.map(URL.init(fileURLWithPath:)))
        }
        var origin: ShareOrigin { CoreStoreBridge.toDomain(core.origin) }
    }

    private let core: FlotillaCore.ShareService

    init(core: FlotillaCore.ShareService) {
        self.core = core
    }

    var takeOverTargets: [SessionKit.AgentKind] { core.takeOverTargets().map(\.swift) }

    /// The project's `origin`, fetched into the project's own repository.
    func listShares(inProject projectRoot: URL) async throws -> [Listing] {
        let core = core
        return try await Task.detached { try withShareErrors { try core.listInProject(projectRoot: projectRoot.path) } }.value.map(Listing.init)
    }

    /// Any repository URL, fetched into a bare cache under Application Support.
    func listShares(atRemoteURL url: String) async throws -> [Listing] {
        let core = core
        return try await Task.detached { try withShareErrors { try core.listAtRemote(remote: url) } }.value.map(Listing.init)
    }

    /// `owner/repo` is shorthand for its GitHub HTTPS URL.
    static func normalizedRemote(_ input: String) -> String {
        normalizedShareRemote(input: input)
    }

    /// One already-fetched share — how the viewer window gets its listing back.
    func listing(for share: FetchedShare, in repository: URL) async -> Listing {
        let core = core
        return Listing(core: await Task.detached { core.listing(share: share, repository: repository.path) }.value)
    }

    func transcript(of listing: Listing) async throws -> [TranscriptKit.CanonicalEntry] {
        let core = core
        return try await Task.detached { try withShareErrors { try core.loadTranscript(listing: listing.core) } }.value
            .map(TranscriptKit.CanonicalEntry.init)
    }

    /// `<headBranch>-<login>`, with `-2`, `-3`… appended while taken.
    func defaultBranchName(for manifest: ShareManifest, recipientLogin: String, in projectRoot: URL) async -> String {
        let core = core
        return await Task.detached {
            core.defaultBranchName(manifest: manifest, recipientLogin: recipientLogin, projectRoot: projectRoot.path)
        }.value
    }

    func takeOver(
        _ listing: Listing,
        projectRoot: URL,
        target: SessionKit.AgentKind,
        branch: String,
        worktreeBaseDirectory: URL
    ) async throws -> TakeOver {
        let core = core
        return TakeOver(core: try await Task.detached {
            try withShareErrors { try core.takeOver(
                listing: listing.core,
                projectRoot: projectRoot.path,
                target: target.ffi,
                branch: branch,
                worktreeBase: worktreeBaseDirectory.path
            ) }
        }.value)
    }

    /// Rollback for a take-over whose session could not be created.
    func discard(_ takeOver: TakeOver) async {
        let core = core
        await Task.detached { core.discard(takeOver: takeOver.core) }.value
    }
}
