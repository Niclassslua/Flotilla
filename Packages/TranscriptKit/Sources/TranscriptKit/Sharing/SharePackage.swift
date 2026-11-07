import Foundation
import SessionKit

/// The `flotilla-share/1` package: what a shared session carries inside its
/// snapshot commit, under ``SharePackage/directory``.
///
/// Two files — `manifest.json` (who, what, which code) and `transcript.jsonl`
/// (the conversation as ``CanonicalEntry`` lines, `flotilla.session/1`). The
/// transcript is not gzipped: git already zlib-compresses every blob, and a
/// plain file stays readable with `git show <ref>:.flotilla-share/transcript.jsonl`.
public enum SharePackage {
    public static let directory = ".flotilla-share"
    public static let manifestPath = "\(directory)/manifest.json"
    public static let transcriptPath = "\(directory)/transcript.jsonl"

    /// Placeholders the sender's absolute paths are rewritten to. `worktree`
    /// is swapped for the recipient's worktree on take-over; `home` never is,
    /// so an imported transcript cannot address the recipient's home folder.
    public static let worktreeToken = "<worktree>"
    public static let homeToken = "<home>"
}

public struct ShareManifest: Codable, Sendable, Equatable {
    public static let currentFormat = "flotilla-share/1"

    public struct Sender: Codable, Sendable, Equatable {
        public var githubLogin: String
        public var gitName: String?
        public var gitEmail: String?

        public init(githubLogin: String, gitName: String? = nil, gitEmail: String? = nil) {
            self.githubLogin = githubLogin
            self.gitName = gitName
            self.gitEmail = gitEmail
        }
    }

    public struct SessionInfo: Codable, Sendable, Equatable {
        public var title: String
        public var goal: String
        public var agent: AgentKind
        public var model: String?
        public var createdAt: Date
        public var linkedIssueNumber: Int?
        public var linkedIssueTitle: String?
        public var linkedIssueURL: String?

        public init(
            title: String,
            goal: String,
            agent: AgentKind,
            model: String? = nil,
            createdAt: Date,
            linkedIssueNumber: Int? = nil,
            linkedIssueTitle: String? = nil,
            linkedIssueURL: String? = nil
        ) {
            self.title = title
            self.goal = goal
            self.agent = agent
            self.model = model
            self.createdAt = createdAt
            self.linkedIssueNumber = linkedIssueNumber
            self.linkedIssueTitle = linkedIssueTitle
            self.linkedIssueURL = linkedIssueURL
        }
    }

    public struct Code: Codable, Sendable, Equatable {
        public var headCommit: String
        public var headBranch: String
        public var hasUncommittedChanges: Bool
        public var pullRequest: Int?

        public init(headCommit: String, headBranch: String, hasUncommittedChanges: Bool, pullRequest: Int? = nil) {
            self.headCommit = headCommit
            self.headBranch = headBranch
            self.hasUncommittedChanges = hasUncommittedChanges
            self.pullRequest = pullRequest
        }
    }

    public struct Transcript: Codable, Sendable, Equatable {
        public var format: String
        public var entryCount: Int
        public var userTurns: Int
        public var slicedAtCompaction: Bool
        /// Rule id → number of values masked.
        public var redactions: [String: Int]

        public init(format: String = ShareTranscriptCodec.format, entryCount: Int, userTurns: Int, slicedAtCompaction: Bool, redactions: [String: Int]) {
            self.format = format
            self.entryCount = entryCount
            self.userTurns = userTurns
            self.slicedAtCompaction = slicedAtCompaction
            self.redactions = redactions
        }
    }

    public var format: String
    public var shareID: String
    public var sharedAt: Date
    public var sender: Sender
    public var session: SessionInfo
    public var code: Code
    public var transcript: Transcript

    public init(
        format: String = ShareManifest.currentFormat,
        shareID: String,
        sharedAt: Date,
        sender: Sender,
        session: SessionInfo,
        code: Code,
        transcript: Transcript
    ) {
        self.format = format
        self.shareID = shareID
        self.sharedAt = sharedAt
        self.sender = sender
        self.session = session
        self.code = code
        self.transcript = transcript
    }

    /// Whether this Flotilla understands the package. Only the major version
    /// matters: `flotilla-share/1.x` adds fields an older reader ignores.
    public var isSupported: Bool {
        format == Self.currentFormat || format.hasPrefix(Self.currentFormat + ".")
    }

    public func encoded() throws -> Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        encoder.dateEncodingStrategy = .iso8601
        return try encoder.encode(self)
    }

    public static func decode(_ data: Data) throws -> ShareManifest {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return try decoder.decode(ShareManifest.self, from: data)
    }
}

/// `flotilla.session/1`: one ``CanonicalEntry`` per JSON line, oldest first.
///
/// `toolUse.input` is base64 so the provider's raw JSON bytes survive byte for
/// byte — `CanonicalEntry` keeps them opaque on purpose. Unknown line types are
/// skipped on read, as the native codecs skip unknown records.
public enum ShareTranscriptCodec {
    public static let format = "flotilla.session/1"

    public static func encode(_ entries: [CanonicalEntry]) throws -> Data {
        var output = Data()
        for entry in entries {
            let object = line(for: entry)
            output.append(try JSONSerialization.data(withJSONObject: object, options: [.sortedKeys, .withoutEscapingSlashes]))
            output.append(0x0A)
        }
        return output
    }

    public static func decode(_ data: Data) -> [CanonicalEntry] {
        String(decoding: data, as: UTF8.self)
            .split(separator: "\n", omittingEmptySubsequences: true)
            .compactMap { line in
                guard let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any] else { return nil }
                return entry(from: object)
            }
    }

    private static func line(for entry: CanonicalEntry) -> [String: Any] {
        switch entry {
        case let .userMessage(text, timestamp):
            return ["t": "user", "text": text, "ts": stamp(timestamp)]
        case let .assistantMessage(text, timestamp):
            return ["t": "assistant", "text": text, "ts": stamp(timestamp)]
        case let .toolUse(id, tool, input, timestamp):
            return ["t": "toolUse", "id": id, "tool": tool, "input": input.base64EncodedString(), "ts": stamp(timestamp)]
        case let .toolResult(toolUseID, output, isError, timestamp):
            return ["t": "toolResult", "toolUseID": toolUseID, "output": output, "isError": isError, "ts": stamp(timestamp)]
        case let .image(mimeType, base64, filename, timestamp):
            var object: [String: Any] = ["t": "image", "mime": mimeType, "base64": base64, "ts": stamp(timestamp)]
            if let filename { object["filename"] = filename }
            return object
        case let .handoffMarker(from, to, reason, timestamp):
            return ["t": "handoff", "from": from.rawValue, "to": to.rawValue, "reason": reason, "ts": stamp(timestamp)]
        case let .systemNote(text, timestamp):
            return ["t": "system", "text": text, "ts": stamp(timestamp)]
        }
    }

    private static func entry(from object: [String: Any]) -> CanonicalEntry? {
        let timestamp = date(object["ts"] as? String)
        switch object["t"] as? String {
        case "user":
            return (object["text"] as? String).map { .userMessage(text: $0, timestamp: timestamp) }
        case "assistant":
            return (object["text"] as? String).map { .assistantMessage(text: $0, timestamp: timestamp) }
        case "toolUse":
            guard let id = object["id"] as? String, let tool = object["tool"] as? String,
                  let input = (object["input"] as? String).flatMap({ Data(base64Encoded: $0) }) else { return nil }
            return .toolUse(id: id, tool: tool, input: input, timestamp: timestamp)
        case "toolResult":
            guard let toolUseID = object["toolUseID"] as? String else { return nil }
            return .toolResult(
                toolUseID: toolUseID,
                output: object["output"] as? String ?? "",
                isError: object["isError"] as? Bool ?? false,
                timestamp: timestamp
            )
        case "image":
            guard let mime = object["mime"] as? String, let base64 = object["base64"] as? String else { return nil }
            return .image(mimeType: mime, base64: base64, filename: object["filename"] as? String, timestamp: timestamp)
        case "handoff":
            guard let from = (object["from"] as? String).flatMap(AgentKind.init(rawValue:)),
                  let to = (object["to"] as? String).flatMap(AgentKind.init(rawValue:)) else { return nil }
            return .handoffMarker(from: from, to: to, reason: object["reason"] as? String ?? "", timestamp: timestamp)
        case "system":
            return (object["text"] as? String).map { .systemNote(text: $0, timestamp: timestamp) }
        default:
            return nil
        }
    }

    private static func stamp(_ date: Date) -> String {
        date.formatted(Date.ISO8601FormatStyle(includingFractionalSeconds: true))
    }

    private static func date(_ string: String?) -> Date {
        guard let string else { return Date(timeIntervalSince1970: 0) }
        let fractional = Date.ISO8601FormatStyle(includingFractionalSeconds: true)
        return (try? fractional.parse(string)) ?? (try? Date.ISO8601FormatStyle().parse(string)) ?? Date(timeIntervalSince1970: 0)
    }
}

extension CanonicalEntry {
    /// Every human-readable string in the entry rewritten by `transform`;
    /// `toolUse.input` is transformed as its UTF-8 JSON text. Used for
    /// redaction on export and path-token replacement on import.
    public func mapStrings(_ transform: (String) -> String) -> CanonicalEntry {
        switch self {
        case let .userMessage(text, timestamp):
            return .userMessage(text: transform(text), timestamp: timestamp)
        case let .assistantMessage(text, timestamp):
            return .assistantMessage(text: transform(text), timestamp: timestamp)
        case let .toolUse(id, tool, input, timestamp):
            let json = String(decoding: input, as: UTF8.self)
            return .toolUse(id: id, tool: tool, input: Data(transform(json).utf8), timestamp: timestamp)
        case let .toolResult(toolUseID, output, isError, timestamp):
            return .toolResult(toolUseID: toolUseID, output: transform(output), isError: isError, timestamp: timestamp)
        case .image:
            return self
        case let .handoffMarker(from, to, reason, timestamp):
            return .handoffMarker(from: from, to: to, reason: transform(reason), timestamp: timestamp)
        case let .systemNote(text, timestamp):
            return .systemNote(text: transform(text), timestamp: timestamp)
        }
    }
}
