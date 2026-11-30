import FlotillaCore
import Foundation
import GitKit
import XCTest

/// The Rust git parsers must read git's output exactly like GitKit, or the two
/// apps would show different diffs, history and graphs for the same repository.
/// Real history from this repository is the main corpus; hand-written cases
/// cover what it lacks.
final class GitParityTests: XCTestCase {
    private static let repo = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("../..").standardizedFileURL

    private static func git(_ args: String...) throws -> String {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        process.arguments = ["git", "-C", repo.path] + args
        let pipe = Pipe()
        process.standardOutput = pipe
        try process.run()
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return String(decoding: data, as: UTF8.self)
    }

    private static let syntheticDiffs = [
        "diff --git a/x.txt b/x.txt\n--- a/x.txt\n+++ b/x.txt\n@@ -1,2 +1,2 @@ fn main\n-a\n+b\n c\n\\ No newline at end of file\n",
        "diff --git \"a/sp ace\" \"b/sp ace\"\n--- \"a/sp ace\"\n+++ \"b/sp\\303\\244ce\"\n@@ -0,0 +1 @@\n+x\n",
        "diff --git \"a/gone file\" \"b/gone file\"\ndeleted file mode 100644\n--- \"a/gone file\"\n+++ /dev/null\n@@ -1 +0,0 @@\n-bye\n",
        "diff --git a/crlf.txt b/crlf.txt\n--- a/crlf.txt\n+++ b/crlf.txt\n@@ -1,2 +1,2 @@\n-one\r\n+uno\r\n two\r\n",
        "diff --git a/a b/b with space\n--- a/a\n+++ b/b with space\n@@ -3 +3 @@\n-x\n+y\n@@ bogus header\n+z\n",
        "diff --git a/bin.png b/bin.png\nBinary files a/bin.png and b/bin.png differ\n",
        "diff --git a/\"q\\\"uote\" b/\"q\\\"uote\"\n@@ -1,0 +1,3 @@\n+\n\n+++ not a path line\n",
        "garbage before\n@@ -1 +1 @@\n+orphan hunk\ndiff --git a/e b/e\n",
        "",
    ]

    private static let unquoteInputs = [
        "plain", "\"quoted\"", "  \"padded\"  ", "\"\\a\\b\\t\\n\\v\\f\\r\\\"\\\\\"", "\"\\303\\244\"", "\"\\777x\"",
        "\"\\1\\12\\123\\1234\"", "\"trailing\\\\\"", "\"dangling\\\"", "\"\\q\"", "\"", "\"\"", "\"漢字 \\346\\274\\242\"",
        "\"\\377\\376\"",
    ]

    func testDiffParsingAndReviewMatchGitKit() throws {
        let patches = try Self.git("log", "-p", "--format=", "-n", "150", "--no-color", "--no-ext-diff")
        XCTAssertGreaterThan(patches.count, 10_000, "repository history unavailable")
        var corpus = Self.syntheticDiffs
        corpus.append(patches)
        for raw in corpus {
            let swift = GitService.parseUnifiedDiff(raw)
            let rust = FlotillaCore.parseUnifiedDiff(raw: raw)
            XCTAssertEqual(rust.map(Self.describe), swift.map(Self.describe), "diff: \(raw.prefix(200).debugDescription)")
            for (swiftFile, rustFile) in zip(swift, rust) {
                XCTAssertEqual(
                    FlotillaCore.diffFingerprint(hunks: rustFile.hunks, fallbackContent: Data([1, 2, 0, 3]), fileMode: 0o100755),
                    ReviewDiff.fingerprint(for: swiftFile.hunks, fallbackContent: Data([1, 2, 0, 3]), fileMode: 0o100755),
                    swiftFile.path
                )
                XCTAssertEqual(FlotillaCore.diffFingerprint(hunks: rustFile.hunks, fallbackContent: nil, fileMode: nil),
                               ReviewDiff.fingerprint(for: swiftFile.hunks), swiftFile.path)
                for (swiftHunk, rustHunk) in zip(swiftFile.hunks, rustFile.hunks) {
                    let swiftReview = ReviewDiff.review(swiftHunk)
                    let rustReview = FlotillaCore.reviewHunk(hunk: rustHunk)
                    XCTAssertEqual(Self.describe(rustReview), Self.describe(swiftReview), swiftHunk.header)
                    XCTAssertEqual(FlotillaCore.sideBySideRows(hunk: rustReview).map(Self.describe),
                                   ReviewDiff.sideBySideRows(for: swiftReview).map(Self.describe), swiftHunk.header)
                }
            }
        }
        for header in ["@@ -1 +1 @@", "@@ -12,7 +14,0 @@  func x() ", "@@ -a +1 @@", "@@ -1,x +2 @@", "@@ new untracked file @@",
                       "@@ +1 -1 @@", "@@-1 +2@@tail", "@@ -1, +2,3 @@", "@@ -1 +1", "no header"] {
            let swift = ReviewDiff.parseHunkHeader(header).map { "\($0.oldStart),\($0.oldCount),\($0.newStart),\($0.newCount),\($0.section)" }
            let rust = FlotillaCore.parseHunkHeader(header: header).map { "\($0.oldStart),\($0.oldCount),\($0.newStart),\($0.newCount),\($0.section)" }
            XCTAssertEqual(rust, swift, header)
        }
        for input in Self.unquoteInputs {
            XCTAssertEqual(FlotillaCore.unquotePath(input: input), GitService.unquotePath(input), input.debugDescription)
        }
    }

    func testLogParsingAndGraphMatchGitKit() throws {
        let log = try Self.git("log", "--all", "--format=\(GitService.logFormat)", "--numstat", "-n", "300")
        let synthetic = "\u{1e}abc\u{1f}ab\u{1f}p1  p2\u{1f}A\u{1f}a@x\u{1f}100\u{1f}C\u{1f}c@x\u{1f}2e2\u{1f}HEAD -> refs/heads/main, tag: refs/tags/v1, origin/x, HEAD\u{1f}S\u{1f}Body\n\nCo-Authored-By: X\nnot-a: trailer?\n\n3\t1\tf\n-\t-\tbin\n"
            + "\u{1e}\u{1f}bad\u{1e}def\u{1f}d\u{1f}\u{1f}A\u{1f}a\u{1f}nan?\u{1f}C\u{1f}c\u{1f}1\u{1f}\u{1f}S\u{1f}"
            + "\u{1e}ghi\u{1f}g\u{1f}\u{1f}A\u{1f}a\u{1f}1\u{1f}C\u{1f}c\u{1f}1\u{1f}tag: v2\u{1f}S\u{1f}Signed-off-by: Me\nReviewed-by:Them\n12\t0\t\n"
        for raw in [log, synthetic] {
            let swift = GitService.parseLog(raw)
            let rust = FlotillaCore.parseLog(raw: raw)
            XCTAssertEqual(rust.map(Self.describe), swift.map(Self.describe))
            XCTAssertEqual(
                FlotillaCore.graphRows(commits: rust.map { GraphNode(sha: $0.sha, parents: $0.parents) }).map(Self.describe),
                GitGraphLayout.rows(for: swift).map(Self.describe)
            )
        }
        XCTAssertGreaterThan(GitService.parseLog(log).count, 50, "repository history unavailable")

        // Random histories with merges, octopus merges and many concurrent branches.
        var rng = SplitMix64(seed: 7)
        for _ in 0..<200 {
            let count = Int(rng.next() % 60) + 1
            var commits: [GitKit.GitCommit] = []
            for index in 0..<count {
                let parentCount = Int(rng.next() % 4)
                let parents = (0..<parentCount).map { _ in "c\(index + 1 + Int(rng.next() % 8))" }
                commits.append(GitKit.GitCommit(sha: "c\(index)", shortSHA: "", parents: parents, authorName: "", authorEmail: "",
                                         authorDate: .distantPast, committerName: "", committerEmail: "", committerDate: .distantPast,
                                         refs: [], subject: "", body: "", stat: GitKit.GitDiffStat(additions: 0, deletions: 0), changedFileCount: 0))
            }
            XCTAssertEqual(
                FlotillaCore.graphRows(commits: commits.map { GraphNode(sha: $0.sha, parents: $0.parents) }).map(Self.describe),
                GitGraphLayout.rows(for: commits).map(Self.describe)
            )
        }
    }

    func testNameStatusNumstatAndBranchesMatchGitKit() throws {
        let nameStatus = try Self.git("log", "--name-status", "--format=", "-M", "-C", "-n", "200")
            + "R100\t\"old \\303\\244\"\t\"new\"\nC75\ta\tb\nR50\tonly-one\nX\tunknown\nM\n\tM\tlead\n"
        XCTAssertEqual(FlotillaCore.parseNameStatus(raw: nameStatus).map(Self.describe),
                       GitService.parseNameStatus(nameStatus).map(Self.describe))
        let numstat = "1\t2\ta\n-\t-\tbin\n+3\t-4\tsigned\nx\t1\tbad\n\n5\t\t6\tgap\n99999999999999999999\t1\tbig\n"
        let rustStat = FlotillaCore.parseNumstat(raw: numstat), swiftStat = GitService.parseNumstat(numstat)
        XCTAssertEqual([rustStat.files, rustStat.additions, rustStat.deletions].map(Int.init), [swiftStat.files, swiftStat.additions, swiftStat.deletions])
        let branches = "main\t*\tabc\trefs/heads/main\t1700000000\norigin/HEAD\t\tdef\trefs/remotes/origin/HEAD\t1\n"
            + "origin/main\t \tdef\trefs/remotes/origin/main\nshort\t\tx\nfeat\t\tghi\trefs/heads/feat\tnotanumber\n"
        XCTAssertEqual(FlotillaCore.parseBranches(output: branches).map { "\($0.name)|\($0.isCurrent)|\($0.isRemote)|\($0.tipSha)|\($0.lastCommitDate ?? Date.distantPast.timeIntervalSince1970)" },
                       GitService.parseBranches(branches).map { "\($0.name)|\($0.isCurrent)|\($0.isRemote)|\($0.tipSHA)|\($0.lastCommitDate.timeIntervalSince1970)" })
    }

    // MARK: - Descriptions (one comparable string per value)

    private static func describe(_ d: GitKit.FileDiff) -> String { "\(d.path)|\(d.stage.rawValue)|" + d.hunks.map { "\($0.header)\u{0}\($0.lines)" }.joined(separator: "\u{1}") }
    private static func describe(_ d: FlotillaCore.FileDiff) -> String {
        let stage = switch d.stage { case .staged: "staged"; case .unstaged: "unstaged"; case .untracked: "untracked" }
        return "\(d.path)|\(stage)|" + d.hunks.map { "\($0.header)\u{0}\($0.lines)" }.joined(separator: "\u{1}")
    }
    private static func describe(_ l: GitKit.DiffLine) -> String { "\(l.kind.rawValue)|\(l.oldNumber ?? -1)|\(l.newNumber ?? -1)|\(l.text)|\(l.lacksTrailingNewline)" }
    private static func describe(_ l: FlotillaCore.DiffLine) -> String {
        let kind = switch l.kind { case .context: "context"; case .added: "added"; case .removed: "removed" }
        return "\(kind)|\(l.oldNumber ?? -1)|\(l.newNumber ?? -1)|\(l.text)|\(l.lacksTrailingNewline)"
    }
    private static func describe(_ h: GitKit.ReviewHunk) -> String { "\(h.header)|\(h.oldStart),\(h.oldCount),\(h.newStart),\(h.newCount)|\(h.section)|" + h.lines.map(describe).joined(separator: "\u{1}") }
    private static func describe(_ h: FlotillaCore.ReviewHunk) -> String { "\(h.header)|\(h.oldStart),\(h.oldCount),\(h.newStart),\(h.newCount)|\(h.section)|" + h.lines.map(describe).joined(separator: "\u{1}") }
    private static func describe(_ r: GitKit.DiffRow) -> String { "\(r.left.map(describe) ?? "-")||\(r.right.map(describe) ?? "-")" }
    private static func describe(_ r: FlotillaCore.DiffRow) -> String { "\(r.left.map(describe) ?? "-")||\(r.right.map(describe) ?? "-")" }

    private static func describe(_ c: GitKit.GitCommit) -> String {
        let refs = c.refs.map { r -> String in
            let kind = switch r.kind { case .head: "head"; case .localBranch: "local"; case .remoteBranch: "remote"; case .tag: "tag" }
            return "\(kind):\(r.name)"
        }
        return [c.sha, c.shortSHA, c.parents.joined(separator: " "), c.authorName, c.authorEmail, "\(c.authorDate.timeIntervalSince1970)",
                c.committerName, c.committerEmail, "\(c.committerDate.timeIntervalSince1970)", refs.joined(separator: ","), c.subject, c.body,
                c.trailers.sorted { $0.key < $1.key }.map { "\($0.key)=\($0.value)" }.joined(separator: ";"),
                "\(c.stat.files)/\(c.stat.additions)/\(c.stat.deletions)", "\(c.changedFileCount)"].joined(separator: "\u{0}")
    }
    private static func describe(_ c: FlotillaCore.GitCommit) -> String {
        let refs = c.refs.map { r -> String in
            let kind = switch r.kind { case .head: "head"; case .localBranch: "local"; case .remoteBranch: "remote"; case .tag: "tag" }
            return "\(kind):\(r.name)"
        }
        return [c.sha, c.shortSha, c.parents.joined(separator: " "), c.authorName, c.authorEmail, "\(c.authorDate)",
                c.committerName, c.committerEmail, "\(c.committerDate)", refs.joined(separator: ","), c.subject, c.body,
                c.trailers.sorted { $0.key < $1.key }.map { "\($0.key)=\($0.value)" }.joined(separator: ";"),
                "\(c.stat.files)/\(c.stat.additions)/\(c.stat.deletions)", "\(c.changedFileCount)"].joined(separator: "\u{0}")
    }

    private static func describe(_ r: GitGraphRow) -> String {
        "\(r.commit.sha)|\(r.lane)|\(r.colorIndex)|\(r.laneCount)|" + r.segments.map { s -> String in
            let kind = switch s.kind { case .passThrough: "p"; case .incoming: "i"; case .outgoing: "o" }
            return "\(s.fromLane)>\(s.toLane):\(s.colorIndex)\(kind)"
        }.joined(separator: ",")
    }
    private static func describe(_ r: GraphRow) -> String {
        "\(r.sha)|\(r.lane)|\(r.colorIndex)|\(r.laneCount)|" + r.segments.map { s -> String in
            let kind = switch s.kind { case .passThrough: "p"; case .incoming: "i"; case .outgoing: "o" }
            return "\(s.fromLane)>\(s.toLane):\(s.colorIndex)\(kind)"
        }.joined(separator: ",")
    }

    private static func describe(_ c: GitKit.GitCommitFileChange) -> String { "\(c.path)|\(c.previousPath ?? "-")|\(c.kind)" }
    private static func describe(_ c: FlotillaCore.GitCommitFileChange) -> String {
        let kind = switch c.kind {
        case .added: "added"; case .modified: "modified"; case .deleted: "deleted"; case .renamed: "renamed"
        case .copied: "copied"; case .typeChanged: "typeChanged"; case .unmerged: "unmerged"
        }
        return "\(c.path)|\(c.previousPath ?? "-")|\(kind)"
    }
}
