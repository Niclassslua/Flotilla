import XCTest
import SessionKit
@testable import TranscriptKit

/// The share package is a wire format between two people's Macs: a lossy
/// encode silently changes what the recipient's agent believes happened, and a
/// redaction miss publishes a secret to everyone with repo access.
final class SharePackageTests: XCTestCase {
    /// Timestamps travel as ISO 8601 with milliseconds — the precision the
    /// agents' own transcripts carry — so fixtures use a value exact at it.
    private let t = Date(timeIntervalSince1970: 1_793_990_000.5)

    // MARK: flotilla.session/1

    func testEveryEntryKindRoundTripsIncludingRawToolInputBytes() throws {
        // Codex stores arguments as a JSON *string*; the bytes must survive
        // exactly, including escaped slashes and key order.
        let rawInput = Data(#"{"z":1,"cmd":"ls \/tmp","a":[true,null]}"#.utf8)
        let entries: [CanonicalEntry] = [
            .userMessage(text: "hi ü 🛟\nline two", timestamp: t),
            .assistantMessage(text: "**done**", timestamp: t),
            .toolUse(id: "toolu_1", tool: "Bash", input: rawInput, timestamp: t),
            .toolResult(toolUseID: "toolu_1", output: "ok", isError: true, timestamp: t),
            .image(mimeType: "image/png", base64: "iVBORw0KGgo=", filename: "shot.png", timestamp: t),
            .image(mimeType: "image/jpeg", base64: "/9j/", filename: nil, timestamp: t),
            .handoffMarker(from: .codexCLI, to: .claudeCode, reason: "Shared by @a", timestamp: t),
            .systemNote(text: "note", timestamp: t),
        ]
        let decoded = ShareTranscriptCodec.decode(try ShareTranscriptCodec.encode(entries))
        XCTAssertEqual(decoded.count, entries.count)
        for (lhs, rhs) in zip(decoded, entries) {
            XCTAssertEqual(lhs, rhs)
        }
        guard case let .toolUse(_, _, input, _) = decoded[2] else { return XCTFail("tool use lost") }
        XCTAssertEqual(input, rawInput)
    }

    func testUnknownLineTypesAreSkippedNotFatal() {
        let data = Data("""
        {"t":"user","text":"kept","ts":"2026-11-07T10:00:00.000Z"}
        {"t":"hologram","text":"from a newer Flotilla"}
        not json at all
        {"t":"assistant","text":"also kept","ts":"2026-11-07T10:00:01Z"}
        """.utf8)
        XCTAssertEqual(ShareTranscriptCodec.decode(data).count, 2)
    }

    func testManifestRoundTripsAndRejectsANewerMajorVersion() throws {
        let manifest = ShareManifest(
            shareID: "8f3a91c2",
            sharedAt: Date(timeIntervalSince1970: 1_793_990_000),
            sender: .init(githubLogin: "alice", gitName: "Alice", gitEmail: "a@example.com"),
            session: .init(title: "Fix margins", goal: "g", agent: .claudeCode, model: "opus", createdAt: Date(timeIntervalSince1970: 1_793_900_000)),
            code: .init(headCommit: "abc", headBranch: "flotilla/fix", hasUncommittedChanges: true, pullRequest: 7),
            transcript: .init(entryCount: 3, userTurns: 1, slicedAtCompaction: false, redactions: ["github-token": 2])
        )
        let decoded = try ShareManifest.decode(try manifest.encoded())
        XCTAssertEqual(decoded, manifest)
        XCTAssertTrue(decoded.isSupported)

        var newer = manifest
        newer.format = "flotilla-share/2"
        XCTAssertFalse(newer.isSupported)
        newer.format = "flotilla-share/1.3"
        XCTAssertTrue(newer.isSupported, "a minor bump only adds fields")
    }

    // MARK: SecretRedactor

    private func redactText(_ text: String, environment: [String: String] = [:]) -> (String, [String]) {
        let result = SecretRedactor(environment: environment).redact([.userMessage(text: text, timestamp: t)])
        guard case let .userMessage(redacted, _) = result.entries[0] else { return ("", []) }
        return (redacted, result.hits.map(\.rule))
    }

    func testEachRuleMasksItsSecretAndLeavesLookalikesAlone() {
        let cases: [(rule: String, secret: String, input: String)] = [
            ("aws-access-key", "AKIAIOSFODNN7EXAMPLE", "key AKIAIOSFODNN7EXAMPLE here"),
            ("github-token", "ghp_" + String(repeating: "a", count: 36), "token ghp_\(String(repeating: "a", count: 36))"),
            ("github-token", "github_pat_" + String(repeating: "B", count: 62), "github_pat_\(String(repeating: "B", count: 62))"),
            ("anthropic-key", "sk-ant-api03-abcdefghijklmnopqrstuv", "ANTHROPIC sk-ant-api03-abcdefghijklmnopqrstuv"),
            ("openai-key", "sk-proj-abcdefghijklmnopqrstuvwx", "use sk-proj-abcdefghijklmnopqrstuvwx now"),
            ("slack-token", "xoxb-1234567890-abcdef", "xoxb-1234567890-abcdef"),
            ("stripe-key", "sk_" + "live_abcdefghijklmnopqrstuvwx", "sk_" + "live_abcdefghijklmnopqrstuvwx"),
            ("google-api-key", "AIza" + String(repeating: "c", count: 35), "AIza\(String(repeating: "c", count: 35))"),
            ("jwt", "eyJhbGciOiJIUzI1.eyJzdWIiOiIxMjM0.SflKxwRJSMeKKF2QT4", "Bearer eyJhbGciOiJIUzI1.eyJzdWIiOiIxMjM0.SflKxwRJSMeKKF2QT4"),
            ("url-credentials", "deploy:hunter2pass", "git clone https://deploy:hunter2pass@github.com/x/y.git"),
            ("env-assignment", "s3cr3tvalue", "export DATABASE_PASSWORD=s3cr3tvalue"),
            ("env-assignment", "abcd1234efgh", "  API_KEY: \"abcd1234efgh\""),
        ]
        for testCase in cases {
            let (masked, rules) = redactText(testCase.input)
            XCTAssertFalse(masked.contains(testCase.secret), "\(testCase.rule) leaked in: \(masked)")
            XCTAssertTrue(masked.contains("[REDACTED:\(testCase.rule)]"), "\(testCase.rule) not attributed: \(masked)")
            XCTAssertEqual(rules, [testCase.rule], testCase.input)
        }

        let harmless = [
            "the task-ant-colony skeleton",            // not sk-ant-
            "AKIA is a prefix but AKIA123 is too short",
            "https://github.com/x/y.git",              // no credentials
            "TOKEN_COUNT=3",                           // value too short
            "skip-this-step",
            "MONKEY=banana",                           // name not sensitive
        ]
        for text in harmless {
            let (masked, rules) = redactText(text)
            XCTAssertEqual(masked, text)
            XCTAssertTrue(rules.isEmpty, "false positive \(rules) on \(text)")
        }
    }

    func testPrivateKeyBlockIsMaskedWhole() {
        let key = "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXk\nAAAA\n-----END OPENSSH PRIVATE KEY-----"
        let (masked, rules) = redactText("cat ~/.ssh/id\n\(key)\ndone")
        XCTAssertEqual(masked, "cat ~/.ssh/id\n[REDACTED:private-key]\ndone")
        XCTAssertEqual(rules, ["private-key"])
    }

    func testKnownEnvironmentValuesAreMaskedEvenWithoutAShape() {
        let env = ["MY_SERVICE_TOKEN": "plainlookingvalue99", "PATH": "/usr/bin:/bin:/opt/homebrew/bin", "SHORT_TOKEN": "abc"]
        let (masked, rules) = redactText("output: plainlookingvalue99 and /usr/bin:/bin:/opt/homebrew/bin and abc", environment: env)
        XCTAssertEqual(masked, "output: [REDACTED:known-env-value] and /usr/bin:/bin:/opt/homebrew/bin and abc")
        XCTAssertEqual(rules, ["known-env-value"])
    }

    func testRedactingTwiceFindsNothingNew() {
        let first = SecretRedactor().redact([.userMessage(text: "export API_TOKEN=ghp_\(String(repeating: "x", count: 36))", timestamp: t)])
        XCTAssertFalse(first.hits.isEmpty)
        let second = SecretRedactor().redact(first.entries)
        XCTAssertTrue(second.hits.isEmpty, "re-masked: \(second.hits.map(\.rule))")
        XCTAssertEqual(second.entries, first.entries)
    }

    func testToolInputStaysValidJSONAndPathsBecomeTokensIncludingEscapedSlashes() throws {
        let input = try JSONSerialization.data(withJSONObject: [
            "command": "cat /Users/alice/Worktrees/proj/.env && echo OPENAI sk-proj-abcdefghijklmnopqrstuvwx",
            "cwd": "/Users/alice/Worktrees/proj",
            "note": "/Users/alice/.zshrc",
        ])
        XCTAssertTrue(String(decoding: input, as: UTF8.self).contains("\\/Users\\/alice"), "fixture must use escaped slashes")
        let result = SecretRedactor(worktreePath: "/Users/alice/Worktrees/proj/", homePath: "/Users/alice")
            .redact([.toolUse(id: "1", tool: "Bash", input: input, timestamp: t)])
        guard case let .toolUse(_, _, redacted, _) = result.entries[0] else { return XCTFail() }
        let object = try XCTUnwrap(try JSONSerialization.jsonObject(with: redacted) as? [String: String])
        XCTAssertEqual(object["cwd"], "<worktree>")
        XCTAssertEqual(object["note"], "<home>/.zshrc")
        XCTAssertEqual(object["command"], "cat <worktree>/.env && echo OPENAI [REDACTED:openai-key]")
        XCTAssertEqual(result.counts, ["openai-key": 1])
    }

    func testImportResolvesWorktreeTokenButNeverHome() {
        let entries: [CanonicalEntry] = [.toolResult(toolUseID: "1", output: "<worktree>/a.swift and <home>/x", isError: false, timestamp: t)]
        let resolved = SecretRedactor.resolvingWorktreeToken(in: entries, worktreePath: "/Users/bob/W/proj-bob/")
        XCTAssertEqual(resolved, [.toolResult(toolUseID: "1", output: "/Users/bob/W/proj-bob/a.swift and <home>/x", isError: false, timestamp: t)])
    }

    func testHitContextShowsSurroundingsButNeverTheSecret() {
        let secret = "ghp_" + String(repeating: "q", count: 40)
        let result = SecretRedactor().redact([.toolResult(toolUseID: "1", output: "prefix text \(secret) suffix text", isError: false, timestamp: t)])
        XCTAssertEqual(result.hits.count, 1)
        XCTAssertEqual(result.hits[0].entryIndex, 0)
        XCTAssertTrue(result.hits[0].context.contains("prefix text [REDACTED:github-token] suffix"))
        XCTAssertFalse(result.hits[0].context.contains(secret))
    }

    /// A prompt typed mid-turn exists only as a `queued_command` attachment;
    /// it has to reach the transcript, and so the secret scan.
    func testPromptQueuedMidTurnIsReadAndItsSecretMasked() throws {
        let secret = "ghp_" + String(repeating: "q", count: 40)
        func queued(_ mode: String, _ kind: String, _ text: String) -> String {
            #"{"type":"attachment","timestamp":"2026-11-08T15:36:48.697Z","attachment":{"type":"queued_command","commandMode":"\#(mode)","origin":{"kind":"\#(kind)"},"prompt":"\#(text)"}}"#
        }
        let lines = [
            queued("prompt", "human", "my token is \(secret)"),
            queued("task-notification", "task-notification", "background task done"),
            queued("prompt", "peer", "note from another agent"),
        ]
        let entries = ClaudeTranscriptCodec().readRecords(lines.map { Substring($0) })
        guard entries.count == 1, case let .userMessage(text, stamp) = entries[0] else {
            return XCTFail("expected only the human prompt, got \(entries)")
        }
        XCTAssertTrue(text.contains(secret))

        let result = SecretRedactor().redact(entries)
        XCTAssertEqual(result.hits.map(\.rule), ["github-token"])
        XCTAssertEqual(result.entries, [.userMessage(text: "my token is [REDACTED:github-token]", timestamp: stamp)])
    }

    func testHitContextCutsAtWordsAndMarksTheCuts() {
        let secret = "ghp_" + String(repeating: "q", count: 40)
        let text = "alpha bravo charlie delta echo foxtrot golf hotel token \(secret) if you need it, india juliett kilo lima mike"
        let context = SecretRedactor().redact([.userMessage(text: text, timestamp: t)]).hits[0].context
        XCTAssertTrue(context.hasPrefix("…"), context)
        XCTAssertTrue(context.hasSuffix("…"), context)
        // Whole words either side of the cut, never a fragment.
        let words = Set(text.split(separator: " ").map(String.init))
        let inner = context.dropFirst().dropLast().split(separator: " ").map(String.init)
        XCTAssertTrue(words.contains(inner.first!), context)
        XCTAssertTrue(words.contains(inner.last!), context)
    }
}
