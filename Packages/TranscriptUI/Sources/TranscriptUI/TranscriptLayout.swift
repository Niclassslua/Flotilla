import Foundation
import SessionKit
import CompanionKit

/// One row of the rendered transcript.
public enum TranscriptItem: Identifiable, Equatable, Sendable {
    case user(id: String, text: String)
    case assistant(id: String, text: String)
    case toolGroup(id: String, calls: [ToolCall])
    case questions(id: String, call: ToolCall, questions: [TranscriptQuestion])
    case system(id: String, text: String)
    case image(id: String, mimeType: String, base64: String, filename: String?)
    case handoff(id: String, from: AgentKind, to: AgentKind)
    case resolved(id: String, text: String, isPositive: Bool)
    case failed(id: String, message: String)

    public var id: String {
        switch self {
        case .user(let id, _), .assistant(let id, _), .toolGroup(let id, _), .questions(let id, _, _), .system(let id, _),
             .image(let id, _, _, _), .handoff(let id, _, _), .resolved(let id, _, _), .failed(let id, _):
            id
        }
    }
}

/// A `toolUse` with its `toolResult`, if one has arrived.
public struct ToolCall: Identifiable, Sendable, Equatable {
    public let id: String
    public var tool: String
    public var input: [String: String]
    public var output: String?
    public var isError: Bool
    public var startedAt: Date

    public init(id: String, tool: String, input: [String: String], output: String?, isError: Bool, startedAt: Date) {
        self.id = id
        self.tool = tool
        self.input = input
        self.output = output
        self.isError = isError
        self.startedAt = startedAt
    }

    public var isRunning: Bool { output == nil }

    /// A human-facing name for the provider's tool identifier.
    ///
    /// Codex calls its shell tool `exec`. That name is useful when debugging
    /// provider payloads, but it is not meaningful in a transcript on its
    /// own. Keep `tool` unchanged as the raw identifier and only normalize it
    /// at the presentation boundary.
    public var displayName: String {
        switch tool {
        case "exec": "Run command"
        case "apply_patch": "Edit files"
        case "view_image": "View image"
        case "search_query": "Search the web"
        case "open": "Open page"
        case "click": "Follow link"
        case "find": "Find text"
        case "screenshot": "Take screenshot"
        case _ where TranscriptQuestions.tools.contains(tool): "Ask question"
        default: tool
        }
    }

    /// `Run command · npm test`, `Edit · Sources/App.swift`.
    public var summary: String {
        guard let subject else { return displayName }
        return "\(displayName) · \(subject)"
    }

    /// The command, path, or pattern the call acts on.
    public var subject: String? {
        if let path = input["file_path"] ?? input["path"] {
            return (path as NSString).lastPathComponent
        }
        let value = input["command"] ?? input["cmd"] ?? input["pattern"] ?? input["url"] ?? input["query"] ?? input["description"]
        guard let value else { return nil }
        return Self.readableArgument(value)
    }

    private static func readableArgument(_ value: String) -> String {
        guard let data = value.data(using: .utf8),
              let json = try? JSONSerialization.jsonObject(with: data),
              let array = json as? [Any] else { return value }
        return array.map { String(describing: $0) }.joined(separator: " ")
    }

    /// A file the call touched, for opening the file viewer or diff.
    public var filePath: String? {
        input["file_path"] ?? input["path"]
    }

    public var isEdit: Bool { ["Edit", "Write", "MultiEdit", "apply_patch", "edit", "write", "write_to_file", "replace_file_content"].contains(tool) }

    public var systemImage: String {
        switch tool {
        case "Bash", "shell", "run_command", "exec_command", "exec": "terminal"
        case "Edit", "MultiEdit", "apply_patch", "edit", "replace_file_content": "pencil"
        case "Write", "write", "write_to_file": "square.and.pencil"
        case "Read", "read", "view_file": "doc.text"
        case "Grep", "Glob", "grep", "glob": "magnifyingglass"
        case "WebFetch", "WebSearch": "globe"
        case "Task": "person.2"
        default: "wrench.and.screwdriver"
        }
    }
}

public enum TranscriptLayout {
    /// Pairs tool calls and collapses consecutive ones into groups.
    ///
    /// Pairs by id directly rather than through `ToolCallPairing`: that type
    /// synthesizes a result for any unanswered call, which is right for a
    /// handoff and wrong here — an unanswered call is the one still running.
    public static func items(from events: [TranscriptEvent]) -> [TranscriptItem] {
        var results: [String: (String, Bool)] = [:]
        for event in events {
            if case .toolResult(let useID, let output, let isError, _) = event.content {
                results[useID] = (output, isError)
            }
        }

        var items: [TranscriptItem] = []
        var group: (id: String, calls: [ToolCall])?
        // An agent typically `Read`s a screenshot, then `SendUserFile`s it:
        // both downsample the same bytes, so show the image once.
        var shownImages = Set<String>()

        func flush() {
            if let current = group { items.append(.toolGroup(id: current.id, calls: current.calls)) }
            group = nil
        }

        for event in events {
            switch event.content {
            case .toolUse(let useID, let tool, let input, let timestamp):
                let result = results[useID]
                let call = ToolCall(
                    id: useID,
                    tool: tool,
                    input: input,
                    output: result?.0,
                    isError: result?.1 ?? false,
                    startedAt: timestamp
                )
                if let questions = TranscriptQuestions.parse(call) {
                    flush()
                    items.append(.questions(id: event.id, call: call, questions: questions))
                    continue
                }
                if group == nil { group = (event.id, []) }
                group?.calls.append(call)
            case .toolResult:
                continue
            case .userMessage(let text, _):
                flush()
                items.append(.user(id: event.id, text: text))
            case .assistantMessage(let text, _):
                flush()
                items.append(.assistant(id: event.id, text: text))
            case .systemNote(let text, _):
                flush()
                items.append(.system(id: event.id, text: text))
            case .image(let mimeType, let base64, let filename, _):
                guard shownImages.insert(base64).inserted else { continue }
                flush()
                items.append(.image(id: event.id, mimeType: mimeType, base64: base64, filename: filename))
            case .handoff(let from, let to, _):
                flush()
                items.append(.handoff(id: event.id, from: from, to: to))
            case .resolvedInteraction(let text, let isPositive):
                flush()
                items.append(.resolved(id: event.id, text: text, isPositive: isPositive))
            case .turnFailed(let message):
                flush()
                items.append(.failed(id: event.id, message: message))
            }
        }
        flush()
        return items
    }

    /// The call still waiting for its result, looking at precomputed items in O(1).
    public static func inFlightCall(in items: [TranscriptItem]) -> ToolCall? {
        switch items.last {
        case .toolGroup(_, let calls)?: calls.last(where: \.isRunning)
        case .questions(_, let call, _)? where call.isRunning: call
        default: nil
        }
    }

    /// The call still waiting for its result, which the working indicator names.
    public static func inFlightCall(in events: [TranscriptEvent]) -> ToolCall? {
        inFlightCall(in: items(from: events))
    }
}
