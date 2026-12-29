import Foundation
import SwiftUI
import DesignSystem

/// One hit while searching the currently rendered transcript.
public struct TranscriptSearchMatch: Identifiable, Equatable, Sendable {
    public let id: String
    /// The `TranscriptItem` to scroll to — a tool match's item is its group.
    public let itemID: String
    /// Set when the match is inside a tool group or a question's collapsed
    /// options: the key that reveals it.
    public let groupID: String?
    /// The tool call within that group, to scroll to once it's expanded.
    public var callID: String?
    public let excerpt: String
}

/// Marks a search term in rendered text: every occurrence, more strongly in
/// the item the search is currently on.
public struct TranscriptHighlight: Hashable, Sendable {
    public let query: String
    public let isCurrent: Bool

    /// `nil` for a blank query, so callers can pass the search field as it is.
    public init?(query: String, isCurrent: Bool = false) {
        let needle = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !needle.isEmpty else { return nil }
        self.query = needle
        self.isCurrent = isCurrent
    }

    public func matches(_ text: String) -> Bool {
        text.range(of: query, options: .caseInsensitive) != nil
    }

    public func attributed(_ text: String) -> AttributedString {
        applied(to: AttributedString(text))
    }

    public func applied(to text: AttributedString) -> AttributedString {
        var output = text
        var searchStart = output.startIndex
        while searchStart < output.endIndex,
              let range = output[searchStart...].range(of: query, options: .caseInsensitive) {
            // Inline-code styling is merged over the run later and would
            // replace the highlight's background, so the code intent gives
            // way to a plain monospaced font here.
            for run in output[range].runs {
                if let intent = run.inlinePresentationIntent, intent.contains(.code) {
                    output[run.range].inlinePresentationIntent = intent.subtracting(.code)
                    output[run.range].font = .system(.callout, design: .monospaced)
                }
            }
            output[range].backgroundColor = isCurrent ? FlotillaColors.warning : FlotillaColors.warning.opacity(0.35)
            if isCurrent { output[range].foregroundColor = .black }
            searchStart = range.upperBound
        }
        return output
    }
}

/// Searches only what's already loaded: user/assistant text, system notes,
/// failed-turn messages, question cards, and tool call input/output. Never fetches older
/// history.
public enum TranscriptSearch {
    public static func matches(in items: [TranscriptItem], query: String) -> [TranscriptSearchMatch] {
        let needle = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !needle.isEmpty else { return [] }

        var results: [TranscriptSearchMatch] = []
        for item in items {
            switch item {
            case .user(let id, let text), .assistant(let id, let text), .system(let id, let text):
                if let excerpt = excerpt(in: text, matching: needle) {
                    results.append(TranscriptSearchMatch(id: id, itemID: id, groupID: nil, excerpt: excerpt))
                }
            case .failed(let id, let message):
                if let excerpt = excerpt(in: message, matching: needle) {
                    results.append(TranscriptSearchMatch(id: id, itemID: id, groupID: nil, excerpt: excerpt))
                }
            case .toolGroup(let groupID, let calls):
                for call in calls {
                    if let excerpt = excerpt(in: call.tool, matching: needle) {
                        results.append(TranscriptSearchMatch(id: "\(groupID)#\(call.id)#tool", itemID: groupID, groupID: groupID, callID: call.id, excerpt: excerpt))
                    }
                    for key in call.input.keys.sorted() {
                        guard let value = call.input[key], let excerpt = excerpt(in: value, matching: needle) else { continue }
                        results.append(TranscriptSearchMatch(id: "\(groupID)#\(call.id)#input#\(key)", itemID: groupID, groupID: groupID, callID: call.id, excerpt: excerpt))
                    }
                    if let output = call.output, let excerpt = excerpt(in: output, matching: needle) {
                        results.append(TranscriptSearchMatch(id: "\(groupID)#\(call.id)#output", itemID: groupID, groupID: groupID, callID: call.id, excerpt: excerpt))
                    }
                }
            case .questions(let id, let call, let questions):
                func add(_ text: String?, key: String, disclosure: String? = nil) {
                    guard let text, let excerpt = excerpt(in: text, matching: needle) else { return }
                    results.append(TranscriptSearchMatch(id: "\(id)#\(key)", itemID: id, groupID: disclosure, excerpt: excerpt))
                }
                for question in questions {
                    add(question.header, key: "\(question.id)#header")
                    add(question.prompt, key: "\(question.id)#prompt")
                    add(question.note, key: "\(question.id)#note")
                    for (index, answer) in question.answers.enumerated() {
                        add(answer, key: "\(question.id)#answer\(index)")
                        add(question.option(forAnswer: answer)?.description, key: "\(question.id)#answerDetail\(index)")
                    }
                    let disclosure = TranscriptQuestions.disclosureKey(rowID: id, question: question)
                    for (index, option) in question.otherOptions.enumerated() {
                        add(option.label, key: "\(question.id)#option\(index)", disclosure: disclosure)
                        add(option.description, key: "\(question.id)#optionDetail\(index)", disclosure: disclosure)
                    }
                }
                if questions.allSatisfy(\.answers.isEmpty) { add(call.output, key: "output") }
            case .image, .handoff, .resolved:
                continue
            }
        }
        return results
    }

    private static let contextRadius = 40

    private static func excerpt(in text: String, matching needle: String) -> String? {
        guard let range = text.range(of: needle, options: .caseInsensitive) else { return nil }
        let start = text.index(range.lowerBound, offsetBy: -contextRadius, limitedBy: text.startIndex) ?? text.startIndex
        let end = text.index(range.upperBound, offsetBy: contextRadius, limitedBy: text.endIndex) ?? text.endIndex
        var excerpt = String(text[start..<end]).trimmingCharacters(in: .whitespacesAndNewlines)
        if start != text.startIndex { excerpt = "…" + excerpt }
        if end != text.endIndex { excerpt += "…" }
        return excerpt
    }
}
