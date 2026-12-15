import FlotillaCore
import Foundation
import ProcessKit

private func syntheticAddedLines(from text: String) -> [String] {
    var lines = text.components(separatedBy: "\n")
    if lines.last?.isEmpty == true { lines.removeLast() }
    return lines.map { "+\($0)" }
}

public struct GitWorktree: Hashable, Equatable, Sendable {
    public var branch: String
    public var path: URL
    public var isMainWorktree: Bool

    public init(branch: String, path: URL, isMainWorktree: Bool) {
        self.branch = branch
        self.path = path
        self.isMainWorktree = isMainWorktree
    }
}

public struct GitBranch: Hashable, Equatable, Sendable {
    public var name: String
    public var isCurrent: Bool
    public var isRemote: Bool
    public var tipSHA: String
    public var lastCommitDate: Date

    public init(
        name: String,
        isCurrent: Bool,
        isRemote: Bool,
        tipSHA: String,
        lastCommitDate: Date = .distantPast
    ) {
        self.name = name
        self.isCurrent = isCurrent
        self.isRemote = isRemote
        self.tipSHA = tipSHA
        self.lastCommitDate = lastCommitDate
    }
}

public struct GitStatusEntry: Equatable, Sendable {
    public var path: String
    public var indexStatus: Character
    public var worktreeStatus: Character

    public init(path: String, indexStatus: Character, worktreeStatus: Character) {
        self.path = path
        self.indexStatus = indexStatus
        self.worktreeStatus = worktreeStatus
    }

    public var isUntracked: Bool { indexStatus == "?" && worktreeStatus == "?" }
}

public struct GitStatus: Equatable, Sendable {
    public var entries: [GitStatusEntry]
    public var isClean: Bool { entries.isEmpty }

    public init(entries: [GitStatusEntry]) {
        self.entries = entries
    }
}

public struct FileDiffHunk: Equatable, Sendable {
    public var header: String
    public var lines: [String]

    public init(header: String, lines: [String]) {
        self.header = header
        self.lines = lines
    }
}

/// Aggregate line counts for a working tree, in the style of
/// `git diff --shortstat`: how many lines were added and removed across
/// staged, unstaged, and untracked changes. Used for compact `+12 −4`
/// badges in the UI, where the full `FileDiff` payload would be wasteful.
public struct GitDiffStat: Equatable, Sendable {
    public var files: Int
    public var additions: Int
    public var deletions: Int

    public init(files: Int = 0, additions: Int, deletions: Int) {
        self.files = files
        self.additions = additions
        self.deletions = deletions
    }

    public var isEmpty: Bool { files == 0 && additions == 0 && deletions == 0 }

    public static func + (lhs: GitDiffStat, rhs: GitDiffStat) -> GitDiffStat {
        GitDiffStat(files: lhs.files + rhs.files, additions: lhs.additions + rhs.additions, deletions: lhs.deletions + rhs.deletions)
    }
}

public struct FileDiff: Equatable, Sendable {
    public enum Stage: String, Equatable, Sendable {
        case staged
        case unstaged
        case untracked
    }

    public var path: String
    public var hunks: [FileDiffHunk]
    public var stage: Stage

    public init(path: String, hunks: [FileDiffHunk], stage: Stage = .unstaged) {
        self.path = path
        self.hunks = hunks
        self.stage = stage
    }

    public var stat: GitDiffStat {
        hunks.reduce(GitDiffStat(additions: 0, deletions: 0)) { total, hunk in
            hunk.lines.reduce(total) { partial, line in
                if line.hasPrefix("+") {
                    return partial + GitDiffStat(additions: 1, deletions: 0)
                }
                if line.hasPrefix("-") {
                    return partial + GitDiffStat(additions: 0, deletions: 1)
                }
                return partial
            }
        }
    }
}

public struct GitChangesSnapshot: Equatable, Sendable {
    public var status: GitStatus
    public var staged: [FileDiff]
    public var unstaged: [FileDiff]
    public var untracked: [FileDiff]

    public init(status: GitStatus, staged: [FileDiff], unstaged: [FileDiff], untracked: [FileDiff]) {
        self.status = status
        self.staged = staged
        self.unstaged = unstaged
        self.untracked = untracked
    }

    public var allDiffs: [FileDiff] { staged + unstaged + untracked }
}

public enum GitServiceError: Error, Equatable, LocalizedError {
    case commandFailed(exitCode: Int32, stderr: String)
    case branchAlreadyExists(String)
    case worktreePathAlreadyExists(URL)
    case nothingToCommit
    case pushRejected(stderr: String)
    case noRemoteConfigured
    case ghNotFound
    case prCreationFailed(exitCode: Int32, stderr: String)
    case ghCommandFailed(exitCode: Int32, stderr: String)
    case commitNotFound(String)
    case cannotRemoveMainWorktree(URL)
    case notAWorktree(URL)
    case invalidWorktreePath(URL)

    public var errorDescription: String? {
        switch self {
        case .commandFailed(let exitCode, let stderr):
            let detail = stderr.trimmingCharacters(in: .whitespacesAndNewlines)
            return detail.isEmpty ? "git exited with code \(exitCode)" : "git exited with code \(exitCode): \(detail)"
        case .branchAlreadyExists(let branch):
            return "A branch named '\(branch)' already exists."
        case .worktreePathAlreadyExists(let url):
            return "A worktree already exists at \(url.path)."
        case .nothingToCommit:
            return "There are no staged changes to commit."
        case .pushRejected(let stderr):
            let detail = stderr.trimmingCharacters(in: .whitespacesAndNewlines)
            return detail.isEmpty ? "The push was rejected." : "The push was rejected: \(detail)"
        case .noRemoteConfigured:
            return "This branch has no configured remote to push to."
        case .ghNotFound:
            return "The GitHub CLI (gh) was not found. Install it to create pull requests."
        case .prCreationFailed(let exitCode, let stderr):
            let detail = stderr.trimmingCharacters(in: .whitespacesAndNewlines)
            return detail.isEmpty ? "gh exited with code \(exitCode)" : "gh exited with code \(exitCode): \(detail)"
        case .ghCommandFailed(let exitCode, let stderr):
            let detail = stderr.trimmingCharacters(in: .whitespacesAndNewlines)
            return detail.isEmpty ? "gh exited with code \(exitCode)" : detail
        case .commitNotFound(let sha):
            return "No commit found for '\(sha)'."
        case .cannotRemoveMainWorktree(let url):
            return "Cannot remove main worktree at \(url.path)."
        case .notAWorktree(let url):
            return "The path \(url.path) is not a registered secondary worktree."
        case .invalidWorktreePath(let url):
            return "The worktree path \(url.path) is invalid."
        }
    }
}

public protocol GitServiceProtocol: Sendable {
    func currentBranch(at repoPath: URL) async throws -> String
    func status(at repoPath: URL) async throws -> GitStatus
    func diff(at repoPath: URL, staged: Bool) async throws -> [FileDiff]
    func diffStat(at repoPath: URL) async throws -> GitDiffStat
    func listWorktrees(at repoPath: URL) async throws -> [GitWorktree]
    func createWorktree(basePath: URL, branch: String, destination: URL) async throws -> GitWorktree
    func removeWorktree(at path: URL, in repoPath: URL, branch: String, deleteBranch: Bool) async throws

    /// `git add -- <paths>`.
    func stage(paths: [String], at repoPath: URL) async throws
    /// `git restore --staged -- <paths>`.
    func unstage(paths: [String], at repoPath: URL) async throws
    /// Discards local changes to `paths`. Tracked files are restored from
    /// the index/HEAD (`git restore --worktree`); untracked files are
    /// removed from disk (`git clean -f`), since `restore` cannot undo a
    /// file that was never tracked. Irreversible — callers must confirm.
    func discard(paths: [String], at repoPath: URL) async throws
    /// `git commit -m <message>`. Throws `.nothingToCommit` when there is
    /// nothing staged.
    func commit(message: String, at repoPath: URL) async throws
    /// `git push`, automatically adding `--set-upstream origin <branch>`
    /// when the branch has no upstream configured yet — the caller never
    /// has to decide this itself.
    func push(branch: String, at repoPath: URL) async throws
    /// `git fetch`, used to refresh remote-tracking refs before creating a
    /// worktree from them.
    func fetch(at repoPath: URL) async throws

    /// One page of `git log`, newest first. `ref` defaults to `HEAD` when
    /// `nil`. A repository with no commits yet returns `[]` rather than
    /// throwing — an empty history is a state, not a failure.
    func log(at repoPath: URL, ref: String?, skip: Int, maxCount: Int) async throws -> [GitCommit]

    /// The files a single commit touched, with their diff hunks.
    func commitDetail(sha: String, at repoPath: URL) async throws -> GitCommitDetail

    /// SHAs reachable from `ref` but not from its upstream — the commits that
    /// exist only locally. Best-effort: a branch with no upstream configured
    /// yields `[]` rather than an error, since "no upstream" is normal.
    func unpushedSHAs(at repoPath: URL, ref: String?) async throws -> Set<String>

    /// The `origin` remote's URL, or `nil` when the repo has no origin.
    /// Fetched once per repo and paired with the pure
    /// `GitService.webURL(forRemote:commitSHA:)` to build per-commit links.
    func remoteURL(at repoPath: URL) async throws -> String?

    /// Files touched since `since`, with a total edit count (additions +
    /// deletions summed across every non-merge commit that changed them) —
    /// Home's Hot files widget. Renames count as one path per side, the same
    /// tradeoff `--numstat` itself makes.
    func fileChurn(at repoPath: URL, since: Date) async throws -> [String: Int]

    /// `git rev-parse --git-path hooks` — the hooks directory git will
    /// actually consult, which is *not* `.git/hooks` when `core.hooksPath`
    /// is set at any scope.
    func currentHooksPath(at repoPath: URL) async throws -> String

    /// SHAs reachable from `branch` but not from `base` — i.e. the commits
    /// made on that branch since it diverged. Used to attribute commits to
    /// the agent session working in that branch's worktree.
    ///
    /// Best-effort: an unknown ref yields `[]` rather than an error, because
    /// a session's branch may have been pruned already.
    func commitsOnBranch(_ branch: String, notOn base: String, at repoPath: URL) async throws -> Set<String>

    /// Retrieves one page of commits across all branches with topological ordering for graph visualization.
    func logGraph(at repoPath: URL, skip: Int, maxCount: Int) async throws -> [GitCommit]

    /// Lists all local and remote branches with tip SHAs and current checkout status.
    func branches(at repoPath: URL) async throws -> [GitBranch]

    /// The repository's configured default branch. Prefers `origin/HEAD`,
    /// then conventional local branch names, then the main worktree branch.
    func defaultBranch(at repoPath: URL) async throws -> String

    /// The complete working-copy delta since `HEAD` diverged from `base`.
    /// Includes committed, staged, unstaged, and untracked files.
    func changesCompared(to base: String, at repoPath: URL) async throws -> [GitCommitFileChange]

    /// Working tree versus `HEAD`: everything uncommitted, in the same shape
    /// as `changesCompared(to:at:)` so both review scopes render identically.
    func uncommittedChanges(at repoPath: URL) async throws -> [GitCommitFileChange]

    /// Safe branch mutations used by the session Git sidebar. Callers are
    /// responsible for refusing a checkout while the working tree is dirty.
    func checkout(branch: String, at repoPath: URL) async throws
    func createAndCheckoutBranch(named branch: String, at repoPath: URL) async throws
    func deleteBranch(_ branch: String, force: Bool, at repoPath: URL) async throws

    /// Whether every commit on `branch` is already reachable from `base`.
    func isBranchMerged(_ branch: String, into base: String, at repoPath: URL) async throws -> Bool

    // MARK: Commit attribution

    /// `commit(message:at:)` with extra environment for the `git` process —
    /// how Flotilla's commit buttons run the same attribution hooks as an
    /// agent's own commits.
    func commit(message: String, at repoPath: URL, environment: [String: String]) async throws

    /// The attribution markers each commit *adds* under `.flotilla/sessions`,
    /// keyed by SHA. Commits that add none are absent, and merges are skipped:
    /// their markers belong to the commits they merge.
    func addedAttributionMarkers(forCommits shas: [String], at repoPath: URL) async throws -> [String: [String]]

    /// `git show <revision>:<path>`, or `nil` when the file isn't there.
    func fileContents(at repoPath: URL, path: String, revision: String) async throws -> String?

    /// Author identity of every non-merge commit reachable from any ref and
    /// committed at or after `since`.
    func commitIdentities(at repoPath: URL, since: Date) async throws -> [GitCommitIdentity]

    /// `git patch-id --stable` of one commit's change; `nil` for an empty one.
    func patchID(ofCommit sha: String, at repoPath: URL) async throws -> String?

    /// `git patch-id --stable` of the combined change from `base` — the empty
    /// tree when `nil` — to `tip`: what squashing that range produces.
    func patchID(from base: String?, to tip: String, at repoPath: URL) async throws -> String?

    /// The repository's shared git directory with symlinks resolved — the
    /// same for every worktree of one repository, and spelled the way the
    /// attribution hooks' `pwd -P` spells it.
    func commonGitDirectory(at repoPath: URL) async throws -> String?
}

/// Defaults for test doubles and previews, which have no repository to ask.
public extension GitServiceProtocol {
    func commit(message: String, at repoPath: URL, environment: [String: String]) async throws {
        try await commit(message: message, at: repoPath)
    }

    func addedAttributionMarkers(forCommits shas: [String], at repoPath: URL) async throws -> [String: [String]] {
        [:]
    }

    func fileContents(at repoPath: URL, path: String, revision: String) async throws -> String? {
        nil
    }

    func commitIdentities(at repoPath: URL, since: Date) async throws -> [GitCommitIdentity] {
        []
    }

    func patchID(ofCommit sha: String, at repoPath: URL) async throws -> String? {
        nil
    }

    func patchID(from base: String?, to tip: String, at repoPath: URL) async throws -> String? {
        nil
    }

    func commonGitDirectory(at repoPath: URL) async throws -> String? {
        nil
    }
}

public extension GitServiceProtocol {
    /// Fetches staged and unstaged states independently, retaining both when
    /// the same file has changes in each area. Untracked text files receive
    /// a synthetic all-added hunk because plain `git diff` omits them.
    func changes(at repoPath: URL) async throws -> GitChangesSnapshot {
        async let statusRequest = status(at: repoPath)
        async let stagedRequest = diff(at: repoPath, staged: true)
        async let unstagedRequest = diff(at: repoPath, staged: false)
        let (status, staged, unstaged) = try await (statusRequest, stagedRequest, unstagedRequest)
        let untracked = status.entries
            .filter(\.isUntracked)
            .map { entry -> FileDiff in
                let url = repoPath.appendingPathComponent(entry.path)
                guard let data = try? Data(contentsOf: url), !data.contains(0) else {
                    return FileDiff(
                        path: entry.path,
                        hunks: [FileDiffHunk(header: "@@ untracked binary file @@", lines: [])],
                        stage: .untracked
                    )
                }
                let text = String(decoding: data, as: UTF8.self)
                let lines = syntheticAddedLines(from: text)
                return FileDiff(
                    path: entry.path,
                    hunks: [FileDiffHunk(header: "@@ new untracked file @@", lines: lines)],
                    stage: .untracked
                )
            }
        return GitChangesSnapshot(status: status, staged: staged, unstaged: unstaged, untracked: untracked)
    }
}

/// Real git integration backed by Rust `flotilla-core::git` (`Git`).
public struct GitService: GitServiceProtocol {
    private let core: FlotillaCore.Git

    public init(environmentOverrides: [String: String] = [:], gitExecutable: URL? = nil) {
        self.core = FlotillaCore.Git(executable: gitExecutable?.path, environmentOverrides: environmentOverrides)
    }

    public init(runner: ProcessCommandRunner, gitExecutable: URL? = nil) {
        self.init(environmentOverrides: runner.environmentOverrides, gitExecutable: gitExecutable)
    }

    public static func sweepWorktreeTrash(in baseDirectory: URL) {
        FlotillaCore.sweepWorktreeTrash(baseDirectory: baseDirectory.path)
    }

    private func call<T: Sendable>(_ body: @escaping @Sendable (FlotillaCore.Git) throws -> T) async throws -> T {
        let git = self.core
        return try await CoreCommandRunner.runBlocking {
            do {
                return try body(git)
            } catch let err as FlotillaCore.GitError {
                throw Self.mapError(err)
            }
        }
    }

    public func currentBranch(at repoPath: URL) async throws -> String {
        try await call { try $0.currentBranch(repoPath: repoPath.path) }
    }

    public func status(at repoPath: URL) async throws -> GitStatus {
        try await call {
            GitStatus(entries: try $0.status(repoPath: repoPath.path).map(Self.mapStatusEntry))
        }
    }

    public func diff(at repoPath: URL, staged: Bool) async throws -> [FileDiff] {
        try await call {
            try $0.diff(repoPath: repoPath.path, staged: staged).map(Self.mapFileDiff)
        }
    }

    public func changes(at repoPath: URL) async throws -> GitChangesSnapshot {
        try await call {
            let snap = try $0.changes(repoPath: repoPath.path)
            return GitChangesSnapshot(
                status: GitStatus(entries: snap.status.map(Self.mapStatusEntry)),
                staged: snap.staged.map(Self.mapFileDiff),
                unstaged: snap.unstaged.map(Self.mapFileDiff),
                untracked: snap.untracked.map(Self.mapFileDiff)
            )
        }
    }

    public func diffStat(at repoPath: URL) async throws -> GitDiffStat {
        try await call { Self.mapDiffStat(try $0.diffStat(repoPath: repoPath.path)) }
    }

    public func listWorktrees(at repoPath: URL) async throws -> [GitWorktree] {
        try await call { try $0.listWorktrees(repoPath: repoPath.path).map(Self.mapWorktree) }
    }

    public func createWorktree(basePath: URL, branch: String, destination: URL) async throws -> GitWorktree {
        try await call {
            Self.mapWorktree(try $0.createWorktree(basePath: basePath.path, branch: branch, destination: destination.path))
        }
    }

    public func removeWorktree(at path: URL, in repoPath: URL, branch: String, deleteBranch: Bool) async throws {
        try await call {
            try $0.removeWorktree(path: path.path, repoPath: repoPath.path, branch: branch, deleteBranch: deleteBranch)
        }
    }

    public func stage(paths: [String], at repoPath: URL) async throws {
        try await call { try $0.stage(paths: paths, repoPath: repoPath.path) }
    }

    public func unstage(paths: [String], at repoPath: URL) async throws {
        try await call { try $0.unstage(paths: paths, repoPath: repoPath.path) }
    }

    public func discard(paths: [String], at repoPath: URL) async throws {
        try await call { try $0.discard(paths: paths, repoPath: repoPath.path) }
    }

    public func commit(message: String, at repoPath: URL) async throws {
        try await commit(message: message, at: repoPath, environment: [:])
    }

    public func commit(message: String, at repoPath: URL, environment: [String: String]) async throws {
        try await call { try $0.commit(message: message, repoPath: repoPath.path, extraEnvironment: environment) }
    }

    public func push(branch: String, at repoPath: URL) async throws {
        try await call { try $0.push(branch: branch, repoPath: repoPath.path) }
    }

    public func fetch(at repoPath: URL) async throws {
        try await call { try $0.fetch(repoPath: repoPath.path) }
    }

    public func log(at repoPath: URL, ref: String? = nil, skip: Int = 0, maxCount: Int = 100) async throws -> [GitCommit] {
        try await call {
            try $0.log(repoPath: repoPath.path, refName: ref, skip: Int64(skip), maxCount: Int64(maxCount)).map(Self.mapCommit)
        }
    }

    public func commitDetail(sha: String, at repoPath: URL) async throws -> GitCommitDetail {
        try await call {
            let d = try $0.commitDetail(sha: sha, repoPath: repoPath.path)
            return GitCommitDetail(commit: Self.mapCommit(d.commit), files: d.files.map(Self.mapCommitDetailFile))
        }
    }

    public func unpushedSHAs(at repoPath: URL, ref: String? = nil) async throws -> Set<String> {
        try await call { Set(try $0.unpushedShas(repoPath: repoPath.path, refName: ref)) }
    }

    public func commitsOnBranch(_ branch: String, notOn base: String, at repoPath: URL) async throws -> Set<String> {
        try await call { Set(try $0.commitsOnBranch(branch: branch, base: base, repoPath: repoPath.path)) }
    }

    public func addedAttributionMarkers(forCommits shas: [String], at repoPath: URL) async throws -> [String: [String]] {
        try await call {
            let entries = try $0.addedAttributionMarkers(shas: shas, repoPath: repoPath.path)
            return Dictionary(uniqueKeysWithValues: entries.map { ($0.sha, $0.markers) })
        }
    }

    public func fileContents(at repoPath: URL, path: String, revision: String) async throws -> String? {
        try await call { try $0.fileContents(repoPath: repoPath.path, path: path, revision: revision) }
    }

    public func commitIdentities(at repoPath: URL, since: Date) async throws -> [GitCommitIdentity] {
        let unix = Int64(since.timeIntervalSince1970)
        return try await call {
            try $0.commitIdentities(repoPath: repoPath.path, sinceUnix: unix).map {
                GitCommitIdentity(sha: $0.sha, authorEmail: $0.authorEmail, authorTime: Int($0.authorTime))
            }
        }
    }

    public func patchID(ofCommit sha: String, at repoPath: URL) async throws -> String? {
        try await call { try $0.patchIdOfCommit(sha: sha, repoPath: repoPath.path) }
    }

    public func patchID(from base: String?, to tip: String, at repoPath: URL) async throws -> String? {
        try await call { try $0.patchIdRange(base: base, tip: tip, repoPath: repoPath.path) }
    }

    public func commonGitDirectory(at repoPath: URL) async throws -> String? {
        try await call { try $0.commonGitDirectory(repoPath: repoPath.path) }
    }

    public func currentHooksPath(at repoPath: URL) async throws -> String {
        try await call { try $0.currentHooksPath(repoPath: repoPath.path) }
    }

    public func remoteURL(at repoPath: URL) async throws -> String? {
        try await call { try $0.remoteUrl(repoPath: repoPath.path) }
    }

    public func fileChurn(at repoPath: URL, since: Date) async throws -> [String: Int] {
        let unix = Int64(since.timeIntervalSince1970)
        return try await call {
            let entries = try $0.fileChurn(repoPath: repoPath.path, sinceUnix: unix)
            return Dictionary(uniqueKeysWithValues: entries.map { ($0.path, Int($0.lines)) })
        }
    }

    public func logGraph(at repoPath: URL, skip: Int = 0, maxCount: Int = 500) async throws -> [GitCommit] {
        try await call {
            try $0.logGraph(repoPath: repoPath.path, skip: Int64(skip), maxCount: Int64(maxCount)).map(Self.mapCommit)
        }
    }

    public func branches(at repoPath: URL) async throws -> [GitBranch] {
        try await call { try $0.branches(repoPath: repoPath.path).map(Self.mapBranch) }
    }

    public func defaultBranch(at repoPath: URL) async throws -> String {
        try await call { try $0.defaultBranch(repoPath: repoPath.path) }
    }

    public func changesCompared(to base: String, at repoPath: URL) async throws -> [GitCommitFileChange] {
        try await call { try $0.changesCompared(base: base, repoPath: repoPath.path).map(Self.mapCommitDetailFile) }
    }

    public func uncommittedChanges(at repoPath: URL) async throws -> [GitCommitFileChange] {
        try await call { try $0.uncommittedChanges(repoPath: repoPath.path).map(Self.mapCommitDetailFile) }
    }

    public func checkout(branch: String, at repoPath: URL) async throws {
        try await call { try $0.checkout(branch: branch, repoPath: repoPath.path) }
    }

    public func createAndCheckoutBranch(named branch: String, at repoPath: URL) async throws {
        try await call { try $0.createAndCheckoutBranch(branch: branch, repoPath: repoPath.path) }
    }

    public func deleteBranch(_ branch: String, force: Bool, at repoPath: URL) async throws {
        try await call { try $0.deleteBranch(branch: branch, force: force, repoPath: repoPath.path) }
    }

    public func isBranchMerged(_ branch: String, into base: String, at repoPath: URL) async throws -> Bool {
        try await call { try $0.isBranchMerged(branch: branch, base: base, repoPath: repoPath.path) }
    }

    // MARK: - Mapping helpers

    private static func mapError(_ error: FlotillaCore.GitError) -> GitServiceError {
        switch error {
        case let .CommandFailed(exitCode, stderr): return .commandFailed(exitCode: exitCode, stderr: stderr)
        case let .BranchAlreadyExists(branch): return .branchAlreadyExists(branch)
        case let .WorktreePathAlreadyExists(path): return .worktreePathAlreadyExists(URL(fileURLWithPath: path))
        case .NothingToCommit: return .nothingToCommit
        case let .PushRejected(stderr): return .pushRejected(stderr: stderr)
        case .NoRemoteConfigured: return .noRemoteConfigured
        case let .CommitNotFound(sha): return .commitNotFound(sha)
        case let .CannotRemoveMainWorktree(path): return .cannotRemoveMainWorktree(URL(fileURLWithPath: path))
        case let .NotAWorktree(path): return .notAWorktree(URL(fileURLWithPath: path))
        case let .InvalidWorktreePath(path): return .invalidWorktreePath(URL(fileURLWithPath: path))
        }
    }

    private static func mapStatusEntry(_ e: FlotillaCore.GitStatusEntry) -> GitStatusEntry {
        GitStatusEntry(path: e.path, indexStatus: e.indexStatus.first ?? " ", worktreeStatus: e.worktreeStatus.first ?? " ")
    }

    private static func mapDiffStat(_ s: FlotillaCore.GitDiffStat) -> GitDiffStat {
        GitDiffStat(files: Int(s.files), additions: Int(s.additions), deletions: Int(s.deletions))
    }

    private static func mapHunk(_ h: FlotillaCore.FileDiffHunk) -> FileDiffHunk {
        FileDiffHunk(header: h.header, lines: h.lines)
    }

    private static func mapFileDiff(_ d: FlotillaCore.FileDiff) -> FileDiff {
        let stage: FileDiff.Stage = switch d.stage {
        case .staged: .staged
        case .unstaged: .unstaged
        case .untracked: .untracked
        }
        return FileDiff(path: d.path, hunks: d.hunks.map(mapHunk), stage: stage)
    }

    private static func mapWorktree(_ w: FlotillaCore.GitWorktree) -> GitWorktree {
        GitWorktree(branch: w.branch, path: URL(fileURLWithPath: w.path), isMainWorktree: w.isMainWorktree)
    }

    private static func mapBranch(_ b: FlotillaCore.GitBranch) -> GitBranch {
        GitBranch(
            name: b.name,
            isCurrent: b.isCurrent,
            isRemote: b.isRemote,
            tipSHA: b.tipSha,
            lastCommitDate: b.lastCommitDate.map(Date.init(timeIntervalSince1970:)) ?? .distantPast
        )
    }

    private static func mapCommit(_ c: FlotillaCore.GitCommit) -> GitCommit {
        let refs = c.refs.map { r -> GitCommitRef in
            let kind: GitCommitRef.Kind = switch r.kind {
            case .head: .head
            case .localBranch: .localBranch
            case .remoteBranch: .remoteBranch
            case .tag: .tag
            }
            return GitCommitRef(name: r.name, kind: kind)
        }
        return GitCommit(
            sha: c.sha,
            shortSHA: c.shortSha,
            parents: c.parents,
            authorName: c.authorName,
            authorEmail: c.authorEmail,
            authorDate: Date(timeIntervalSince1970: c.authorDate),
            committerName: c.committerName,
            committerEmail: c.committerEmail,
            committerDate: Date(timeIntervalSince1970: c.committerDate),
            refs: refs,
            subject: c.subject,
            body: c.body,
            trailers: c.trailers,
            stat: mapDiffStat(c.stat),
            changedFileCount: Int(c.changedFileCount)
        )
    }

    private static func mapCommitDetailFile(_ f: FlotillaCore.GitCommitDetailFile) -> GitCommitFileChange {
        let kind: GitCommitFileChange.Kind = switch f.kind {
        case .added: .added
        case .modified: .modified
        case .deleted: .deleted
        case .renamed: .renamed
        case .copied: .copied
        case .typeChanged: .typeChanged
        case .unmerged: .unmerged
        }
        return GitCommitFileChange(path: f.path, previousPath: f.previousPath, kind: kind, hunks: f.hunks.map(mapHunk))
    }

    public static func parseBranches(_ output: String) -> [GitBranch] {
        var branches: [GitBranch] = []
        for line in output.split(separator: "\n", omittingEmptySubsequences: true) {
            let parts = line.split(separator: "\t", omittingEmptySubsequences: false).map(String.init)
            guard parts.count >= 4 else { continue }
            let name = parts[0]
            let isCurrent = parts[1] == "*"
            let tipSHA = parts[2]
            let fullRef = parts[3]
            let isRemote = fullRef.hasPrefix("refs/remotes/")
            let lastCommitDate = parts.count >= 5
                ? TimeInterval(parts[4]).map(Date.init(timeIntervalSince1970:)) ?? .distantPast
                : .distantPast
            if name.hasSuffix("/HEAD") { continue }
            branches.append(GitBranch(
                name: name,
                isCurrent: isCurrent,
                isRemote: isRemote,
                tipSHA: tipSHA,
                lastCommitDate: lastCommitDate
            ))
        }
        return branches
    }

    /// Parses `git diff --numstat` output: one `added<TAB>deleted<TAB>path`
    /// line per file, with `-` in place of a count for binary files (which
    /// contribute zero). `public` for the same direct unit-testability
    /// reason as `parseUnifiedDiff`.
    public static func parseNumstat(_ raw: String) -> GitDiffStat {
        var stat = GitDiffStat(files: 0, additions: 0, deletions: 0)
        for rawLine in raw.split(separator: "\n", omittingEmptySubsequences: true) {
            let fields = rawLine.split(separator: "\t")
            guard fields.count >= 2,
                  let added = Int(fields[0]),
                  let deleted = Int(fields[1]) else { continue }
            stat = stat + GitDiffStat(files: 1, additions: added, deletions: deleted)
        }
        return stat
    }

    /// `public` (not just `internal`) specifically so it's directly unit
    /// testable with crafted multi-file/multi-hunk input — exercising this
    /// only through a real git repo would make edge cases hard to set up
    /// precisely.
    public static func parseUnifiedDiff(_ raw: String) -> [FileDiff] {
        var diffs: [FileDiff] = []
        var currentPath: String?
        var currentHunks: [FileDiffHunk] = []
        var currentHunkHeader: String?
        var currentHunkLines: [String] = []

        func flushHunk() {
            if let header = currentHunkHeader {
                currentHunks.append(FileDiffHunk(header: header, lines: currentHunkLines))
            }
            currentHunkHeader = nil
            currentHunkLines = []
        }

        func flushFile() {
            flushHunk()
            if let path = currentPath {
                diffs.append(FileDiff(path: path, hunks: currentHunks))
            }
            currentPath = nil
            currentHunks = []
        }

        for line in raw.split(separator: "\n", omittingEmptySubsequences: false) {
            let text = String(line)
            if text.hasPrefix("diff --git ") {
                flushFile()
                let rest = String(text.dropFirst("diff --git ".count))
                currentPath = extractDiffDestinationPath(rest)
            } else if text.hasPrefix("+++ ") {
                let remainder = String(text.dropFirst("+++ ".count)).trimmingCharacters(in: .whitespaces)
                if remainder == "/dev/null" {
                    if currentPath == nil { currentPath = nil }
                } else if remainder.hasPrefix("\"b/") {
                    let quoted = "\"" + remainder.dropFirst("\"b/".count)
                    currentPath = unquotePath(quoted)
                } else if remainder.hasPrefix("b/") {
                    currentPath = unquotePath(String(remainder.dropFirst("b/".count)))
                } else {
                    currentPath = unquotePath(remainder)
                }
            } else if text.hasPrefix("@@ ") {
                flushHunk()
                currentHunkHeader = text
            } else if currentHunkHeader != nil {
                currentHunkLines.append(text)
            }
        }
        flushFile()
        return diffs
    }

    private static func extractDiffDestinationPath(_ rest: String) -> String? {
        if let range = rest.range(of: "\" \"b/") {
            let quotedDst = String(rest[rest.index(after: range.lowerBound)...])
            if quotedDst.hasPrefix("\"b/") {
                return unquotePath("\"" + quotedDst.dropFirst("\"b/".count))
            }
            return unquotePath(quotedDst)
        }
        if let range = rest.range(of: " \"b/") {
            let quotedDst = String(rest[range.upperBound...])
            return unquotePath("\"" + quotedDst)
        }
        if let range = rest.range(of: " b/") {
            let rawDst = String(rest[range.upperBound...])
            return unquotePath(rawDst)
        }
        let components = rest.split(separator: " ")
        if let destination = components.last {
            let rawPath = String(destination)
            if rawPath.hasPrefix("b/") {
                return unquotePath(String(rawPath.dropFirst(2)))
            } else if rawPath.hasPrefix("\"b/") {
                return unquotePath("\"" + rawPath.dropFirst(3))
            }
            return unquotePath(rawPath)
        }
        return nil
    }

    /// Unquotes a C-style quoted path as emitted by git in porcelain output or diffs.
    /// Handles C escapes (\a, \b, \t, \n, \v, \f, \r, \", \\) and octal byte sequences (\OOO).
    public static func unquotePath(_ input: String) -> String {
        let trimmed = input.trimmingCharacters(in: .whitespaces)
        guard trimmed.hasPrefix("\"") && trimmed.hasSuffix("\"") && trimmed.count >= 2 else {
            return input
        }
        let inner = trimmed.dropFirst().dropLast()
        var bytes = [UInt8]()
        var i = inner.startIndex
        while i < inner.endIndex {
            let ch = inner[i]
            if ch == "\\" {
                let nextIndex = inner.index(after: i)
                guard nextIndex < inner.endIndex else {
                    bytes.append(UInt8(ascii: "\\"))
                    break
                }
                let nextCh = inner[nextIndex]
                switch nextCh {
                case "a":
                    bytes.append(0x07)
                    i = inner.index(after: nextIndex)
                case "b":
                    bytes.append(0x08)
                    i = inner.index(after: nextIndex)
                case "t":
                    bytes.append(0x09)
                    i = inner.index(after: nextIndex)
                case "n":
                    bytes.append(0x0A)
                    i = inner.index(after: nextIndex)
                case "v":
                    bytes.append(0x0B)
                    i = inner.index(after: nextIndex)
                case "f":
                    bytes.append(0x0C)
                    i = inner.index(after: nextIndex)
                case "r":
                    bytes.append(0x0D)
                    i = inner.index(after: nextIndex)
                case "\"":
                    bytes.append(UInt8(ascii: "\""))
                    i = inner.index(after: nextIndex)
                case "\\":
                    bytes.append(UInt8(ascii: "\\"))
                    i = inner.index(after: nextIndex)
                case "0"..."7":
                    var octalStr = String(nextCh)
                    var cur = inner.index(after: nextIndex)
                    while cur < inner.endIndex && octalStr.count < 3 {
                        let c = inner[cur]
                        if c >= "0" && c <= "7" {
                            octalStr.append(c)
                            cur = inner.index(after: cur)
                        } else {
                            break
                        }
                    }
                    if let val = UInt8(octalStr, radix: 8) {
                        bytes.append(val)
                    }
                    i = cur
                default:
                    bytes.append(UInt8(ascii: "\\"))
                    bytes.append(contentsOf: String(nextCh).utf8)
                    i = inner.index(after: nextIndex)
                }
            } else {
                bytes.append(contentsOf: String(ch).utf8)
                i = inner.index(after: i)
            }
        }
        return String(bytes: bytes, encoding: .utf8) ?? String(decoding: bytes, as: UTF8.self)
    }
}
