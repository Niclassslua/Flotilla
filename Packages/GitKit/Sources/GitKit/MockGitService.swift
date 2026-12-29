import Foundation

/// Scriptable stand-in for `GitServiceProtocol`, used by higher-level view
/// model tests and `UI_TESTING=1` runs so they never touch a real repo.
public final class MockGitService: GitServiceProtocol, @unchecked Sendable {
    public var branchToReturn = "main"
    public var defaultBranchToReturn = "main"
    public var statusToReturn = GitStatus(entries: [])
    public var diffToReturn: [FileDiff] = []
    public var stagedDiffToReturn: [FileDiff]?
    public var unstagedDiffToReturn: [FileDiff]?
    public var diffStatToReturn = GitDiffStat(additions: 0, deletions: 0)
    public var comparisonChangesToReturn: [GitCommitFileChange] = []
    public var uncommittedChangesToReturn: [GitCommitFileChange] = []
    public var worktreesToReturn: [GitWorktree] = []
    public var logToReturn: [GitCommit] = []
    public var graphLogToReturn: [GitCommit] = []
    public var branchesToReturn: [GitBranch] = []
    /// When `nil`, `commitDetail` synthesizes a file-less detail from
    /// `logToReturn`, so tests that only care about selection don't have to
    /// script a whole detail payload.
    public var commitDetailToReturn: GitCommitDetail?
    public var unpushedSHAsToReturn: Set<String> = []
    public var remoteURLToReturn: String?
    public var hooksPathToReturn = ".git/hooks"
    /// Keyed by branch name — the SHAs that branch owns exclusively.
    public var commitsOnBranchToReturn: [String: Set<String>] = [:]
    public var mergedBranchesToReturn: Set<String> = []
    public var errorToThrow: Error?

    @Locked public private(set) var createWorktreeCalls: [(basePath: URL, branch: String, destination: URL)] = []
    @Locked public private(set) var removeWorktreeCalls: [(path: URL, repoPath: URL, branch: String, deleteBranch: Bool)] = []
    @Locked public private(set) var stageCalls: [(paths: [String], repoPath: URL)] = []
    @Locked public private(set) var unstageCalls: [(paths: [String], repoPath: URL)] = []
    @Locked public private(set) var discardCalls: [(paths: [String], repoPath: URL)] = []
    @Locked public private(set) var commitCalls: [(message: String, repoPath: URL)] = []
    @Locked public private(set) var pushCalls: [(branch: String, repoPath: URL)] = []
    @Locked public private(set) var fetchCalls: [URL] = []
    @Locked public private(set) var logCalls: [(repoPath: URL, ref: String?, skip: Int, maxCount: Int)] = []
    @Locked public private(set) var logGraphCalls: [(repoPath: URL, skip: Int, maxCount: Int)] = []
    @Locked public private(set) var branchesCalls: [URL] = []
    @Locked public private(set) var commitDetailCalls: [(sha: String, repoPath: URL)] = []
    @Locked public private(set) var commitsOnBranchCalls: [(branch: String, base: String, repoPath: URL)] = []
    @Locked public private(set) var comparisonCalls: [(base: String, repoPath: URL)] = []
    @Locked public private(set) var uncommittedChangeCalls: [URL] = []
    @Locked public private(set) var checkoutCalls: [(branch: String, repoPath: URL)] = []
    @Locked public private(set) var createBranchCalls: [(branch: String, repoPath: URL)] = []
    @Locked public private(set) var deleteBranchCalls: [(branch: String, force: Bool, repoPath: URL)] = []
    @Locked public private(set) var mergedBranchCalls: [(branch: String, base: String, repoPath: URL)] = []

    public init() {}

    public func currentBranch(at repoPath: URL) async throws -> String {
        if let errorToThrow { throw errorToThrow }
        return branchToReturn
    }

    public func status(at repoPath: URL) async throws -> GitStatus {
        if let errorToThrow { throw errorToThrow }
        return statusToReturn
    }

    public func diff(at repoPath: URL, staged: Bool) async throws -> [FileDiff] {
        if let errorToThrow { throw errorToThrow }
        if staged, let stagedDiffToReturn { return stagedDiffToReturn }
        if !staged, let unstagedDiffToReturn { return unstagedDiffToReturn }
        return diffToReturn
    }

    public func diffStat(at repoPath: URL) async throws -> GitDiffStat {
        if let errorToThrow { throw errorToThrow }
        return diffStatToReturn
    }

    public func listWorktrees(at repoPath: URL) async throws -> [GitWorktree] {
        if let errorToThrow { throw errorToThrow }
        return worktreesToReturn
    }

    public func createWorktree(basePath: URL, branch: String, destination: URL) async throws -> GitWorktree {
        createWorktreeCalls.append((basePath, branch, destination))
        if let errorToThrow { throw errorToThrow }
        try? FileManager.default.createDirectory(at: destination, withIntermediateDirectories: true)
        let wt = GitWorktree(branch: branch, path: destination, isMainWorktree: false)
        if !worktreesToReturn.contains(where: { $0.path == destination }) {
            worktreesToReturn.append(wt)
        }
        return wt
    }

    public func removeWorktree(at path: URL, in repoPath: URL, branch: String, deleteBranch: Bool) async throws {
        removeWorktreeCalls.append((path, repoPath, branch, deleteBranch))
        if let errorToThrow { throw errorToThrow }
    }

    public func stage(paths: [String], at repoPath: URL) async throws {
        stageCalls.append((paths, repoPath))
        if let errorToThrow { throw errorToThrow }
    }

    public func unstage(paths: [String], at repoPath: URL) async throws {
        unstageCalls.append((paths, repoPath))
        if let errorToThrow { throw errorToThrow }
    }

    public func discard(paths: [String], at repoPath: URL) async throws {
        discardCalls.append((paths, repoPath))
        if let errorToThrow { throw errorToThrow }
    }

    public func commit(message: String, at repoPath: URL) async throws {
        commitCalls.append((message, repoPath))
        if let errorToThrow { throw errorToThrow }
    }

    public func push(branch: String, at repoPath: URL) async throws {
        pushCalls.append((branch, repoPath))
        if let errorToThrow { throw errorToThrow }
    }

    public func fetch(at repoPath: URL) async throws {
        fetchCalls.append(repoPath)
        if let errorToThrow { throw errorToThrow }
    }

    public func log(at repoPath: URL, ref: String?, skip: Int, maxCount: Int) async throws -> [GitCommit] {
        logCalls.append((repoPath, ref, skip, maxCount))
        if let errorToThrow { throw errorToThrow }
        let source = !logToReturn.isEmpty ? logToReturn : graphLogToReturn
        guard skip < source.count else { return [] }
        return Array(source[skip..<min(skip + maxCount, source.count)])
    }

    public func commitDetail(sha: String, at repoPath: URL) async throws -> GitCommitDetail {
        commitDetailCalls.append((sha, repoPath))
        if let errorToThrow { throw errorToThrow }
        if let scripted = commitDetailToReturn { return scripted }
        let source = !logToReturn.isEmpty ? logToReturn : graphLogToReturn
        guard let commit = source.first(where: { $0.sha == sha }) else {
            throw GitServiceError.commitNotFound(sha)
        }
        return GitCommitDetail(commit: commit, files: [])
    }

    public func unpushedSHAs(at repoPath: URL, ref: String?) async throws -> Set<String> {
        if let errorToThrow { throw errorToThrow }
        return unpushedSHAsToReturn
    }

    public func remoteURL(at repoPath: URL) async throws -> String? {
        if let errorToThrow { throw errorToThrow }
        return remoteURLToReturn
    }

    public var fileChurnToReturn: [String: Int] = [:]
    public func fileChurn(at repoPath: URL, since: Date) async throws -> [String: Int] {
        if let errorToThrow { throw errorToThrow }
        return fileChurnToReturn
    }

    public func currentHooksPath(at repoPath: URL) async throws -> String {
        if let errorToThrow { throw errorToThrow }
        return hooksPathToReturn
    }

    public func commitsOnBranch(_ branch: String, notOn base: String, at repoPath: URL) async throws -> Set<String> {
        commitsOnBranchCalls.append((branch, base, repoPath))
        if let errorToThrow { throw errorToThrow }
        return commitsOnBranchToReturn[branch] ?? []
    }

    public func logGraph(at repoPath: URL, skip: Int, maxCount: Int) async throws -> [GitCommit] {
        logGraphCalls.append((repoPath, skip, maxCount))
        if let errorToThrow { throw errorToThrow }
        let source = graphLogToReturn.isEmpty ? logToReturn : graphLogToReturn
        return Array(source.dropFirst(skip).prefix(maxCount))
    }

    public func branches(at repoPath: URL) async throws -> [GitBranch] {
        branchesCalls.append(repoPath)
        if let errorToThrow { throw errorToThrow }
        return branchesToReturn
    }

    public func defaultBranch(at repoPath: URL) async throws -> String {
        if let errorToThrow { throw errorToThrow }
        return defaultBranchToReturn
    }

    public func changesCompared(to base: String, at repoPath: URL) async throws -> [GitCommitFileChange] {
        comparisonCalls.append((base, repoPath))
        if let errorToThrow { throw errorToThrow }
        return comparisonChangesToReturn
    }

    public func uncommittedChanges(at repoPath: URL) async throws -> [GitCommitFileChange] {
        uncommittedChangeCalls.append(repoPath)
        if let errorToThrow { throw errorToThrow }
        return uncommittedChangesToReturn
    }

    public func checkout(branch: String, at repoPath: URL) async throws {
        checkoutCalls.append((branch, repoPath))
        if let errorToThrow { throw errorToThrow }
        branchToReturn = branch
    }

    public func createAndCheckoutBranch(named branch: String, at repoPath: URL) async throws {
        createBranchCalls.append((branch, repoPath))
        if let errorToThrow { throw errorToThrow }
        branchToReturn = branch
    }

    public func deleteBranch(_ branch: String, force: Bool, at repoPath: URL) async throws {
        deleteBranchCalls.append((branch, force, repoPath))
        if let errorToThrow { throw errorToThrow }
    }

    public func isBranchMerged(_ branch: String, into base: String, at repoPath: URL) async throws -> Bool {
        mergedBranchCalls.append((branch, base, repoPath))
        if let errorToThrow { throw errorToThrow }
        return mergedBranchesToReturn.contains(branch)
    }
}

/// Scriptable stand-in for `GhServiceProtocol`.
public final class MockGhService: GhServiceProtocol, @unchecked Sendable {
    public var urlToReturn = URL(string: "https://github.com/example/example/pull/1")!
    public var errorToThrow: Error?

    @Locked public private(set) var createPullRequestCalls: [(title: String, body: String, base: String?, repoPath: URL)] = []

    public init() {}

    public func createPullRequest(title: String, body: String, base: String?, at repoPath: URL) async throws -> URL {
        createPullRequestCalls.append((title, body, base, repoPath))
        if let errorToThrow { throw errorToThrow }
        return urlToReturn
    }

    public var ciStatusByBranch: [String: CIStatus] = [:]
    public var ciErrorToThrow: Error?
    public var jobLogToReturn = ""
    public var jobLogError: Error?
    public var localTipToReturn: CILocalTip?
    @Locked public private(set) var ciStatusCalls: [String] = []

    public func ciStatus(forBranch branch: String, at repoPath: URL) async throws -> CIStatus? {
        ciStatusCalls.append(branch)
        if let ciErrorToThrow { throw ciErrorToThrow }
        return ciStatusByBranch[branch]
    }

    public func jobLog(jobID: Int, at repoPath: URL) async throws -> String {
        if let jobLogError { throw jobLogError }
        return jobLogToReturn
    }

    public func localTip(at repoPath: URL) async throws -> CILocalTip? {
        localTipToReturn
    }

    public var issuesToReturn: [GhIssue] = []
    public var issueErrorToThrow: Error?
    public private(set) var issueSearches: [String] = []

    public func openIssues(search: String, limit: Int, at repoPath: URL) async throws -> [GhIssue] {
        issueSearches.append(search)
        if let issueErrorToThrow { throw issueErrorToThrow }
        return Array(issuesToReturn.prefix(limit))
    }

    public func issue(number: Int, at repoPath: URL) async throws -> GhIssue {
        if let issueErrorToThrow { throw issueErrorToThrow }
        guard let issue = issuesToReturn.first(where: { $0.number == number }) else {
            throw GitServiceError.ghCommandFailed(exitCode: 1, stderr: "no issue #\(number)")
        }
        return issue
    }

    // MARK: Session sharing

    public var loginToReturn = "octocat"
    public var openPullRequestsToReturn: [GhPullRequestSummary] = []

    public func openPullRequests(limit: Int, at repoPath: URL) async throws -> [GhPullRequestSummary] {
        openPullRequestsToReturn
    }

    public var visibilityToReturn: RepositoryVisibility = .private
    public var pullRequestByBranch: [String: Int] = [:]
    public var shareErrorToThrow: Error?
    /// Comment id → body, as the fake PR holds them.
    @Locked public private(set) var comments: [Int: String] = [:]
    @Locked public private(set) var deletedCommentIDs: [Int] = []
    private var nextCommentID = 1000

    public func currentLogin(at repoPath: URL) async throws -> String {
        if let shareErrorToThrow { throw shareErrorToThrow }
        return loginToReturn
    }

    public func repositoryVisibility(at repoPath: URL) async throws -> RepositoryVisibility {
        visibilityToReturn
    }

    public func pullRequestNumber(forBranch branch: String, at repoPath: URL) async throws -> Int? {
        pullRequestByBranch[branch]
    }

    public func upsertComment(onPullRequest number: Int, body: String, commentID: Int?, at repoPath: URL) async throws -> Int {
        if let shareErrorToThrow { throw shareErrorToThrow }
        if let commentID, comments[commentID] != nil {
            comments[commentID] = body
            return commentID
        }
        nextCommentID += 1
        comments[nextCommentID] = body
        return nextCommentID
    }

    public func deleteComment(id: Int, at repoPath: URL) async throws {
        comments[id] = nil
        deletedCommentIDs.append(id)
    }
}

/// Serializes a recorded-call array. The mocks' async methods run on the
/// cooperative pool, so overlapping calls (e.g. a view model starting a load
/// per selection change) would otherwise append concurrently and corrupt it.
@propertyWrapper
public final class Locked<Value>: @unchecked Sendable {
    private let lock = NSLock()
    private var value: Value

    public init(wrappedValue: Value) {
        value = wrappedValue
    }

    public var wrappedValue: Value {
        get { lock.withLock { value } }
        _modify {
            lock.lock()
            defer { lock.unlock() }
            yield &value
        }
    }
}
