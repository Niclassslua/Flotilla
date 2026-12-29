import Foundation
import ProcessKit

/// The commit a share ref points at. Its tree is the sender's worktree as it
/// is on disk — `.gitignore` respected — plus the share package; its single
/// parent is the sender's `HEAD`.
public struct ShareSnapshot: Sendable, Equatable {
    public let sha: String
    public let headCommit: String
    public let hasUncommittedChanges: Bool
}

/// A share fetched into the local repository.
public struct FetchedShare: Sendable, Equatable, Identifiable {
    /// `refs/flotilla/shares/<login>/<slug>-<id>` — the name on the remote.
    public let remoteRef: String
    /// `refs/flotilla/remote-shares/…` — where `fetchShares` put it.
    public let localRef: String
    public let sha: String

    public var id: String { remoteRef }

    public init(remoteRef: String, localRef: String, sha: String) {
        self.remoteRef = remoteRef
        self.localRef = localRef
        self.sha = sha
    }
}

public enum ShareGitError: LocalizedError, Equatable {
    case packageDirectoryExists
    case gitFailed(command: String, stderr: String)

    public var errorDescription: String? {
        switch self {
        case .packageDirectoryExists:
            return "This worktree already contains a .flotilla-share folder. Remove it before sharing."
        case let .gitFailed(command, stderr):
            let detail = stderr.trimmingCharacters(in: .whitespacesAndNewlines)
            return detail.isEmpty ? "git \(command) failed." : "git \(command) failed: \(detail)"
        }
    }
}

/// Git plumbing for session sharing: build a snapshot commit without touching
/// the sender's branch, index, stash or files; move it through a hidden ref
/// namespace on the remote; and turn it back into a worktree with the
/// sender's uncommitted changes as uncommitted changes.
///
/// Refs live outside `refs/heads` and `refs/tags`, so GitHub shows them in no
/// branch list or PR, and a plain `git fetch` never downloads them (verified
/// against github.com on 2026-11-06). Kept apart from `GitServiceProtocol`:
/// nothing else needs these operations, and its many conformers shouldn't
/// have to grow them.
public struct ShareGit: Sendable {
    public static let remotePrefix = "refs/flotilla/shares/"
    public static let localPrefix = "refs/flotilla/remote-shares/"
    public static let packageDirectory = ".flotilla-share"

    private let runner: CommandRunning
    private let gitExecutable: URL?

    /// Pushes and fetches can take longer than the 60-second default a local
    /// `git status` needs, so the default runner allows five minutes.
    ///
    /// `PATH` is augmented with Homebrew and `~/.local/bin` the way agent
    /// launches are: a push runs the user's hooks, and a Git LFS `pre-push`
    /// hook calls `git-lfs`, which a Finder-launched app's `PATH` lacks — the
    /// push then fails with "git-lfs was not found on your path" (caught by
    /// `SessionSharingTests` on 2026-11-07).
    public init(
        runner: CommandRunning = ProcessCommandRunner(timeout: 300, environmentOverrides: [
            "GIT_TERMINAL_PROMPT": "0",
            "PATH": PATHExecutableLocator.augmentedPATH(pathEnvironment: ProcessInfo.processInfo.environment["PATH"] ?? ""),
        ]),
        gitExecutable: URL? = nil
    ) {
        self.runner = runner
        self.gitExecutable = gitExecutable
    }

    // MARK: Sender

    /// Builds the snapshot commit and returns it; nothing is pushed.
    ///
    /// Uses a private index (`GIT_INDEX_FILE`), seeded from a copy of the
    /// real one so `git add -A` can reuse its stat cache instead of rehashing
    /// every file. The real index, `HEAD` and the working tree are never
    /// written. `files` is called once `HEAD` and the dirty state are known —
    /// the share manifest records both — and returns repository paths and the
    /// bytes to add on top: the share package.
    public func createSnapshot(
        at worktree: URL,
        message: String,
        files: @Sendable (_ headCommit: String, _ hasUncommittedChanges: Bool) throws -> [String: Data]
    ) async throws -> ShareSnapshot {
        guard !FileManager.default.fileExists(atPath: worktree.appendingPathComponent(Self.packageDirectory).path) else {
            throw ShareGitError.packageDirectoryExists
        }
        let scratch = FileManager.default.temporaryDirectory
            .appendingPathComponent("flotilla-share-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: scratch) }

        let index = scratch.appendingPathComponent("index")
        let environment = ["GIT_INDEX_FILE": index.path]
        let head = try await output(["rev-parse", "HEAD"], at: worktree)

        let realIndex = URL(fileURLWithPath: try await output(["rev-parse", "--path-format=absolute", "--git-path", "index"], at: worktree))
        if (try? FileManager.default.copyItem(at: realIndex, to: index)) == nil {
            _ = try await output(["read-tree", "HEAD"], at: worktree, environment: environment)
        }
        do {
            _ = try await output(["add", "-A"], at: worktree, environment: environment)
        } catch {
            // A copied index can carry extensions (split index) that only
            // make sense beside the real one; start clean from HEAD instead.
            try? FileManager.default.removeItem(at: index)
            _ = try await output(["read-tree", "HEAD"], at: worktree, environment: environment)
            _ = try await output(["add", "-A"], at: worktree, environment: environment)
        }
        let worktreeTree = try await output(["write-tree"], at: worktree, environment: environment)
        let headTree = try await output(["rev-parse", "HEAD^{tree}"], at: worktree)
        let isDirty = worktreeTree != headTree

        for (path, data) in try files(head, isDirty).sorted(by: { $0.key < $1.key }) {
            let file = scratch.appendingPathComponent(UUID().uuidString)
            try data.write(to: file)
            let blob = try await output(["hash-object", "-w", file.path], at: worktree)
            _ = try await output(["update-index", "--add", "--cacheinfo", "100644,\(blob),\(path)"], at: worktree, environment: environment)
        }
        let tree = try await output(["write-tree"], at: worktree, environment: environment)
        let sha = try await output(["commit-tree", tree, "-p", head, "-m", message], at: worktree)
        return ShareSnapshot(sha: sha, headCommit: head, hasUncommittedChanges: isDirty)
    }

    /// Force, because re-sharing a session overwrites its one ref.
    public func push(_ sha: String, to ref: String, remote: String, at repo: URL) async throws {
        _ = try await output(["push", "--force", remote, "\(sha):\(ref)"], at: repo)
    }

    /// Deleting a ref that is already gone counts as success: the goal state
    /// — no share on the remote — holds either way.
    public func deleteRemoteRef(_ ref: String, remote: String, at repo: URL) async throws {
        let result = try await raw(["push", remote, "--delete", ref], at: repo)
        guard result.exitCode == 0 || result.stderr.contains("remote ref does not exist") else {
            throw ShareGitError.gitFailed(command: "push --delete", stderr: result.stderr)
        }
    }

    // MARK: Recipient

    /// Mirrors every share on `remote` (a remote name or a URL) under
    /// ``localPrefix``, pruning ones that were unshared.
    ///
    /// ponytail: fetches every share's objects to list them; switch to
    /// `ls-remote` plus a per-share fetch once a repository holds dozens.
    public func fetchShares(from remote: String, at repo: URL) async throws {
        _ = try await output(["fetch", "--prune", "--no-tags", remote, "+\(Self.remotePrefix)*:\(Self.localPrefix)*"], at: repo)
    }

    public func fetchedShares(at repo: URL) async throws -> [FetchedShare] {
        let listing = try await output(["for-each-ref", "--format=%(refname)%09%(objectname)", Self.localPrefix], at: repo)
        return listing.split(separator: "\n").compactMap { line in
            let parts = line.split(separator: "\t")
            guard parts.count == 2 else { return nil }
            let local = String(parts[0])
            return FetchedShare(
                remoteRef: Self.remotePrefix + local.dropFirst(Self.localPrefix.count),
                localRef: local,
                sha: String(parts[1])
            )
        }
    }

    /// `git show <sha>:<path>` as bytes, or `nil` when the file is not there.
    public func file(_ path: String, at sha: String, in repo: URL) async throws -> Data? {
        let result = try await raw(["show", "\(sha):\(path)"], at: repo)
        guard result.exitCode == 0 else { return nil }
        return Data(result.stdout.utf8)
    }

    /// A repository that holds nothing but fetched shares — how a recipient
    /// reads a share without having the project open (spec §7.1).
    public func initBareRepository(at url: URL) async throws {
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        if FileManager.default.fileExists(atPath: url.appendingPathComponent("HEAD").path) { return }
        _ = try await output(["init", "--bare", "--quiet"], at: url)
    }

    /// A new worktree on a new `branch` at the sender's `HEAD`, with the
    /// sender's uncommitted state restored as unstaged changes.
    ///
    /// `worktree add` checks the snapshot out (Git LFS smudges real content
    /// here when the recipient has LFS set up), `reset --mixed HEAD~1` moves
    /// the branch back to the snapshot's parent while keeping the files, and
    /// the package folder — now untracked — is removed. Staged-vs-unstaged is
    /// not preserved (spec D5). Rolls the worktree and branch back on failure.
    public func checkOutSnapshot(_ sha: String, branch: String, destination: URL, repo: URL) async throws {
        _ = try await output(["worktree", "add", "-b", branch, destination.path, sha], at: repo)
        do {
            _ = try await output(["reset", "--quiet", "--mixed", "HEAD~1"], at: destination)
            let package = destination.appendingPathComponent(Self.packageDirectory)
            if FileManager.default.fileExists(atPath: package.path) {
                try FileManager.default.removeItem(at: package)
            }
        } catch {
            _ = try? await raw(["worktree", "remove", "--force", destination.path], at: repo)
            _ = try? await raw(["branch", "-D", branch], at: repo)
            throw error
        }
    }

    // MARK: Repository facts

    public func remoteURL(_ remote: String, at repo: URL) async -> String? {
        try? await output(["remote", "get-url", remote], at: repo)
    }

    public func config(_ key: String, at repo: URL) async -> String? {
        let value = try? await output(["config", "--get", key], at: repo)
        return value?.isEmpty == false ? value : nil
    }

    public func branchExists(_ branch: String, at repo: URL) async -> Bool {
        (try? await raw(["rev-parse", "--verify", "--quiet", "refs/heads/\(branch)"], at: repo))?.exitCode == 0
    }

    public func currentBranch(at repo: URL) async -> String? {
        try? await output(["symbolic-ref", "--quiet", "--short", "HEAD"], at: repo)
    }

    /// Files that differ from `HEAD` — modified, deleted or untracked (not
    /// ignored) — for the Share sheet to say what travels.
    public func uncommittedFileCount(at repo: URL) async -> Int {
        guard let status = try? await output(["status", "--porcelain=v1", "--untracked-files=all"], at: repo) else { return 0 }
        return status.split(separator: "\n").count
    }

    /// Whether `.gitattributes` routes any path through Git LFS.
    public func usesLFS(at repo: URL) -> Bool {
        guard let attributes = try? String(contentsOf: repo.appendingPathComponent(".gitattributes"), encoding: .utf8) else { return false }
        return attributes.contains("filter=lfs")
    }

    public func lfsInstalled(at repo: URL) async -> Bool {
        (try? await raw(["lfs", "version"], at: repo))?.exitCode == 0
    }

    /// Submodules with uncommitted or unpushed changes — the share carries
    /// only their gitlink, so those changes would not travel (spec O6).
    public func modifiedSubmodules(at repo: URL) async -> [String] {
        guard let status = try? await output(["submodule", "status"], at: repo) else { return [] }
        return status.split(separator: "\n").compactMap { line in
            guard line.first == "+" else { return nil }
            let fields = line.dropFirst().split(separator: " ")
            return fields.count >= 2 ? String(fields[1]) : nil
        }
    }

    // MARK: Running git

    private func output(_ arguments: [String], at directory: URL, environment: [String: String] = [:]) async throws -> String {
        let result = try await raw(arguments, at: directory, environment: environment)
        guard result.exitCode == 0 else {
            throw ShareGitError.gitFailed(command: arguments.first ?? "", stderr: result.stderr)
        }
        return result.stdout.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private func raw(_ arguments: [String], at directory: URL, environment: [String: String] = [:]) async throws -> CommandResult {
        if let gitExecutable {
            return try await runner.run(arguments, executable: gitExecutable, workingDirectory: directory, environment: environment)
        }
        return try await runner.run(["git"] + arguments, executable: URL(fileURLWithPath: "/usr/bin/env"), workingDirectory: directory, environment: environment)
    }
}
