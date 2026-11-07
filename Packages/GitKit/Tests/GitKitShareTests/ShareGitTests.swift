import XCTest
import ProcessKit
@testable import GitKit

/// Real git against disposable repositories and a local bare "origin".
///
/// The contracts here are the ones a user would lose work or trust over: the
/// sender's checkout must be byte-identical after sharing, and the recipient
/// must get exactly the sender's state — commits not yet pushed, staged and
/// unstaged edits, deletions, untracked files — and nothing that was ignored.
final class ShareGitTests: XCTestCase {
    private var root: URL!
    private let share = ShareGit()

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory
            .appendingPathComponent("ShareGitTests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: root)
    }

    @discardableResult
    private func git(_ arguments: [String], at directory: URL) async throws -> String {
        let result = try await ProcessCommandRunner().run(
            ["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid", "-c", "init.defaultBranch=main"] + arguments,
            executable: URL(fileURLWithPath: "/usr/bin/env"),
            workingDirectory: directory
        )
        guard result.exitCode == 0 else {
            throw NSError(domain: "git", code: Int(result.exitCode), userInfo: [NSLocalizedDescriptionKey: "git \(arguments.joined(separator: " ")): \(result.stderr)"])
        }
        // Trailing newlines only: porcelain status lines start with a space.
        var output = result.stdout
        while output.hasSuffix("\n") { output.removeLast() }
        return output
    }

    private func write(_ text: String, _ path: String, in directory: URL) throws {
        let url = directory.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    private func read(_ path: String, in directory: URL) -> String? {
        try? String(contentsOf: directory.appendingPathComponent(path), encoding: .utf8)
    }

    /// A sender repo with an origin, one pushed commit, one unpushed commit,
    /// and every kind of uncommitted change.
    private func makeDirtySender() async throws -> (sender: URL, origin: URL) {
        let origin = root.appendingPathComponent("origin.git")
        let sender = root.appendingPathComponent("sender")
        try FileManager.default.createDirectory(at: origin, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: sender, withIntermediateDirectories: true)
        try await git(["init", "--bare", "--quiet"], at: origin)
        try await git(["init", "--quiet"], at: sender)
        try await git(["config", "user.name", "Sender"], at: sender)
        try await git(["config", "user.email", "sender@example.invalid"], at: sender)
        try write("a\n", "a.txt", in: sender)
        try write("b\n", "b.txt", in: sender)
        try write("gone\n", "deleted.txt", in: sender)
        try write(".env\nbuild/\n", ".gitignore", in: sender)
        try await git(["add", "-A"], at: sender)
        try await git(["commit", "--quiet", "-m", "base"], at: sender)
        try await git(["remote", "add", "origin", origin.path], at: sender)
        try await git(["push", "--quiet", "origin", "HEAD:main"], at: sender)

        try write("unpushed\n", "unpushed.txt", in: sender)
        try await git(["add", "unpushed.txt"], at: sender)
        try await git(["commit", "--quiet", "-m", "unpushed"], at: sender)

        try write("a staged\n", "a.txt", in: sender)
        try await git(["add", "a.txt"], at: sender)
        try write("b unstaged\n", "b.txt", in: sender)
        try FileManager.default.removeItem(at: sender.appendingPathComponent("deleted.txt"))
        try write("new\n", "nested/untracked.txt", in: sender)
        try write("SECRET=1\n", ".env", in: sender)
        try write("artifact\n", "build/out.bin", in: sender)
        return (sender, origin)
    }

    private func checkoutState(_ repo: URL) async throws -> [String] {
        try await [
            git(["rev-parse", "HEAD"], at: repo),
            git(["status", "--porcelain=v1", "--untracked-files=all"], at: repo),
            git(["stash", "list"], at: repo),
            git(["ls-files", "--stage"], at: repo),
            git(["symbolic-ref", "HEAD"], at: repo),
        ]
    }

    func testSnapshotLeavesTheSenderUntouchedAndRecordsWhatIsDirty() async throws {
        let (sender, _) = try await makeDirtySender()
        let before = try await checkoutState(sender)

        let snapshot = try await share.createSnapshot(
            at: sender,
            files: [".flotilla-share/manifest.json": Data("{}".utf8)],
            message: "Flotilla share test"
        )

        let after = try await checkoutState(sender)
        XCTAssertEqual(after, before, "sharing must not touch HEAD, index, stash or working tree")
        XCTAssertEqual(snapshot.headCommit, before[0])
        XCTAssertTrue(snapshot.hasUncommittedChanges)
        let value1 = try await git(["rev-parse", "\(snapshot.sha)^"], at: sender)
        XCTAssertEqual(value1, before[0])
        let tree = try await git(["ls-tree", "-r", "--name-only", snapshot.sha], at: sender)
        XCTAssertEqual(Set(tree.split(separator: "\n").map(String.init)), [
            ".flotilla-share/manifest.json", ".gitignore", "a.txt", "b.txt", "nested/untracked.txt", "unpushed.txt",
        ], "ignored .env and build/ stay home; deleted.txt is gone")
    }

    func testCleanWorktreeSnapshotReportsNoUncommittedChanges() async throws {
        let (sender, _) = try await makeDirtySender()
        try await git(["add", "-A"], at: sender)
        try await git(["commit", "--quiet", "-m", "everything"], at: sender)
        let snapshot = try await share.createSnapshot(at: sender, files: [".flotilla-share/m": Data("x".utf8)], message: "m")
        XCTAssertFalse(snapshot.hasUncommittedChanges)
    }

    func testRecipientGetsTheSendersExactStateOnANewBranch() async throws {
        let (sender, origin) = try await makeDirtySender()
        let snapshot = try await share.createSnapshot(at: sender, files: [".flotilla-share/manifest.json": Data(#"{"format":"flotilla-share/1"}"#.utf8)], message: "m")
        let ref = "refs/flotilla/shares/sender/fix-8f3a91c2"
        try await share.push(snapshot.sha, to: ref, remote: "origin", at: sender)

        let recipient = root.appendingPathComponent("recipient")
        try await git(["clone", "--quiet", origin.path, recipient.path], at: root)
        let value2 = try await git(["for-each-ref", "refs/flotilla"], at: recipient)
        XCTAssertEqual(value2, "", "a plain clone must not download shares")

        try await share.fetchShares(from: "origin", at: recipient)
        let listed = try await share.fetchedShares(at: recipient)
        XCTAssertEqual(listed, [FetchedShare(remoteRef: ref, localRef: "refs/flotilla/remote-shares/sender/fix-8f3a91c2", sha: snapshot.sha)])
        let manifest = try await share.file(".flotilla-share/manifest.json", at: snapshot.sha, in: recipient)
        XCTAssertEqual(manifest.map { String(decoding: $0, as: UTF8.self) }, #"{"format":"flotilla-share/1"}"#)
        let value3 = try await share.file(".flotilla-share/nope", at: snapshot.sha, in: recipient)
        XCTAssertNil(value3)

        let takeover = root.appendingPathComponent("takeover")
        try await share.checkOutSnapshot(snapshot.sha, branch: "fix-bob", destination: takeover, repo: recipient)

        let value4 = try await git(["rev-parse", "HEAD"], at: takeover)
        XCTAssertEqual(value4, snapshot.headCommit, "branch sits on the sender's HEAD, unpushed commit included")
        let value5 = try await git(["symbolic-ref", "--short", "HEAD"], at: takeover)
        XCTAssertEqual(value5, "fix-bob")
        let status = try await git(["status", "--porcelain=v1", "--untracked-files=all"], at: takeover)
        XCTAssertEqual(
            Set(status.split(separator: "\n").map(String.init)),
            [" M a.txt", " M b.txt", " D deleted.txt", "?? nested/untracked.txt"]
        )
        XCTAssertEqual(read("a.txt", in: takeover), "a staged\n")
        XCTAssertEqual(read("b.txt", in: takeover), "b unstaged\n")
        XCTAssertEqual(read("unpushed.txt", in: takeover), "unpushed\n")
        XCTAssertNil(read(".env", in: takeover))
        XCTAssertFalse(FileManager.default.fileExists(atPath: takeover.appendingPathComponent(".flotilla-share").path))
    }

    func testReshareOverwritesAndUnshareRemovesAndPrunes() async throws {
        let (sender, origin) = try await makeDirtySender()
        let ref = "refs/flotilla/shares/sender/x-1"
        let first = try await share.createSnapshot(at: sender, files: [".flotilla-share/m": Data("1".utf8)], message: "1")
        try await share.push(first.sha, to: ref, remote: "origin", at: sender)
        try write("more\n", "more.txt", in: sender)
        let second = try await share.createSnapshot(at: sender, files: [".flotilla-share/m": Data("2".utf8)], message: "2")
        try await share.push(second.sha, to: ref, remote: "origin", at: sender)
        let value6 = try await git(["rev-parse", ref], at: origin)
        XCTAssertEqual(value6, second.sha)

        let recipient = root.appendingPathComponent("recipient")
        try await git(["clone", "--quiet", origin.path, recipient.path], at: root)
        try await share.fetchShares(from: "origin", at: recipient)
        let value7 = try await share.fetchedShares(at: recipient).count
        XCTAssertEqual(value7, 1)

        try await share.deleteRemoteRef(ref, remote: "origin", at: sender)
        try await share.deleteRemoteRef(ref, remote: "origin", at: sender) // already gone: still fine
        try await share.fetchShares(from: "origin", at: recipient)
        let value8 = try await share.fetchedShares(at: recipient)
        XCTAssertEqual(value8, [], "unshared refs are pruned locally")
    }

    func testBareCacheReadsSharesStraightFromAURL() async throws {
        let (sender, origin) = try await makeDirtySender()
        let snapshot = try await share.createSnapshot(at: sender, files: [".flotilla-share/m": Data("hello".utf8)], message: "m")
        try await share.push(snapshot.sha, to: "refs/flotilla/shares/s/one-1", remote: "origin", at: sender)

        let cache = root.appendingPathComponent("cache.git")
        try await share.initBareRepository(at: cache)
        try await share.initBareRepository(at: cache) // idempotent
        try await share.fetchShares(from: origin.path, at: cache)
        let listed = try await share.fetchedShares(at: cache)
        XCTAssertEqual(listed.map(\.remoteRef), ["refs/flotilla/shares/s/one-1"])
        let value9 = try await share.file(".flotilla-share/m", at: listed[0].sha, in: cache)
        XCTAssertEqual(value9, Data("hello".utf8))
        let value10 = try await git(["for-each-ref", "refs/heads"], at: cache)
        XCTAssertEqual(value10, "", "no branches come down with shares")
    }

    func testRefusesWhenTheWorktreeAlreadyHasAPackageFolder() async throws {
        let (sender, _) = try await makeDirtySender()
        try write("x", ".flotilla-share/stray", in: sender)
        do {
            _ = try await share.createSnapshot(at: sender, files: [:], message: "m")
            XCTFail("expected refusal")
        } catch let error as ShareGitError {
            XCTAssertEqual(error, .packageDirectoryExists)
        }
    }

    func testFailedCheckoutRollsBackWorktreeAndBranch() async throws {
        let (sender, _) = try await makeDirtySender()
        // A root commit has no parent, so `reset HEAD~1` fails after `worktree add` succeeded.
        let tree = try await git(["write-tree"], at: sender)
        let orphan = try await git(["commit-tree", tree, "-m", "orphan"], at: sender)
        let destination = root.appendingPathComponent("broken")
        do {
            try await share.checkOutSnapshot(orphan, branch: "broken-branch", destination: destination, repo: sender)
            XCTFail("expected failure")
        } catch {}
        XCTAssertFalse(FileManager.default.fileExists(atPath: destination.path))
        let branchExists = await share.branchExists("broken-branch", at: sender)
        XCTAssertFalse(branchExists)
    }
}
