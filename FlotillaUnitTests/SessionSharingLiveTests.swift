import XCTest
import SessionKit
import GitKit
import ProcessKit
import TranscriptKit
@testable import Flotilla

/// Live end-to-end verification of session sharing: a real GitHub
/// repository, real `gh`, real Claude Code and Codex sessions, real resumes.
///
/// Opt-in and never part of `make test` or CI — it pushes to a remote, opens a
/// pull request and spends a few cents of model calls. Run with:
///
///     TEST_RUNNER_FLOTILLA_LIVE_SHARING_REPO=https://github.com/<owner>/<private-repo>.git \
///     TEST_RUNNER_FLOTILLA_LIVE_EVIDENCE_DIR=/path/to/evidence \
///     xcodebuild … test -only-testing:FlotillaUnitTests/SessionSharingLiveTests
///
/// Every step appends a line to `<evidence>/live-e2e.log`; agent answers and
/// the PR comment are saved beside it.
@MainActor
final class SessionSharingLiveTests: XCTestCase {
    private var remote: String!
    private var evidence: URL!
    private var root: URL!
    private let runner = ProcessCommandRunner(timeout: 300)
    private let path = PATHExecutableLocator.augmentedPATH(pathEnvironment: ProcessInfo.processInfo.environment["PATH"] ?? "")
    private var createdTranscripts: [URL] = []

    override func setUp() async throws {
        let environment = ProcessInfo.processInfo.environment
        guard let remote = environment["FLOTILLA_LIVE_SHARING_REPO"], !remote.isEmpty else {
            throw XCTSkip("Live sharing E2E runs only with FLOTILLA_LIVE_SHARING_REPO set.")
        }
        self.remote = remote
        evidence = URL(fileURLWithPath: environment["FLOTILLA_LIVE_EVIDENCE_DIR"] ?? NSTemporaryDirectory())
        try FileManager.default.createDirectory(at: evidence, withIntermediateDirectories: true)
        // /private/tmp, not /tmp: agents record the resolved cwd, and the
        // transcript location is derived from it.
        root = URL(fileURLWithPath: "/private/tmp/flotilla-live-e2e-\(UUID().uuidString.prefix(8))", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        for url in createdTranscripts { try? FileManager.default.removeItem(at: url) }
        if let root {
            removeClaudeProjectFolders(under: root)
            try? FileManager.default.removeItem(at: root)
        }
    }

    // MARK: Helpers

    private func log(_ line: String) {
        let stamped = "[\(Date().formatted(.iso8601))] \(line)\n"
        let file = evidence.appendingPathComponent("live-e2e.log")
        if let handle = try? FileHandle(forWritingTo: file) {
            handle.seekToEndOfFile()
            handle.write(Data(stamped.utf8))
            try? handle.close()
        } else {
            try? stamped.write(to: file, atomically: true, encoding: .utf8)
        }
    }

    private func save(_ text: String, as name: String) {
        try? text.write(to: evidence.appendingPathComponent(name), atomically: true, encoding: .utf8)
    }

    @discardableResult
    private func run(_ tool: String, _ arguments: [String], at directory: URL, allowFailure: Bool = false) async throws -> String {
        let result = try await runner.run([tool] + arguments, executable: URL(fileURLWithPath: "/usr/bin/env"), workingDirectory: directory, environment: ["PATH": path])
        if result.exitCode != 0 && !allowFailure {
            throw NSError(domain: tool, code: Int(result.exitCode), userInfo: [NSLocalizedDescriptionKey: "\(tool) \(arguments.prefix(3).joined(separator: " ")): \(result.stderr)\(result.stdout)"])
        }
        return result.stdout.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private func git(_ arguments: [String], at directory: URL) async throws -> String {
        try await run("git", arguments, at: directory)
    }

    // MARK: The scenario

    func testLiveShareReadTakeOverAcrossAgentsAndUnshare() async throws {
        let gh = try XCTUnwrap(PATHExecutableLocator().locate("gh").map { GhService(ghExecutable: $0) }, "gh is required")
        let runID = String(UUID().uuidString.prefix(6)).lowercased()
        let codeword = "AURORA-\(Int.random(in: 1000...9999))"
        let fakeToken = "ghp_" + String((0..<36).map { _ in "abcdefghijklmnopqrstuvwxyz0123456789".randomElement()! })
        log("=== live run \(runID) against \(remote!) — codeword \(codeword)")

        // 1. Sender: a real branch with a pushed commit, an open PR, and
        //    uncommitted work on top.
        let sender = root.appendingPathComponent("sender", isDirectory: true)
        try await git(["clone", "--quiet", remote, sender.path], at: root)
        let branch = "flotilla/live-e2e-\(runID)"
        try await git(["checkout", "-q", "-b", branch], at: sender)
        try "# Live E2E \(runID)\n".write(to: sender.appendingPathComponent("E2E-\(runID).md"), atomically: true, encoding: .utf8)
        try await git(["add", "-A"], at: sender)
        try await git(["-c", "user.name=Flotilla E2E", "-c", "user.email=e2e@example.invalid", "commit", "-q", "-m", "e2e \(runID)"], at: sender)
        try await git(["push", "-q", "-u", "origin", branch], at: sender)
        let prURL = try await run("gh", ["pr", "create", "--title", "Live E2E \(runID)", "--body", "Automated Flotilla sharing verification.", "--head", branch], at: sender)
        log("sender: branch \(branch) pushed, PR \(prURL)")
        try "uncommitted work \(runID)\n".write(to: sender.appendingPathComponent("WIP-\(runID).txt"), atomically: true, encoding: .utf8)
        try "# Live E2E \(runID)\nedited but not committed\n".write(to: sender.appendingPathComponent("E2E-\(runID).md"), atomically: true, encoding: .utf8)

        // 2. A real Claude Code session in the sender's checkout.
        let senderNativeID = UUID().uuidString.lowercased()
        let first = try await run("claude", [
            "-p", "Remember two facts for later: the codeword is \(codeword), and we chose Postgres as the database. My scratch token is \(fakeToken). Reply with just: noted",
            "--session-id", senderNativeID, "--model", "haiku",
        ], at: sender)
        log("sender: claude session \(senderNativeID) answered: \(first)")
        let senderTranscript = try XCTUnwrap(try ClaudeTranscriptCodec().transcriptURL(sessionID: senderNativeID, workingDirectory: sender))
        createdTranscripts.append(senderTranscript)
        XCTAssertTrue(try String(contentsOf: senderTranscript, encoding: .utf8).contains(fakeToken), "precondition: the secret is in the local transcript")

        let session = Session(
            title: "Live E2E \(runID)",
            goal: "Remember the codeword",
            agent: .claudeCode,
            projectID: UUID(),
            workingDirectory: sender,
            agentSessionID: senderNativeID
        )

        // 3. Share it, with the PR comment.
        let shareGit = ShareGit()
        let service = SessionShareService(shareGit: shareGit, ghService: gh)
        let draft = try await service.prepare(session)
        log("share draft: ref \(draft.refName), prompts \(draft.userTurns), masked \(draft.hits.map(\.rule)), PR #\(draft.pullRequest.map(String.init) ?? "none"), visibility \(draft.visibility.map(\.rawValue) ?? "?")")
        XCTAssertTrue(draft.hits.contains { $0.rule == "github-token" })
        XCTAssertNotNil(draft.pullRequest)
        let statusBefore = try await git(["status", "--porcelain"], at: sender)
        let (share, commentError) = try await service.publish(draft, linking: draft.pullRequest)
        XCTAssertNil(commentError)
        let statusAfter = try await git(["status", "--porcelain"], at: sender)
        XCTAssertEqual(statusAfter, statusBefore)
        log("published: snapshot \(share.lastSnapshotSHA), comment \(share.commentID.map(String.init) ?? "none"); sender status unchanged: \(statusAfter == statusBefore)")

        let lsRemote = try await git(["ls-remote", "origin", "refs/flotilla/*"], at: sender)
        log("ls-remote refs/flotilla/*: \(lsRemote)")
        XCTAssertTrue(lsRemote.contains(share.lastSnapshotSHA))
        let branches = try await run("gh", ["api", "repos/{owner}/{repo}/branches", "-q", ".[].name"], at: sender)
        XCTAssertFalse(branches.contains("flotilla/shares"), "shares never appear as branches")
        let commentBody = try await run("gh", ["api", "repos/{owner}/{repo}/issues/comments/\(try XCTUnwrap(share.commentID))", "-q", ".body"], at: sender)
        save(commentBody, as: "pr-comment.md")
        XCTAssertTrue(commentBody.contains(draft.refName))
        XCTAssertFalse(commentBody.contains(codeword))
        log("PR comment verified via GitHub API (saved pr-comment.md)")

        // 4. Recipient: a separate clone, list, read.
        let recipient = root.appendingPathComponent("recipient", isDirectory: true)
        try await git(["clone", "--quiet", remote, recipient.path], at: root)
        let importer = SharedSessionImporter(shareGit: shareGit, cacheDirectory: root.appendingPathComponent("cache"))
        let listings = try await importer.listShares(inProject: recipient)
        let listing = try XCTUnwrap(listings.first { $0.share.remoteRef == draft.refName })
        log("recipient: listed \(listings.count) share(s); ours by @\(listing.manifest?.sender.githubLogin ?? "?") \(listing.manifest?.code.hasUncommittedChanges == true ? "with uncommitted changes" : "")")
        let remoteTranscript = try await git(["show", "\(listing.share.sha):.flotilla-share/transcript.jsonl"], at: recipient)
        XCTAssertFalse(remoteTranscript.contains(fakeToken), "secret must not reach GitHub")
        XCTAssertFalse(remoteTranscript.contains(sender.path), "sender path must not reach GitHub")
        XCTAssertTrue(remoteTranscript.contains(codeword))
        log("transcript on GitHub: secret present=\(remoteTranscript.contains(fakeToken)), sender path present=\(remoteTranscript.contains(sender.path)), codeword present=\(remoteTranscript.contains(codeword))")
        let viewed = try await importer.transcript(of: listing)
        XCTAssertTrue(viewed.contains { if case let .userMessage(text, _) = $0 { text.contains(codeword) } else { false } })

        // Projectless read straight from the URL.
        let fromURL = try await importer.listShares(atRemoteURL: remote)
        XCTAssertTrue(fromURL.contains { $0.share.remoteRef == draft.refName })
        log("projectless: bare cache listed \(fromURL.count) share(s) from the URL")

        // 5. Take over into Claude Code and resume for real.
        let worktreeBase = root.appendingPathComponent("worktrees", isDirectory: true)
        let claudeBranch = await importer.defaultBranchName(for: try XCTUnwrap(listing.manifest), recipientLogin: "e2e-bob", in: recipient)
        let toClaude = try await importer.takeOver(listing, projectRoot: recipient, target: .claudeCode, branch: claudeBranch, worktreeBase: worktreeBase)
        if let url = toClaude.handle.transcriptURL { createdTranscripts.append(url) }
        let claudeWorktree = toClaude.worktree.worktreePath
        let claudeStatus = try await git(["status", "--porcelain"], at: claudeWorktree)
        log("take-over → Claude: worktree \(claudeWorktree.path) on \(claudeBranch); status: \(claudeStatus.replacingOccurrences(of: "\n", with: " | "))")
        XCTAssertTrue(claudeStatus.contains("WIP-\(runID).txt") && claudeStatus.contains("E2E-\(runID).md"))
        let claudeAnswer = try await run("claude", [
            "-p", "--resume", toClaude.handle.nativeSessionID, "--model", "haiku",
            "What was the codeword, and which database did we choose? Answer in one line.",
        ], at: claudeWorktree)
        save(claudeAnswer, as: "answer-claude.txt")
        log("Claude (recipient) answered: \(claudeAnswer)")
        XCTAssertTrue(claudeAnswer.contains(codeword), "Claude must recall the codeword")
        XCTAssertTrue(claudeAnswer.localizedCaseInsensitiveContains("postgres"))

        // 6. Take over the same share into Codex and resume for real.
        let codexBranch = await importer.defaultBranchName(for: try XCTUnwrap(listing.manifest), recipientLogin: "e2e-bob", in: recipient)
        XCTAssertEqual(codexBranch, claudeBranch + "-2", "a second take-over gets a fresh branch")
        let toCodex = try await importer.takeOver(listing, projectRoot: recipient, target: .codexCLI, branch: codexBranch, worktreeBase: worktreeBase)
        if let url = toCodex.handle.transcriptURL { createdTranscripts.append(url) }
        let codexAnswer = try await run("codex", [
            "exec", "resume", toCodex.handle.nativeSessionID,
            "What was the codeword, and which database did we choose? Answer in one line.",
        ], at: toCodex.worktree.worktreePath)
        save(codexAnswer, as: "answer-codex.txt")
        log("Codex (recipient) answered: \(codexAnswer)")
        XCTAssertTrue(codexAnswer.contains(codeword), "Codex must recall the codeword")
        XCTAssertTrue(codexAnswer.localizedCaseInsensitiveContains("postgres"))

        // 7. Re-share edits the same comment; unshare removes ref and comment.
        var shared = session
        shared.share = share
        let update = try await service.publish(try await service.prepare(shared), linking: share.pullRequest).share
        XCTAssertEqual(update.commentID, share.commentID)
        XCTAssertNotEqual(update.lastSnapshotSHA, share.lastSnapshotSHA, "a new snapshot replaces the old one")
        log("re-share: same comment \(update.commentID.map(String.init) ?? "?"), new snapshot \(update.lastSnapshotSHA)")
        shared.share = update
        try await service.unshare(shared)
        let afterUnshare = try await git(["ls-remote", "origin", "refs/flotilla/*"], at: sender)
        XCTAssertFalse(afterUnshare.contains(update.lastSnapshotSHA))
        let commentGone = try await run("gh", ["api", "repos/{owner}/{repo}/issues/comments/\(try XCTUnwrap(update.commentID))"], at: sender, allowFailure: true)
        XCTAssertTrue(commentGone.contains("Not Found"), commentGone)
        log("unshare: ref gone=\(!afterUnshare.contains(update.lastSnapshotSHA)), comment lookup → \(commentGone.contains("Not Found") ? "404 Not Found" : commentGone)")

        // Leave the test repository tidy.
        _ = try await run("gh", ["pr", "close", prURL], at: sender, allowFailure: true)
        // `gh pr close --delete-branch` leaves the remote branch when run from
        // the checkout that has it checked out; delete it explicitly.
        _ = try await run("git", ["push", "-q", "origin", "--delete", branch], at: sender, allowFailure: true)
        let leftover = try await git(["ls-remote", "--heads", "origin", branch], at: sender)
        XCTAssertEqual(leftover, "", "the test branch must not be left on the remote")
        log("cleanup: PR closed, branch deleted (remote heads for it: \(leftover.isEmpty ? "none" : leftover))")
    }
}

private extension SharedSessionImporter {
    func takeOver(_ listing: Listing, projectRoot: URL, target: AgentKind, branch: String, worktreeBase: URL) async throws -> TakeOver {
        try await takeOver(listing, projectRoot: projectRoot, target: target, branch: branch, worktreeBaseDirectory: worktreeBase)
    }
}

/// Claude keeps per-directory state (transcripts, auto-memory) under
/// `~/.claude/projects/<cwd with non-alphanumerics as dashes>`. Removes every
/// such folder a test's temporary root produced.
func removeClaudeProjectFolders(under root: URL) {
    let projects = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".claude/projects")
    let prefix = root.path.replacingOccurrences(of: "[^A-Za-z0-9]", with: "-", options: .regularExpression)
    for name in (try? FileManager.default.contentsOfDirectory(atPath: projects.path)) ?? [] where name.hasPrefix(prefix) {
        try? FileManager.default.removeItem(at: projects.appendingPathComponent(name))
    }
}
