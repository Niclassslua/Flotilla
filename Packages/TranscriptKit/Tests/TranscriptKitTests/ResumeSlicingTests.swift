import XCTest
import SessionKit
@testable import TranscriptKit

/// `readForResume` decides what another agent — or another person — inherits
/// from a compacted session. Getting it wrong either replays the context the
/// source agent had to shed (overflowing the destination) or drops the summary
/// (the destination resumes with amnesia). Fixtures mirror the record shapes
/// measured on real transcripts on 2026-11-07.
final class ResumeSlicingTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory.appendingPathComponent("ResumeSlicing-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func write(_ lines: [[String: Any]]) throws -> URL {
        let url = directory.appendingPathComponent("\(UUID().uuidString).jsonl")
        let text = try lines.map { String(decoding: try JSONSerialization.data(withJSONObject: $0), as: UTF8.self) }
            .joined(separator: "\n")
        try text.write(to: url, atomically: true, encoding: .utf8)
        return url
    }

    // MARK: Claude

    private func claude(_ uuid: String, _ type: String, _ text: String, extra: [String: Any] = [:]) -> [String: Any] {
        var record: [String: Any] = [
            "uuid": uuid, "parentUuid": NSNull(), "type": type, "sessionId": "s",
            "timestamp": "2026-11-07T10:00:00.000Z",
            "message": ["role": type, "content": text],
        ]
        record.merge(extra) { $1 }
        return record
    }

    private func boundary(_ uuid: String, head: String?, anchor: String?, tail: String?) -> [String: Any] {
        var segment: [String: Any] = [:]
        if let head { segment["headUuid"] = head }
        if let anchor { segment["anchorUuid"] = anchor }
        if let tail { segment["tailUuid"] = tail }
        return [
            "uuid": uuid, "type": "system", "subtype": "compact_boundary", "content": "Conversation compacted",
            "timestamp": "2026-11-07T10:05:00.000Z",
            "compactMetadata": ["trigger": "auto", "preservedSegment": segment],
        ]
    }

    private func texts(_ entries: [CanonicalEntry]) -> [String] {
        entries.compactMap {
            switch $0 {
            case let .userMessage(text, _): "U:" + text
            case let .assistantMessage(text, _): "A:" + text
            default: nil
            }
        }
    }

    func testClaudeResumesFromSummaryThenPreservedSpanThenLaterTurns() throws {
        let url = try write([
            claude("u1", "user", "old question"),
            claude("a1", "assistant", "old answer"),
            claude("u2", "user", "kept question"),
            claude("a2", "assistant", "kept answer"),
            boundary("b", head: "u2", anchor: "s1", tail: "a2"),
            claude("s1", "user", "This session is being continued from a previous conversation. Summary: codeword PELICAN-42.",
                   extra: ["isCompactSummary": true]),
            claude("u3", "user", "new question"),
            claude("a3", "assistant", "new answer"),
        ])
        let codec = ClaudeTranscriptCodec(homeDirectory: directory)

        XCTAssertEqual(texts(try codec.readForResume(at: url)), [
            "U:This session is being continued from a previous conversation. Summary: codeword PELICAN-42.",
            "U:kept question", "A:kept answer",
            "U:new question", "A:new answer",
        ])
        // The companion still reads everything.
        XCTAssertEqual(texts(try codec.readNative(at: url)).first, "U:old question")
    }

    func testClaudeUsesOnlyTheLastOfSeveralCompactions() throws {
        let url = try write([
            claude("u1", "user", "first era"),
            boundary("b1", head: nil, anchor: "s1", tail: nil),
            claude("s1", "user", "summary one"),
            claude("u2", "user", "second era"),
            boundary("b2", head: "u2", anchor: "s2", tail: "u2"),
            claude("s2", "user", "summary two"),
            claude("u3", "user", "third era"),
        ])
        XCTAssertEqual(texts(try ClaudeTranscriptCodec(homeDirectory: directory).readForResume(at: url)),
                       ["U:summary two", "U:second era", "U:third era"])
    }

    func testClaudeBoundaryWithoutSegmentKeepsEverythingAfterIt() throws {
        let url = try write([
            claude("u1", "user", "gone"),
            boundary("b", head: nil, anchor: nil, tail: nil),
            claude("s1", "user", "summary"),
            claude("u2", "user", "after"),
        ])
        XCTAssertEqual(texts(try ClaudeTranscriptCodec(homeDirectory: directory).readForResume(at: url)),
                       ["U:summary", "U:after"])
    }

    func testClaudeWithoutCompactionIsUnchanged() throws {
        let url = try write([claude("u1", "user", "hello"), claude("a1", "assistant", "hi")])
        let codec = ClaudeTranscriptCodec(homeDirectory: directory)
        XCTAssertEqual(try codec.readForResume(at: url), try codec.readNative(at: url))
    }

    // MARK: Codex

    private func codex(_ type: String, _ payload: [String: Any]) -> [String: Any] {
        ["timestamp": "2026-11-07T10:00:00.000Z", "type": type, "payload": payload]
    }

    private func codexMessage(_ role: String, _ text: String) -> [String: Any] {
        codex("response_item", ["type": "message", "role": role,
                                "content": [["type": role == "user" ? "input_text" : "output_text", "text": text]]])
    }

    func testCodexRebuildsFromRetainedContextInOrderAndSkipsEncryptedSummary() throws {
        let url = try write([
            codex("session_meta", ["id": "s"]),
            codexMessage("user", "dropped by compaction"),
            codex("compacted", [
                "message": "",
                "replacement_history": [
                    ["type": "message", "role": "developer", "content": [["type": "input_text", "text": "harness rules"]]],
                    ["type": "compaction", "encrypted_content": "gAAAA…"],
                ],
                "retained_context": [
                    "user_messages": [["order": 0, "text": "remember PELICAN-42"], ["order": 3, "text": "then use SQLite"]],
                    "assistant_messages": [["order": 1, "text": "noted"], ["order": 4, "text": "SQLite it is"]],
                ],
            ]),
            codexMessage("user", "after compaction"),
        ])
        XCTAssertEqual(texts(try CodexTranscriptCodec(homeDirectory: directory).readForResume(at: url)), [
            "U:remember PELICAN-42", "A:noted", "U:then use SQLite", "A:SQLite it is", "U:after compaction",
        ])
    }

    func testCodexOlderPlainSummaryBecomesAUserTurn() throws {
        let url = try write([
            codexMessage("user", "dropped"),
            codex("compacted", ["message": "Summary: codeword PELICAN-42"]),
            codexMessage("assistant", "continuing"),
        ])
        XCTAssertEqual(texts(try CodexTranscriptCodec(homeDirectory: directory).readForResume(at: url)),
                       ["U:Summary: codeword PELICAN-42", "A:continuing"])
    }

    func testCodexReplacementHistoryFallbackKeepsOnlyConversationRoles() throws {
        let url = try write([
            codex("compacted", [
                "message": "",
                "replacement_history": [
                    ["type": "message", "role": "developer", "content": [["type": "input_text", "text": "harness"]]],
                    ["type": "message", "role": "user", "content": [["type": "input_text", "text": "kept prompt"]]],
                ],
            ]),
        ])
        XCTAssertEqual(texts(try CodexTranscriptCodec(homeDirectory: directory).readForResume(at: url)), ["U:kept prompt"])
    }
}
