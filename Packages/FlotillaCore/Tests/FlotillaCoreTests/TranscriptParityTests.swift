import CoreGraphics
import FlotillaCore
import Foundation
import ImageIO
import SessionKit
import TranscriptKit
import UniformTypeIdentifiers
import XCTest

/// The Rust codecs must read and write transcripts exactly like TranscriptKit:
/// seeded random records per format, every real transcript on this machine,
/// and the writers compared record by record.
final class TranscriptParityTests: XCTestCase {
    private var scratch: URL!
    private var images: [URL] = []
    private var imageBase64: [String] = []
    private let start = Date()
    private let fixedNow = Date(timeIntervalSince1970: 1_767_323_045.5004)

    override func setUpWithError() throws {
        scratch = FileManager.default.temporaryDirectory.appendingPathComponent("transcript-parity-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: true)
        for shade in 0..<3 {
            let data = Self.png(shade: shade)
            let url = scratch.appendingPathComponent("shot\(shade).png")
            try data.write(to: url)
            images.append(url)
            imageBase64.append(data.base64EncodedString())
        }
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: scratch)
    }

    // MARK: - Reading

    func testClaudeRecordsMatch() {
        var rng = SplitMix64(seed: 0xC1A0DE)
        let swift = ClaudeTranscriptCodec(homeDirectory: scratch)
        let rust = RustClaudeTranscriptCodec(homeDirectory: scratch)
        compareRecords(count: 3_000, rng: &rng, make: claudeRecord, swift: swift.readRecords, rust: rust.readRecords)
    }

    func testCodexRecordsMatch() {
        var rng = SplitMix64(seed: 0xC0DE5)
        let swift = CodexTranscriptCodec(homeDirectory: scratch)
        let rust = RustCodexTranscriptCodec(homeDirectory: scratch)
        compareRecords(count: 3_000, rng: &rng, make: codexRecord, swift: swift.readRecords, rust: rust.readRecords)
    }

    func testCursorRecordsMatch() {
        var rng = SplitMix64(seed: 0xC0250)
        let now = fixedNow
        let swift = CursorTranscriptCodec(homeDirectory: scratch, now: { now })
        let rust = RustCursorTranscriptCodec(homeDirectory: scratch, fixedNow: now)
        compareRecords(count: 3_000, rng: &rng, make: cursorRecord, swift: swift.readRecords, rust: rust.readRecords)
    }

    /// Every transcript the agents left on this machine (capped per agent).
    func testRealTranscriptsMatch() throws {
        let home = FileManager.default.homeDirectoryForCurrentUser
        let now = fixedNow
        let pairs: [(String, any TranscriptReading, any TranscriptReading, [URL])] = [
            ("claude", ClaudeTranscriptCodec(), RustClaudeTranscriptCodec(),
             Self.files(under: home.appendingPathComponent(".claude/projects"), ext: "jsonl")),
            ("codex", CodexTranscriptCodec(), RustCodexTranscriptCodec(),
             Self.files(under: home.appendingPathComponent(".codex/sessions"), ext: "jsonl")),
            ("cursor", CursorTranscriptCodec(now: { now }), RustCursorTranscriptCodec(fixedNow: now),
             Self.files(under: home.appendingPathComponent(".cursor/projects"), ext: "jsonl")),
            ("antigravity", AntigravityTranscriptCodec(), RustAntigravityTranscriptCodec(),
             Self.files(under: home.appendingPathComponent(".gemini/antigravity-cli/conversations"), ext: "db")),
        ]
        var compared = 0
        for (name, swift, rust, files) in pairs {
            for url in files.prefix(40) {
                let input: URL
                if url.pathExtension == "jsonl" {
                    input = scratch.appendingPathComponent(UUID().uuidString).appendingPathExtension("jsonl")
                    try Data(contentsOf: url).write(to: input)
                } else {
                    input = url
                }
                let expected = try? swift.readNative(at: input)
                let actual = try? rust.readNative(at: input)
                XCTAssertTrue(expected.map(describe) == actual.map(describe), "\(name): \(url.path)")
                XCTAssertEqual(try? swift.embeddedSessionID(at: input), try? rust.embeddedSessionID(at: input), url.path)
                compared += 1
            }
        }
        print("compared \(compared) real transcripts")
    }

    // MARK: - Writing

    func testWritersMatch() async throws {
        var rng = SplitMix64(seed: 0x3217E)
        let now = fixedNow
        for round in 0..<150 {
            let entries = randomEntries(&rng)
            let workingDirectory = URL(fileURLWithPath: pick(&rng, ["/Users/me/repo", "/private/tmp/a b/x.y", "/w"]))
            let sessionID = UUID().uuidString.lowercased()
            let swiftHome = scratch.appendingPathComponent("swift-\(round)")
            let rustHome = scratch.appendingPathComponent("rust-\(round)")

            // Claude
            let claude = (ClaudeTranscriptCodec(homeDirectory: swiftHome, gitBranch: "main"),
                          RustClaudeTranscriptCodec(homeDirectory: rustHome, gitBranch: "main"))
            XCTAssertEqual(describe(claude.0.sanitize(entries)), describe(claude.1.sanitize(entries)))
            let claudeFiles = (try await claude.0.writeNative(claude.0.sanitize(entries), workingDirectory: workingDirectory, sessionID: sessionID),
                               try await claude.1.writeNative(claude.1.sanitize(entries), workingDirectory: workingDirectory, sessionID: sessionID))
            try assertSameRecords(claudeFiles.0.transcriptURL!, claudeFiles.1.transcriptURL!, swiftHome, rustHome)
            XCTAssertEqual(try claude.1.transcriptURL(sessionID: sessionID, workingDirectory: workingDirectory)?.path,
                           claudeFiles.1.transcriptURL?.path)
            XCTAssertEqual(try claude.1.embeddedSessionID(at: claudeFiles.0.transcriptURL!), sessionID)

            // Codex
            let codex = (CodexTranscriptCodec(homeDirectory: swiftHome, now: { now }),
                         RustCodexTranscriptCodec(homeDirectory: rustHome, fixedNow: now))
            XCTAssertEqual(describe(codex.0.sanitize(entries)), describe(codex.1.sanitize(entries)))
            let codexFiles = (try await codex.0.writeNative(codex.0.sanitize(entries), workingDirectory: workingDirectory, sessionID: sessionID),
                              try await codex.1.writeNative(codex.1.sanitize(entries), workingDirectory: workingDirectory, sessionID: sessionID))
            try assertSameRecords(codexFiles.0.transcriptURL!, codexFiles.1.transcriptURL!, swiftHome, rustHome)
            let found = try codex.1.discoverSession(workingDirectory: workingDirectory, since: now.addingTimeInterval(-60))
            XCTAssertEqual(found?.sessionID, sessionID)
            XCTAssertEqual(found?.url.path, codexFiles.1.transcriptURL?.path)

            // Cursor
            let cursor = (CursorTranscriptCodec(homeDirectory: swiftHome, now: { now }),
                          RustCursorTranscriptCodec(homeDirectory: rustHome, fixedNow: now))
            XCTAssertEqual(describe(cursor.0.sanitize(entries)), describe(cursor.1.sanitize(entries)))
            let cursorFiles = (try await cursor.0.writeNative(cursor.0.sanitize(entries), workingDirectory: workingDirectory, sessionID: sessionID),
                               try await cursor.1.writeNative(cursor.1.sanitize(entries), workingDirectory: workingDirectory, sessionID: sessionID))
            try assertSameRecords(cursorFiles.0.transcriptURL!, cursorFiles.1.transcriptURL!, swiftHome, rustHome)
            let bucket = CursorTranscriptCodec.chatBucketHash(for: workingDirectory.path)
            try assertSameRecords(
                swiftHome.appendingPathComponent(".cursor/chats/\(bucket)/\(sessionID)/meta.json"),
                rustHome.appendingPathComponent(".cursor/chats/\(bucket)/\(sessionID)/meta.json"),
                swiftHome, rustHome
            )
            // meta.json keeps whole milliseconds, so look from a second earlier.
            XCTAssertEqual(try cursor.1.discoverSession(workingDirectory: workingDirectory, since: now.addingTimeInterval(-1))?.sessionID, sessionID)

            // Antigravity: the payload differs only in the session uuid it mints.
            let brain = (swiftHome.appendingPathComponent("brain"), rustHome.appendingPathComponent("brain"))
            let agy = (AntigravityTranscriptCodec(brainDirectory: brain.0, now: { now }),
                       RustAntigravityTranscriptCodec(brainDirectory: brain.1, fixedNow: now))
            XCTAssertEqual(describe(agy.0.sanitize(entries)), describe(agy.1.sanitize(entries)))
            let agyFiles = (try await agy.0.writeNative(agy.0.sanitize(entries), workingDirectory: workingDirectory, sessionID: sessionID),
                            try await agy.1.writeNative(agy.1.sanitize(entries), workingDirectory: workingDirectory, sessionID: sessionID))
            XCTAssertEqual(try Self.steps(agyFiles.0.transcriptURL!), try Self.steps(agyFiles.1.transcriptURL!))
            XCTAssertEqual(describe(try agy.0.readNative(at: agyFiles.1.transcriptURL!)),
                           describe(try agy1Read(agy.1, agyFiles.0.transcriptURL!)))

            // OpenCode: fully deterministic.
            let openCode = (OpenCodeTranscriptCodec(stagingDirectory: swiftHome.appendingPathComponent("oc"), now: { now }, importSession: { _ in }),
                            RustOpenCodeTranscriptCodec(stagingDirectory: rustHome.appendingPathComponent("oc"), fixedNow: now, importSession: { _ in }))
            XCTAssertEqual(describe(openCode.0.sanitize(entries)), describe(openCode.1.sanitize(entries)))
            let ocFiles = (try await openCode.0.writeNative(openCode.0.sanitize(entries), workingDirectory: workingDirectory, sessionID: sessionID),
                           try await openCode.1.writeNative(openCode.1.sanitize(entries), workingDirectory: workingDirectory, sessionID: sessionID))
            XCTAssertEqual(ocFiles.0.nativeSessionID, ocFiles.1.nativeSessionID)
            try assertSameRecords(ocFiles.0.transcriptURL!, ocFiles.1.transcriptURL!, swiftHome, rustHome)
            XCTAssertEqual(describe(try openCode.0.readNative(at: ocFiles.1.transcriptURL!)),
                           describe(try openCode.1.readNative(at: ocFiles.0.transcriptURL!)))

            // Cleanup leaves nothing a resume could find.
            try claude.1.removeNativeState(sessionID: sessionID, workingDirectory: workingDirectory)
            try codex.1.removeNativeState(sessionID: sessionID, workingDirectory: workingDirectory)
            try cursor.1.removeNativeState(sessionID: sessionID, workingDirectory: workingDirectory)
            try agy.1.removeNativeState(sessionID: sessionID, workingDirectory: workingDirectory)
            XCTAssertNil(try claude.1.transcriptURL(sessionID: sessionID, workingDirectory: workingDirectory))
            XCTAssertNil(try codex.1.transcriptURL(sessionID: sessionID, workingDirectory: workingDirectory))
            XCTAssertNil(try cursor.1.transcriptURL(sessionID: sessionID, workingDirectory: workingDirectory))
            XCTAssertNil(try agy.1.transcriptURL(sessionID: sessionID, workingDirectory: workingDirectory))
        }
    }

    private func agy1Read(_ codec: RustAntigravityTranscriptCodec, _ url: URL) throws -> [TranscriptKit.CanonicalEntry] {
        try codec.readNative(at: url)
    }

    func testInvalidSessionIDsAreRefusedAlike() async {
        let swift = CodexTranscriptCodec(homeDirectory: scratch)
        let rust = RustCodexTranscriptCodec(homeDirectory: scratch)
        var errors: [String] = []
        for codec in [swift as any TranscriptWriting, rust] {
            do {
                _ = try await codec.writeNative([], workingDirectory: scratch, sessionID: "not-a-uuid")
            } catch {
                errors.append(String(describing: error))
            }
        }
        XCTAssertEqual(errors.count, 2)
        XCTAssertEqual(Set(errors).count, 1, "\(errors)")
    }

    // MARK: - Pairing

    func testToolCallPairingMatches() {
        var rng = SplitMix64(seed: 0xBA1E)
        let stamp = Date(timeIntervalSince1970: 1_767_323_045)
        for _ in 0..<3_000 {
            let entries: [TranscriptKit.CanonicalEntry] = (0..<Int(rng.next() % 12)).map { _ in
                let id = "c\(rng.next() % 4)"
                switch rng.next() % 5 {
                case 0: return .toolUse(id: id, tool: "t", input: Data("{}".utf8), timestamp: stamp)
                case 1: return .toolResult(toolUseID: id, output: "o\(rng.next() % 3)", isError: rng.next() % 2 == 0, timestamp: stamp)
                case 2: return .assistantMessage(text: "a", timestamp: stamp)
                case 3: return .userMessage(text: "u", timestamp: stamp)
                default: return .systemNote(text: "n", timestamp: stamp)
                }
            }
            let swift = ToolCallPairing.pair(entries)
            let rust = ToolCallPairing.core(entries)
            XCTAssertEqual(swift, rust)
        }
    }

    // MARK: - Comparison

    private func compareRecords(
        count: Int,
        rng: inout SplitMix64,
        make: (inout SplitMix64) -> String,
        swift: ([Substring]) -> [TranscriptKit.CanonicalEntry],
        rust: ([Substring]) -> [TranscriptKit.CanonicalEntry]
    ) {
        var mismatches: [String] = []
        var produced = 0
        for _ in 0..<count {
            let lines = (0..<Int(rng.next() % 4) + 1).map { _ in Substring(make(&rng)) }
            let expected = describe(swift(lines))
            let actual = describe(rust(lines))
            produced += expected.count
            if expected != actual, mismatches.count < 5 {
                mismatches.append("lines: \(lines)\n  swift: \(expected)\n  rust:  \(actual)")
            }
        }
        XCTAssertTrue(mismatches.isEmpty, mismatches.joined(separator: "\n\n"))
        XCTAssertGreaterThan(produced, count / 2, "the generator should produce entries")
    }

    /// Entries as comparable text: timestamps to the microsecond (a fallback
    /// to "now" reads as `now`), tool input as normalized JSON.
    private func describe(_ entries: [TranscriptKit.CanonicalEntry]) -> [String] {
        entries.map { entry in
            let t = entry.timestamp
            let stamp = abs(t.timeIntervalSince(start)) < 600 ? "now" : String(format: "%.6f", t.timeIntervalSince1970)
            switch entry {
            case let .toolUse(id, tool, input, _):
                return "toolUse \(id) \(tool) \(Self.normalizedJSON(input)) \(stamp)"
            default:
                return "\(entry)".replacingOccurrences(of: "timestamp: \(t)", with: stamp)
            }
        }
    }

    private static func normalizedJSON(_ data: Data) -> String {
        guard let object = try? JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed]),
              let normalized = try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys, .withoutEscapingSlashes, .fragmentsAllowed])
        else { return "raw:" + String(decoding: data, as: UTF8.self) }
        return String(decoding: normalized, as: UTF8.self)
    }

    /// JSON(L) files equal record by record, ignoring key order, minted ids
    /// and the home directory each was written under.
    private func assertSameRecords(_ swiftFile: URL, _ rustFile: URL, _ swiftHome: URL, _ rustHome: URL, line: UInt = #line) throws {
        XCTAssertEqual(swiftFile.path.replacingOccurrences(of: swiftHome.path, with: "~"),
                       rustFile.path.replacingOccurrences(of: rustHome.path, with: "~"), line: line)
        let read = { (url: URL) throws -> [String] in
            var ids: [String: String] = [:]
            return try String(contentsOf: url, encoding: .utf8).split(separator: "\n").map { line in
                let object = try JSONSerialization.jsonObject(with: Data(line.utf8))
                let text = String(decoding: try JSONSerialization.data(withJSONObject: object, options: [.sortedKeys, .withoutEscapingSlashes]), as: UTF8.self)
                // Minted UUIDs become their order of appearance.
                let regex = try NSRegularExpression(pattern: "[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}")
                var result = text
                for match in regex.matches(in: text, range: NSRange(text.startIndex..., in: text)).reversed() {
                    let range = Range(match.range, in: text)!
                    let id = String(text[range])
                    let name = ids[id] ?? "id\(ids.count)"
                    ids[id] = name
                    result.replaceSubrange(Range(match.range, in: result)!, with: name)
                }
                return result
            }
        }
        let (expected, actual) = (try read(swiftFile), try read(rustFile))
        XCTAssertEqual(expected.count, actual.count, swiftFile.lastPathComponent, line: line)
        for (e, a) in zip(expected, actual) where e != a {
            XCTFail("\(swiftFile.lastPathComponent)\n  swift: \(e)\n  rust:  \(a)", line: line)
            return
        }
    }

    /// Antigravity's rows, with the minted session uuid blanked.
    private static func steps(_ url: URL) throws -> [String] {
        let db = try XCTUnwrap(SQLiteReader(url))
        return db.rows("SELECT idx, step_type, status, has_subtrajectory, metadata, step_payload, step_format FROM steps").map { row in
            row.joined(separator: "|").replacingOccurrences(
                of: "[0-9A-F]{8}-[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{12}",
                with: "UUID",
                options: .regularExpression
            )
        }
    }

    private static func files(under root: URL, ext: String) -> [URL] {
        guard let walker = FileManager.default.enumerator(at: root, includingPropertiesForKeys: [.contentModificationDateKey, .fileSizeKey]) else { return [] }
        let found = walker.compactMap { $0 as? URL }.filter {
            $0.pathExtension == ext && ((try? $0.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0) < 30_000_000
        }
        let modified = { (url: URL) in (try? url.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast }
        return found.sorted { modified($0) > modified($1) }
    }

    // MARK: - Generators

    private func pick<T>(_ rng: inout SplitMix64, _ options: [T]) -> T {
        options[Int(rng.next() % UInt64(options.count))]
    }

    private func json(_ value: Any) -> String {
        String(decoding: try! JSONSerialization.data(withJSONObject: value, options: [.fragmentsAllowed]), as: UTF8.self)
    }

    private func text(_ rng: inout SplitMix64) -> String {
        pick(&rng, [
            "hello", "", "   ", "\n\t", "fix the bug\nplease", "  padded  ", "émoji 👩‍💻 text", "<system-reminder>x</system-reminder>",
            "<task-notification>done", "[SYSTEM NOTIFICATION] y", "Continue from where you left off.", "[Image: original 10x10]",
            "<turn_aborted>\nstopped\n</turn_aborted>", "<turn_aborted></turn_aborted>", "<user_query>\nq\n</user_query>",
            "<user_query><timestamp>Mon</timestamp> ask</user_query>", "<timestamp>a</timestamp>b<timestamp>c</timestamp>",
            "reply<|eos|>", "[REDACTED]", "see ![shot](\(images[0].path))", "![a](\(images[1].path) \"title\") and ![b](\(images[0].path))",
            "![remote](https://x.y/z.png)", "![rel](shot.png)", "line\r\nbreak", "\u{2028}sep\u{2029}", "\u{00A0}nbsp\u{3000}",
        ])
    }

    private func timestamp(_ rng: inout SplitMix64) -> Any {
        pick(&rng, [
            "2026-01-02T03:04:05.123Z", "2026-01-02T03:04:05Z", "2026-01-02T03:04:05.5+02:00", "2026-02-30T03:04:05.250Z",
            "2026-01-02T24:00:00Z", "2026-1-2T3:4:5Z", "2026-01-02T03:04:05.123456789Z", "2026-01-02T03:04:05Zjunk",
            "2025-12-31T23:59:59.999-0130", "garbage", "", "2026-01-02 03:04:05Z", 42, NSNull(),
        ])
    }

    private func flag(_ rng: inout SplitMix64) -> Any {
        pick(&rng, [true, false, 1, 0, 2, "true", NSNull()])
    }

    private func toolInput(_ rng: inout SplitMix64) -> Any {
        pick(&rng, [
            ["command": "ls -la"], ["command": ["git", "status"]], ["path": images[2].path], ["file_path": "/tmp/x.txt"],
            ["files": [images[0].path, "notes.md"]], ["files": ["shot1.png"]], ["files": ["file://\(images[1].path)"]],
            ["files": [images[0].path, 3]], ["query": "q", "n": 1], [:], ["filePath": images[1].path], ["url": "file://\(images[2].path)"],
            [1, 2], "string input", NSNull(), ["nested": ["a": [1, 2.5, true]], "slash": "a/b"],
        ])
    }

    private func base64(_ rng: inout SplitMix64) -> String {
        pick(&rng, [imageBase64[0], imageBase64[1], "aGk=", "aGk", "aGk==", "a Gk=", "", "!!!!", "aGk=aGk=", " ", "YQ=!=", "aGk=x", "aG==", "aGVs!", "!aGk="])
    }

    private func claudeRecord(_ rng: inout SplitMix64) -> String {
        if rng.next() % 15 == 0 {
            return pick(&rng, ["not json", "[1,2]", "{}", "{\"type\":\"user\"}", "\"str\""])
        }
        var content: Any
        switch rng.next() % 3 {
        case 0:
            content = text(&rng)
        case 1:
            content = NSNull()
        default:
            content = (0..<Int(rng.next() % 4)).map { _ -> Any in
                switch rng.next() % 7 {
                case 0: return ["type": "text", "text": text(&rng)]
                case 1:
                    var block: [String: Any] = ["type": "tool_use", "id": "t\(rng.next() % 3)", "name": pick(&rng, ["Bash", "SendUserFile", "Read"])]
                    if rng.next() % 4 != 0 { block["input"] = toolInput(&rng) }
                    return block
                case 2:
                    var block: [String: Any] = ["type": "tool_result", "tool_use_id": "t\(rng.next() % 3)"]
                    block["content"] = pick(&rng, [
                        "out", 42, 1.5, true, NSNull(),
                        [["type": "text", "text": "a"], ["type": "text", "text": "b"], ["type": "other"]],
                        [["type": "image", "source": ["data": base64(&rng), "media_type": "image/png"]]],
                    ] as [Any])
                    if rng.next() % 2 == 0 { block["is_error"] = flag(&rng) }
                    return block
                case 3: return ["type": "image", "source": ["data": base64(&rng)]]
                case 4: return ["type": "thinking", "thinking": "hmm"]
                case 5: return "bare string"
                default: return ["type": "text", "text": 7]
                }
            }
        }
        var message: [String: Any] = ["content": content]
        if rng.next() % 10 == 0 { message["model"] = "<synthetic>" }
        var record: [String: Any] = [
            "type": pick(&rng, ["user", "assistant", "assistant", "system", "mode"]),
            "message": message,
            "timestamp": timestamp(&rng),
            "sessionId": "s",
        ]
        if rng.next() % 6 == 0 { record["isSidechain"] = flag(&rng) }
        if rng.next() % 3 == 0 { record["isMeta"] = flag(&rng) }
        if rng.next() % 3 == 0 { record["turnCompanion"] = flag(&rng) }
        if rng.next() % 2 == 0 { record["cwd"] = scratch.path }
        return json(record)
    }

    private func codexRecord(_ rng: inout SplitMix64) -> String {
        let dataURI = "data:image/png;base64,\(base64(&rng))"
        let output: Any = pick(&rng, [
            "plain output", [["type": "input_text", "text": "a"], ["type": "input_text", "text": "b"]], ["text": "dict"],
            [["type": "input_image", "image_url": dataURI]], [["type": "input_image", "image_url": ["url": dataURI]]],
            [["type": "image", "source": ["data": base64(&rng), "media_type": "image/gif"]]],
            [["type": "image", "data": base64(&rng), "mime_type": "image/webp"]], json([["type": "input_image", "image_url": dataURI]]),
            dataURI, "data:image/;base64, \(base64(&rng))", "prefix data:image/png;base64,aGk=", 5,
        ] as [Any])
        let payload: [String: Any] = switch rng.next() % 7 {
        case 0: ["type": "message", "role": pick(&rng, ["user", "assistant", "developer"]),
                 "content": pick(&rng, [[["type": "input_text", "text": text(&rng)]], text(&rng), ["text": text(&rng)], 3] as [Any])]
        case 1: ["type": "function_call", "call_id": "c\(rng.next() % 3)", "name": "shell", "arguments": pick(&rng, ["{\"cmd\":\"ls\"}", "not json", 4] as [Any])]
        case 2: ["type": "custom_tool_call", "call_id": "c1", "name": "apply_patch", "input": "*** Begin Patch"]
        case 3: ["type": pick(&rng, ["function_call_output", "custom_tool_call_output"]), "call_id": "c\(rng.next() % 3)", "output": output]
        case 4: ["type": "reasoning", "summary": []]
        case 5: ["type": "item_completed", "item": ["type": "ImageView", "path": pick(&rng, [images[0].path, "file://\(images[1].path)", "/missing.png", "shot2.png"])]]
        default: ["message": text(&rng)]
        }
        let kind = switch rng.next() % 6 {
        case 0, 1, 2: "response_item"
        case 3: "event_msg"
        case 4: "compacted"
        default: "session_meta"
        }
        return json(["type": kind, "timestamp": timestamp(&rng), "payload": payload])
    }

    private func cursorRecord(_ rng: inout SplitMix64) -> String {
        if rng.next() % 12 == 0 {
            return json(["type": "turn_ended", "status": pick(&rng, ["error", "ok"]), "error": pick(&rng, ["boom", NSNull()] as [Any])])
        }
        let content: Any = rng.next() % 3 == 0 ? text(&rng) : (0..<Int(rng.next() % 4)).map { _ -> Any in
            switch rng.next() % 4 {
            case 0, 1: return ["type": "text", "text": text(&rng)]
            case 2:
                var block: [String: Any] = ["type": "tool_use", "name": pick(&rng, ["Read", "Shell"]), "input": toolInput(&rng)]
                if rng.next() % 2 == 0 { block["id"] = pick(&rng, ["", "tool-1"]) }
                return block
            default: return ["type": "image"]
            }
        }
        var record: [String: Any] = rng.next() % 3 == 0 ? ["content": content] : ["message": ["content": content]]
        if rng.next() % 5 != 0 { record["role"] = pick(&rng, ["user", "assistant", "assistant", "system"]) }
        return json(record)
    }

    private func randomEntries(_ rng: inout SplitMix64) -> [TranscriptKit.CanonicalEntry] {
        (0..<Int(rng.next() % 14)).map { index in
            let stamp = Date(timeIntervalSince1970: 1_767_000_000 + Double(index) * 7.25 + Double(rng.next() % 1000) / 1000 + 0.0004)
            switch rng.next() % 9 {
            case 0, 1: return .userMessage(text: text(&rng), timestamp: stamp)
            case 2, 3: return .assistantMessage(text: text(&rng), timestamp: stamp)
            case 4:
                let input = pick(&rng, ["{\"command\":[\"git\",\"log\"]}", "{\"path\":\"/a/b\"}", "{}", "not json", "{\"x\":1}", "{\"cmd\":\"\(String(repeating: "long ", count: 50))\"}"])
                return .toolUse(id: "call_\(rng.next() % 4)", tool: pick(&rng, ["Bash", "shell", "Read"]), input: Data(input.utf8), timestamp: stamp)
            case 5:
                return .toolResult(toolUseID: "call_\(rng.next() % 4)", output: pick(&rng, ["ok", "line1\nline2", String(repeating: "x", count: 300), ""]),
                                   isError: rng.next() % 2 == 0, timestamp: stamp)
            case 6: return .image(mimeType: "image/png", base64: imageBase64[0], filename: pick(&rng, [nil, "shot.png"]), timestamp: stamp)
            case 7: return .systemNote(text: text(&rng), timestamp: stamp)
            default: return .handoffMarker(from: pick(&rng, SessionKit.AgentKind.allCases), to: pick(&rng, SessionKit.AgentKind.allCases),
                                           reason: "user-requested", timestamp: stamp)
            }
        }
    }

    private static func png(shade: Int) -> Data {
        let context = CGContext(data: nil, width: 8, height: 8, bitsPerComponent: 8, bytesPerRow: 0,
                                space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        context.setFillColor(red: CGFloat(shade) / 3, green: 0.5, blue: 0.2, alpha: 1)
        context.fill(CGRect(x: 0, y: 0, width: 8, height: 8))
        let data = NSMutableData()
        let destination = CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil)!
        CGImageDestinationAddImage(destination, context.makeImage()!, nil)
        CGImageDestinationFinalize(destination)
        return data as Data
    }
}

/// Just enough SQLite to read rows back as text (blobs as hex).
private final class SQLiteReader {
    private var db: OpaquePointer?

    init?(_ url: URL) {
        guard sqlite3_open_v2(url.path, &db, SQLITE_OPEN_READONLY, nil) == SQLITE_OK else { return nil }
    }

    deinit { sqlite3_close(db) }

    func rows(_ sql: String) -> [[String]] {
        var statement: OpaquePointer?
        defer { sqlite3_finalize(statement) }
        guard sqlite3_prepare_v2(db, sql, -1, &statement, nil) == SQLITE_OK else { return [] }
        var rows: [[String]] = []
        while sqlite3_step(statement) == SQLITE_ROW {
            rows.append((0..<sqlite3_column_count(statement)).map { column in
                if sqlite3_column_type(statement, column) == SQLITE_BLOB, let bytes = sqlite3_column_blob(statement, column) {
                    let data = Data(bytes: bytes, count: Int(sqlite3_column_bytes(statement, column)))
                    // Latin-1 keeps every byte, so the uuid stays findable.
                    return String(decoding: data, as: UTF8.self).isEmpty ? "" : String(data: data, encoding: .isoLatin1)!
                }
                return sqlite3_column_text(statement, column).map { String(cString: $0) } ?? "NULL"
            })
        }
        return rows
    }
}

import SQLite3
