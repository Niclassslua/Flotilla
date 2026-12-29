import XCTest
import SessionKit
import GitKit
import ProcessKit
import PersistenceKit
import TranscriptKit
import TranscriptUI
import SwiftUI
@testable import Flotilla

/// Session sharing end to end below the UI: a real Claude transcript in a
/// temporary home, real git with a local bare `origin`, the scripted `gh`.
///
/// What a user would lose if these broke: a secret reaching the remote, the
/// recipient's agent waking up in the sender's paths, uncommitted work not
/// arriving, a PR comment that leaks the conversation or multiplies on every
/// re-share, or an Unshare that leaves the transcript readable.
@MainActor
final class SessionSharingTests: XCTestCase {
    private var root: URL!
    private var home: URL!
    private var origin: URL!
    private var sender: URL!
    private var gh: FakeGh!

    private let secret = "ghp_" + String(repeating: "Z", count: 36)
    private let branch = "flotilla/fix-margins-1a2b3c4d"

    override func setUp() async throws {
        root = FileManager.default.temporaryDirectory
            .appendingPathComponent("SessionSharingTests-\(UUID().uuidString)", isDirectory: true)
            .resolvingSymlinksInPath()
        home = root.appendingPathComponent("home", isDirectory: true)
        origin = root.appendingPathComponent("origin.git", isDirectory: true)
        sender = root.appendingPathComponent("sender", isDirectory: true)
        for directory in [home!, origin!, sender!] {
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        }
        try await git(["init", "--bare", "--quiet"], at: origin)
        try await git(["init", "--quiet", "-b", branch], at: sender)
        try await git(["config", "user.name", "Alice"], at: sender)
        try await git(["config", "user.email", "alice@example.invalid"], at: sender)
        try "fn margins() {}\n".write(to: sender.appendingPathComponent("layout.swift"), atomically: true, encoding: .utf8)
        try await git(["add", "-A"], at: sender)
        try await git(["commit", "--quiet", "-m", "base"], at: sender)
        try await git(["remote", "add", "origin", origin.path], at: sender)
        try await git(["push", "--quiet", "origin", "HEAD"], at: sender)
        // Work in progress the recipient must receive.
        try "fn margins() { /* wip */ }\n".write(to: sender.appendingPathComponent("layout.swift"), atomically: true, encoding: .utf8)
        try "notes\n".write(to: sender.appendingPathComponent("NOTES.md"), atomically: true, encoding: .utf8)

        gh = try FakeGh(directory: root.appendingPathComponent("gh", isDirectory: true), login: "Alice", pullRequests: [branch: 7])
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: root)
    }

    @discardableResult
    private func git(_ arguments: [String], at directory: URL) async throws -> String {
        // Same PATH as the core's share git: the user's global hooks (Git LFS) must find their tools.
        let result = try await ProcessCommandRunner().run(
            ["git", "-c", "init.defaultBranch=main"] + arguments,
            executable: URL(fileURLWithPath: "/usr/bin/env"),
            workingDirectory: directory,
            environment: ["PATH": PATHExecutableLocator.augmentedPATH(pathEnvironment: ProcessInfo.processInfo.environment["PATH"] ?? "")]
        )
        guard result.exitCode == 0 else { throw NSError(domain: "git", code: 1, userInfo: [NSLocalizedDescriptionKey: result.stderr]) }
        var output = result.stdout
        while output.hasSuffix("\n") { output.removeLast() }
        return output
    }

    /// A Claude session in `sender` whose transcript holds a secret and the
    /// sender's absolute paths, written by the real Claude codec.
    private func makeSenderSession() async throws -> Session {
        let t = Date(timeIntervalSince1970: 1_793_990_000)
        let input = try JSONSerialization.data(withJSONObject: ["command": "cat \(sender.path)/.env"])
        let entries: [CanonicalEntry] = [
            .userMessage(text: "Fix the margins. The codeword is PELICAN-42.", timestamp: t),
            .assistantMessage(text: "Reading the config.", timestamp: t),
            .toolUse(id: "toolu_1", tool: "Bash", input: input, timestamp: t),
            .toolResult(toolUseID: "toolu_1", output: "GITHUB_TOKEN=\(secret)\nlayout at \(sender.path)/layout.swift", isError: false, timestamp: t),
            .assistantMessage(text: "Margins fixed in layout.swift.", timestamp: t),
        ]
        let nativeID = UUID().uuidString.lowercased()
        let handle = try await ClaudeTranscriptCodec(homeDirectory: home).writeNative(entries, workingDirectory: sender, sessionID: nativeID)
        return Session(
            title: "Fix margins",
            goal: "Fix the margins. token \(secret)",
            agent: .claudeCode,
            projectID: UUID(),
            workingDirectory: sender,
            agentSessionID: nativeID,
            nativeTranscriptPath: handle.transcriptURL
        )
    }

    private lazy var shareService = SessionShareService(
        supportDirectory: root.appendingPathComponent("support", isDirectory: true),
        ghExecutable: gh.executable,
        environment: ["HOME": home.path]
    )

    private func makeShareService() -> SessionShareService { shareService }

    private func makeImporter() -> SharedSessionImporter {
        SharedSessionImporter(core: shareService.coreService)
    }

    private func cloneRecipient() async throws -> URL {
        let recipient = root.appendingPathComponent("recipient", isDirectory: true)
        try await git(["clone", "--quiet", origin.path, recipient.path], at: root)
        return recipient
    }

    // MARK: -

    func testShareThenTakeOverIntoCodexCarriesCodeAndConversationButNoSecretOrSenderPaths() async throws {
        let session = try await makeSenderSession()
        let statusBefore = try await git(["status", "--porcelain"], at: sender)
        let service = makeShareService()

        let draft = try await service.prepare(session)
        XCTAssertEqual(draft.refName, "refs/flotilla/shares/alice/fix-margins-\(draft.shareID)")
        XCTAssertEqual(draft.hits.map(\.rule), ["github-token"])
        XCTAssertEqual(draft.pullRequest, 7)
        XCTAssertEqual(draft.headBranch, branch)
        XCTAssertEqual(draft.uncommittedFileCount, 2, "layout.swift modified + NOTES.md untracked")

        let (share, commentError) = try await service.publish(draft, linking: draft.pullRequest)
        XCTAssertNil(commentError)
        let statusAfter = try await git(["status", "--porcelain"], at: sender)
        XCTAssertEqual(statusAfter, statusBefore, "sharing must not touch the sender's checkout")
        let pushed = try await git(["rev-parse", draft.refName], at: origin)
        XCTAssertEqual(pushed, share.lastSnapshotSHA)

        // The PR comment names the ref and nothing from the conversation.
        let comment = try XCTUnwrap(gh.comments[try XCTUnwrap(share.commentID)])
        XCTAssertTrue(comment.contains(draft.refName))
        XCTAssertTrue(comment.contains("@Alice"))
        XCTAssertFalse(comment.contains("PELICAN"), "comment must not carry transcript text")
        XCTAssertFalse(comment.contains(secret))

        // Nothing on the remote holds the secret or the sender's paths.
        let recipient = try await cloneRecipient()
        let importer = makeImporter()
        let listings = try await importer.listShares(inProject: recipient)
        XCTAssertEqual(listings.count, 1)
        let listing = try XCTUnwrap(listings.first)
        let manifest = try XCTUnwrap(listing.manifest)
        XCTAssertEqual(manifest.sender.githubLogin, "Alice")
        XCTAssertTrue(manifest.code.hasUncommittedChanges)
        XCTAssertEqual(manifest.transcript.redactions, ["github-token": 1])
        XCTAssertEqual(manifest.session.swiftAgent, .claudeCode)
        XCTAssertFalse(manifest.session.goal.contains(secret), "goal is redacted too")
        let rawTranscript = try await git(["show", "\(listing.share.sha):.flotilla-share/transcript.jsonl"], at: recipient)
        XCTAssertFalse(rawTranscript.contains(secret))
        XCTAssertFalse(rawTranscript.contains(sender.path), "sender paths travel as <worktree>")
        XCTAssertTrue(rawTranscript.contains("<worktree>"))

        let read = try await importer.transcript(of: listing)
        XCTAssertTrue(read.contains(.userMessage(text: "Fix the margins. The codeword is PELICAN-42.", timestamp: Date(timeIntervalSince1970: 1_793_990_000))))

        XCTAssertFalse(importer.takeOverTargets.contains(.cursorAgent), "Cursor's writer runs a model on foreign input")
        await XCTAssertThrowsErrorAsync(try await importer.takeOver(
            listing, projectRoot: recipient, target: .cursorAgent, branch: "x", worktreeBaseDirectory: root.appendingPathComponent("wt")
        ))

        let branchName = await importer.defaultBranchName(for: manifest, recipientLogin: "Bob", in: recipient)
        XCTAssertEqual(branchName, "\(branch)-bob")
        let takeOver = try await importer.takeOver(
            listing,
            projectRoot: recipient,
            target: .codexCLI,
            branch: branchName,
            worktreeBaseDirectory: root.appendingPathComponent("wt", isDirectory: true)
        )
        let worktree = takeOver.worktree.worktreePath
        XCTAssertEqual(try String(contentsOf: worktree.appendingPathComponent("layout.swift"), encoding: .utf8), "fn margins() { /* wip */ }\n")
        XCTAssertEqual(try String(contentsOf: worktree.appendingPathComponent("NOTES.md"), encoding: .utf8), "notes\n")
        let recipientStatus = try await git(["status", "--porcelain"], at: worktree)
        XCTAssertEqual(Set(recipientStatus.split(separator: "\n").map(String.init)), [" M layout.swift", "?? NOTES.md"])

        let rollout = try String(contentsOf: try XCTUnwrap(takeOver.handle.transcriptURL), encoding: .utf8)
        XCTAssertTrue(rollout.contains("PELICAN-42"))
        XCTAssertTrue(rollout.contains(worktree.path) || rollout.contains(worktree.path.replacingOccurrences(of: "/", with: "\\/")),
                      "paths point at the recipient's worktree")
        XCTAssertFalse(rollout.contains("<worktree>"))
        XCTAssertFalse(rollout.contains(sender.path))
        XCTAssertFalse(rollout.contains(secret))
        XCTAssertTrue(rollout.contains("\"user_message\""), "handoff marker makes Codex write scrollback for its TUI")
    }

    func testReshareEditsTheSameCommentAndUnshareRemovesRefAndComment() async throws {
        let session = try await makeSenderSession()
        let service = makeShareService()
        let first = try await service.publish(try await service.prepare(session), linking: 7).share

        var shared = session
        shared.share = first
        try "more\n".write(to: sender.appendingPathComponent("more.txt"), atomically: true, encoding: .utf8)
        let secondDraft = try await service.prepare(shared)
        XCTAssertEqual(secondDraft.refName, first.refName, "re-share keeps the ref")
        XCTAssertTrue(secondDraft.isUpdate)
        let second = try await service.publish(secondDraft, linking: secondDraft.pullRequest).share
        XCTAssertEqual(second.commentID, first.commentID, "one comment, edited in place")
        XCTAssertEqual(gh.comments.count, 1)
        XCTAssertNotEqual(second.lastSnapshotSHA, first.lastSnapshotSHA)

        // Picking another pull request moves the comment there.
        shared.share = second
        let moved = try await service.publish(try await service.prepare(shared), linking: 9).share
        XCTAssertEqual(moved.pullRequest, 9)
        XCTAssertEqual(gh.comments.count, 1)
        XCTAssertNotEqual(moved.commentID, second.commentID)

        // "Don't link" on re-share removes it.
        shared.share = moved
        let third = try await service.publish(try await service.prepare(shared), linking: nil).share
        XCTAssertNil(third.commentID)
        XCTAssertTrue(gh.comments.isEmpty)

        shared.share = third
        try await service.unshare(shared)
        let refs = try await git(["for-each-ref", "refs/flotilla"], at: origin)
        XCTAssertEqual(refs, "")

        let recipient = try await cloneRecipient()
        let listings = try await makeImporter().listShares(inProject: recipient)
        XCTAssertTrue(listings.isEmpty)
    }

    func testProjectlessViewingReadsFromABareCacheWithoutBranches() async throws {
        let session = try await makeSenderSession()
        let service = makeShareService()
        _ = try await service.publish(try await service.prepare(session), linking: nil)

        let importer = makeImporter()
        let listings = try await importer.listShares(atRemoteURL: origin.path)
        XCTAssertEqual(listings.map { $0.manifest?.session.title }, ["Fix margins"])
        let caches = try FileManager.default.contentsOfDirectory(
            at: root.appendingPathComponent("support/SharedSessions", isDirectory: true), includingPropertiesForKeys: nil
        )
        XCTAssertEqual(caches.count, 1)
        let cache = try XCTUnwrap(caches.first)
        let branches = try await git(["for-each-ref", "refs/heads"], at: cache)
        XCTAssertEqual(branches, "")
        let entries = try await importer.transcript(of: listings[0])
        XCTAssertFalse(entries.isEmpty)
    }

    func testFailedTakeOverLeavesNoWorktreeOrBranchBehind() async throws {
        let session = try await makeSenderSession()
        let service = makeShareService()
        _ = try await service.publish(try await service.prepare(session), linking: nil)
        let recipient = try await cloneRecipient()
        let importer = makeImporter()
        let listed = try await importer.listShares(inProject: recipient)
        let listing = try XCTUnwrap(listed.first)

        // A branch that already exists makes `worktree add -b` fail.
        try await git(["branch", "taken", "origin/\(branch)"], at: recipient)
        let base = root.appendingPathComponent("wt", isDirectory: true)
        await XCTAssertThrowsErrorAsync(try await importer.takeOver(listing, projectRoot: recipient, target: .claudeCode, branch: "taken", worktreeBaseDirectory: base))
        XCTAssertFalse(FileManager.default.fileExists(atPath: base.appendingPathComponent("taken").appendingPathComponent("layout.swift").path))
        let worktrees = try await git(["worktree", "list", "--porcelain"], at: recipient)
        XCTAssertFalse(worktrees.contains(base.path))
    }

    func testShareAndOriginSurviveAPersistenceRoundTrip() throws {
        let repository = try GRDBSessionRepository()
        let share = SessionShare(shareID: "8f3a91c2", refName: "refs/flotilla/shares/a/x-8f3a91c2", lastSnapshotSHA: "abc", sharedAt: Date(timeIntervalSince1970: 1_793_990_000), pullRequest: 7, commentID: 99)
        let origin = ShareOrigin(senderLogin: "alice", refName: "refs/flotilla/shares/a/x-8f3a91c2", snapshotSHA: "abc", sharedAt: Date(timeIntervalSince1970: 1_793_990_000), sourceAgent: .codexCLI)
        let shared = Session(title: "a", goal: "", agent: .claudeCode, projectID: nil, workingDirectory: root, share: share)
        let imported = Session(title: "b", goal: "", agent: .claudeCode, projectID: nil, workingDirectory: root, sharedFrom: origin)
        var plain = Session(title: "c", goal: "", agent: .claudeCode, projectID: nil, workingDirectory: root)
        plain.sharePromptDismissedPR = 6
        try repository.save([shared, imported, plain])
        let project = Project(name: "p", rootPath: root, isCollaborative: true)
        try repository.save(project)

        let loaded = Dictionary(uniqueKeysWithValues: try repository.loadAll().sessions.map { ($0.id, $0) })
        XCTAssertEqual(loaded[shared.id]?.share, share)
        XCTAssertEqual(loaded[imported.id]?.sharedFrom, origin)
        XCTAssertNil(loaded[plain.id]?.share)
        XCTAssertNil(loaded[plain.id]?.sharedFrom)
        XCTAssertEqual(loaded[plain.id]?.sharePromptDismissedPR, 6)
        XCTAssertEqual(try repository.loadAll().projects.first { $0.id == project.id }?.isCollaborative, true)
    }

    func testSharePromptOnlyForAnUnlinkedSessionInACollaborativeProject() {
        let url = URL(string: "https://github.com/a/b/pull/6")!
        let open = GhPullRequest(number: 6, url: url, state: .open, isDraft: false)
        var session = Session(title: "t", goal: "g", agent: .claudeCode, projectID: nil, workingDirectory: URL(fileURLWithPath: "/tmp"))
        session.status = .readyForReview
        func offer(_ collaborative: Bool = true, _ pr: GhPullRequest? = open) -> Int? {
            SessionShareService.pullRequestToOffer(session: session, isCollaborative: collaborative, pullRequest: pr)
        }
        XCTAssertEqual(offer(), 6)
        XCTAssertNil(offer(false), "a project nobody marked collaborative is never prompted")
        XCTAssertNil(offer(true, nil))
        XCTAssertNil(offer(true, GhPullRequest(number: 6, url: url, state: .merged, isDraft: false)))

        session.status = .working
        XCTAssertNil(offer(), "the share would capture a half-finished turn")
        session.status = .readyForReview

        // Shared before the PR existed: still worth offering.
        session.share = SessionShare(shareID: "x", refName: "r", lastSnapshotSHA: "s", sharedAt: .now)
        XCTAssertEqual(offer(), 6)
        session.share?.pullRequest = 6
        XCTAssertNil(offer())
        session.share = nil

        session.sharePromptDismissedPR = 6
        XCTAssertNil(offer(), "declined")
        XCTAssertEqual(offer(true, GhPullRequest(number: 8, url: url, state: .open, isDraft: false)), 8)
    }

    func testSearchHighlightMarksEveryOccurrenceCaseInsensitively() throws {
        XCTAssertNil(TranscriptHighlight(query: "   "))
        let highlight = try XCTUnwrap(TranscriptHighlight(query: "foo"))
        let marked = highlight.attributed("Foo bar foo")
        XCTAssertEqual(marked.runs.filter { $0.backgroundColor != nil }.map { String(marked[$0.range].characters) }, ["Foo", "foo"])

        // Inline code styling would otherwise overwrite the background.
        var code = AttributedString("foo")
        code.inlinePresentationIntent = .code
        let run = try XCTUnwrap(highlight.applied(to: code).runs.first)
        XCTAssertNotNil(run.backgroundColor)
        XCTAssertFalse(run.inlinePresentationIntent?.contains(.code) ?? false)
    }

    func testRemoteShorthandAndSameRemoteMatching() {
        XCTAssertEqual(SharedSessionImporter.normalizedRemote(" acme/app "), "https://github.com/acme/app.git")
        XCTAssertEqual(SharedSessionImporter.normalizedRemote("git@github.com:acme/app.git"), "git@github.com:acme/app.git")
        XCTAssertTrue(SharedSessionsSheet.sameRemote("git@github.com:Acme/App.git", "https://github.com/acme/app"))
        XCTAssertFalse(SharedSessionsSheet.sameRemote("https://github.com/acme/app", "https://github.com/acme/other"))
        XCTAssertEqual(SessionShareService.repositoryName("git@github.com:acme/app.git"), "acme/app")
        XCTAssertEqual(SessionShareService.repositoryName("https://github.com/acme/app"), "acme/app")
    }

    /// Claude's Edit replaces a span that repeats its anchor lines; those
    /// show as context, only the inserted method as added.
    func testEditHunkKeepsSharedLinesAsContext() {
        let hunk = SharedToolText.hunk(
            removed: "    var trailing = 0\n}",
            added: "    var trailing = 0\n\n    func widened() {}\n}"
        )
        XCTAssertEqual(hunk.before, ["    var trailing = 0"])
        XCTAssertEqual(hunk.removed, [])
        XCTAssertEqual(hunk.added, ["", "    func widened() {}"])
        XCTAssertEqual(hunk.after, ["}"])

        let write = SharedToolText.hunk(removed: "", added: "a\nb")
        XCTAssertEqual(write.added, ["a", "b"])
        XCTAssertEqual(write.removed, [])
    }
}

@MainActor private func XCTAssertThrowsErrorAsync<T>(_ expression: @autoclosure () async throws -> T, file: StaticString = #filePath, line: UInt = #line) async {
    do {
        _ = try await expression()
        XCTFail("expected an error", file: file, line: line)
    } catch {}
}

/// A scripted `gh` for the core, which runs the executable it is given.
/// Comments live as files so tests can read what reached "GitHub".
struct FakeGh {
    let executable: URL
    let commentsDirectory: URL

    /// - Parameter openPullRequests: what `gh pr list` returns, as JSON.
    init(directory: URL, login: String, pullRequests: [String: Int], openPullRequests: String = "[]") throws {
        commentsDirectory = directory.appendingPathComponent("comments", isDirectory: true)
        try FileManager.default.createDirectory(at: commentsDirectory, withIntermediateDirectories: true)
        executable = directory.appendingPathComponent("gh")
        let prCases = pullRequests.map { "    \"\($0.key)\") echo \($0.value) ;;" }.joined(separator: "\n")
        let script = """
        #!/bin/bash
        C='\(commentsDirectory.path)'
        body() { for a in "$@"; do case "$a" in body=*) printf '%s' "${a#body=}";; esac; done; }
        case "$1 $2" in
          "api user") echo '\(login)' ;;
          "repo view") echo PRIVATE ;;
          "pr list") echo '\(openPullRequests)' ;;
          "pr view")
            case "$3" in
        \(prCases)
            *) echo "no pull requests found for branch" >&2; exit 1 ;;
            esac ;;
          "api -X")
            path="$4"; id="${path##*/}"
            case "$3" in
              # Ids are never reused, as on GitHub: a counter beside the comments.
              POST) n=$(( $(cat "$C.next" 2>/dev/null || echo 100) )); echo $((n+1)) > "$C.next"
                    body "$@" > "$C/$n"; echo "$n" ;;
              PATCH) [ -e "$C/$id" ] || { echo "HTTP 404: Not Found" >&2; exit 1; }; body "$@" > "$C/$id"; echo "$id" ;;
              DELETE) [ -e "$C/$id" ] || { echo "HTTP 404: Not Found" >&2; exit 1; }; rm "$C/$id" ;;
            esac ;;
          *) echo "unexpected gh $*" >&2; exit 1 ;;
        esac
        """
        try script.write(to: executable, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: executable.path)
    }

    var comments: [Int: String] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: commentsDirectory.path)) ?? []
        return Dictionary(uniqueKeysWithValues: names.compactMap { name in
            Int(name).map { ($0, (try? String(contentsOf: commentsDirectory.appendingPathComponent(name), encoding: .utf8)) ?? "") }
        })
    }
}

