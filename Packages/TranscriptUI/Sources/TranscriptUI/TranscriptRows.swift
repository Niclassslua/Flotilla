import SwiftUI
#if canImport(UIKit)
import UIKit
public typealias PlatformImage = UIImage
#elseif canImport(AppKit)
import AppKit
public typealias PlatformImage = NSImage
#endif
extension Image {
    public init(platformImage: PlatformImage) {
        #if canImport(UIKit)
        self.init(uiImage: platformImage)
        #elseif canImport(AppKit)
        self.init(nsImage: platformImage)
        #endif
    }
}
import ImageIO
import SessionKit
import DesignSystem
import Textual

public struct UserMessageRow: View, @preconcurrency Equatable {
    let text: String
    var isQueued = false
    var highlight: TranscriptHighlight?

    public init(text: String, isQueued: Bool = false, highlight: TranscriptHighlight? = nil) {
        self.text = text
        self.isQueued = isQueued
        self.highlight = highlight
    }

    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.text == rhs.text && lhs.isQueued == rhs.isQueued && lhs.highlight == rhs.highlight
    }

    public var body: some View {
        HStack {
            Spacer(minLength: 48)
            VStack(alignment: .trailing, spacing: 4) {
                Text(highlight?.attributed(text) ?? AttributedString(text))
                    .font(.body)
                    .foregroundStyle(isQueued ? FlotillaColors.textSecondary : FlotillaColors.textPrimary)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    .background(
                        RoundedRectangle(cornerRadius: 16, style: .continuous)
                            .fill(bubbleFill)
                    )
                    .overlay {
                        if isQueued {
                            RoundedRectangle(cornerRadius: 16, style: .continuous)
                                .strokeBorder(FlotillaColors.separatorStrong, style: StrokeStyle(lineWidth: 1, dash: [4, 3]))
                        }
                    }
                if isQueued {
                    Label("Queued", systemImage: "clock")
                        .font(.caption2.weight(.medium))
                        .foregroundStyle(FlotillaColors.textTertiary)
                }
            }
        }
        .accessibilityElement(children: .combine)
    }

    private var bubbleFill: Color {
        guard !isQueued else { return .clear }
        return FlotillaColors.accent.opacity(0.14)
    }
}

public struct AssistantMessageRow: View, @preconcurrency Equatable {
    let markdown: String
    var highlight: TranscriptHighlight?

    public init(markdown: String, highlight: TranscriptHighlight? = nil) {
        self.markdown = markdown
        self.highlight = highlight
    }

    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.markdown == rhs.markdown && lhs.highlight == rhs.highlight
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(Array(MarkdownCodeFence.segments(in: markdown).enumerated()), id: \.offset) { _, segment in
                switch segment {
                case .prose(let text):
                    structuredText(text)
                case .code(let language, let code):
                    CodeBlockView(language: language, code: code, highlight: highlight.flatMap { $0.matches(code) ? $0 : nil })
                }
            }
        }
        .font(.body)
        .foregroundStyle(FlotillaColors.textPrimary)
        .tint(FlotillaColors.statusReady)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private func structuredText(_ text: String) -> some View {
        if let highlight, highlight.matches(text) {
            // StructuredText only re-parses when its markup changes, so a
            // new highlight needs a new view. Limited to segments that match:
            // a rebuilt view is briefly empty, which would shift the list.
            StructuredText(text, parser: HighlightingMarkdownParser(highlight: highlight))
                .textual.structuredTextStyle(.gitHub)
                .textual.textSelection(.enabled)
                .id(highlight)
        } else {
            StructuredText(markdown: text)
                .textual.structuredTextStyle(.gitHub)
                .textual.textSelection(.enabled)
        }
    }
}

private struct HighlightingMarkdownParser: MarkupParser {
    let highlight: TranscriptHighlight

    func attributedString(for input: String) throws -> AttributedString {
        highlight.applied(to: try AttributedStringMarkdownParser.markdown().attributedString(for: input))
    }
}

/// Splits a message's markdown into prose and fenced code segments, so code
/// segments can get a header the default `.gitHub`
/// code block style doesn't offer — `StructuredText`'s per-block style
/// customization hooks (`.textual.codeBlockStyle(_:)`) didn't take effect in
/// this app despite matching the documented usage, so this sidesteps that
/// API rather than depend on it.
public enum MarkdownCodeFence {
    public enum Segment {
        case prose(String)
        case code(language: String?, code: String)
    }

    public static func segments(in markdown: String) -> [Segment] {
        var result: [Segment] = []
        var prose: [Substring] = []
        var lines = markdown.split(separator: "\n", omittingEmptySubsequences: false)[...]

        func flushProse() {
            let text = prose.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
            if !text.isEmpty { result.append(.prose(text)) }
            prose = []
        }

        while let line = lines.first {
            lines = lines.dropFirst()
            if let fenceStart = line.range(of: "```"), line[..<fenceStart.lowerBound].allSatisfy(\.isWhitespace) {
                flushProse()
                let language = line[fenceStart.upperBound...].trimmingCharacters(in: .whitespaces)
                var code: [Substring] = []
                while let codeLine = lines.first {
                    lines = lines.dropFirst()
                    if codeLine.trimmingCharacters(in: .whitespaces) == "```" { break }
                    code.append(codeLine)
                }
                result.append(.code(language: language.isEmpty ? nil : language, code: code.joined(separator: "\n")))
            } else {
                prose.append(line)
            }
        }
        flushProse()
        return result
    }
}

/// A language badge and Copy button above the code.
/// Reuses `.gitHub`'s code block rendering (syntax highlighting included)
/// for the code itself, nested one level down — see `MarkdownCodeFence`.
private struct CodeBlockView: View {
    let language: String?
    let code: String
    var highlight: TranscriptHighlight?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text((language ?? "code").uppercased())
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(FlotillaColors.textTertiary)
                Spacer()
                Button {
                    #if canImport(UIKit)
                    UIPasteboard.general.string = code
                    #elseif canImport(AppKit)
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(code, forType: .string)
                    #endif
                } label: {
                    Label("Copy", systemImage: "doc.on.doc")
                        .font(.caption2.weight(.medium))
                        .labelStyle(.iconOnly)
                }
                .buttonStyle(.plain)
                .foregroundStyle(FlotillaColors.textTertiary)
                .accessibilityLabel("Copy code")
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)

            if let highlight {
                // The syntax highlighter owns a code block's colors, so a
                // block with a match shows plain while the search is open.
                Text(highlight.attributed(code))
                    .font(.system(.callout, design: .monospaced))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 10)
            } else {
                StructuredText(markdown: "```\(language ?? "")\n\(code)\n```")
                    .textual.structuredTextStyle(.gitHub)
            }
        }
        .background(FlotillaColors.surfaceElevated)
        .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
    }
}

/// The questions an agent asked and what was chosen, always visible instead
/// of being folded into a tool group.
public struct QuestionsRow: View {
    let rowID: String
    let call: ToolCall
    let questions: [TranscriptQuestion]
    let isWaiting: Bool
    var highlight: TranscriptHighlight?
    /// A question whose options search needs open; the user can still fold it.
    var revealedKey: String?
    @Binding var expanded: [String: Bool]

    public init(
        rowID: String,
        call: ToolCall,
        questions: [TranscriptQuestion],
        isWaiting: Bool,
        highlight: TranscriptHighlight? = nil,
        revealedKey: String? = nil,
        expanded: Binding<[String: Bool]>
    ) {
        self.rowID = rowID
        self.call = call
        self.questions = questions
        self.isWaiting = isWaiting
        self.highlight = highlight
        self.revealedKey = revealedKey
        _expanded = expanded
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Label(questions.count == 1 ? "Question" : "Questions", systemImage: "questionmark.bubble")
                .font(.footnote.weight(.medium))
                .foregroundStyle(FlotillaColors.textSecondary)
            ForEach(questions) { question in
                block(for: question)
            }
            // A rejection, or a result whose format we couldn't read.
            if questions.allSatisfy(\.answers.isEmpty), let output = call.output, !output.isEmpty {
                styled(output)
                    .font(.caption)
                    .foregroundStyle(FlotillaColors.textTertiary)
                    .lineLimit(4)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .background(FlotillaColors.surfaceElevated, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .strokeBorder(FlotillaColors.separator, lineWidth: 1)
        }
    }

    private func block(for question: TranscriptQuestion) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            if let header = question.header {
                styled(header.uppercased())
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(FlotillaColors.textTertiary)
            }
            styled(question.prompt)
                .font(.footnote)
                .foregroundStyle(FlotillaColors.textSecondary)
            if question.answers.isEmpty {
                Text(unansweredText)
                    .font(.footnote.weight(.medium))
                    .foregroundStyle(FlotillaColors.textTertiary)
                options(question.options)
            } else {
                ForEach(question.answers, id: \.self) { answer($0, in: question) }
                if let note = question.note {
                    styled(note)
                        .font(.footnote)
                        .foregroundStyle(FlotillaColors.textSecondary)
                }
                otherOptions(of: question)
            }
        }
    }

    private var unansweredText: String {
        if isWaiting { return "Waiting for an answer" }
        return call.output == nil ? "No answer recorded" : "Not answered"
    }

    private func answer(_ text: String, in question: TranscriptQuestion) -> some View {
        let option = question.option(forAnswer: text)
        return HStack(alignment: .firstTextBaseline, spacing: 6) {
            Image(systemName: "checkmark")
                .font(.caption.weight(.semibold))
                .foregroundStyle(FlotillaColors.success)
                .accessibilityLabel("Chosen")
            VStack(alignment: .leading, spacing: 2) {
                optionTitle(text, isRecommended: option?.isRecommended ?? false)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(FlotillaColors.textPrimary)
                if let description = option?.description {
                    styled(description)
                        .font(.caption)
                        .foregroundStyle(FlotillaColors.textSecondary)
                }
            }
        }
    }

    @ViewBuilder
    private func otherOptions(of question: TranscriptQuestion) -> some View {
        let others = question.otherOptions
        if !others.isEmpty {
            let key = TranscriptQuestions.disclosureKey(rowID: rowID, question: question)
            let isExpanded = expanded[key] ?? (key == revealedKey)
            Button {
                withAnimation(.snappy) { expanded[key] = !isExpanded }
            } label: {
                HStack(spacing: 4) {
                    Image(systemName: "chevron.right")
                        .rotationEffect(.degrees(isExpanded ? 90 : 0))
                    Text(others.count == 1 ? "1 other option" : "\(others.count) other options")
                }
                .font(.caption.weight(.medium))
                .foregroundStyle(FlotillaColors.textTertiary)
                .contentShape(Rectangle())
                .padding(.vertical, 2)
            }
            .buttonStyle(.plain)
            if isExpanded { options(others) }
        }
    }

    private func options(_ options: [TranscriptQuestion.Option]) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(options, id: \.label) { option in
                VStack(alignment: .leading, spacing: 2) {
                    optionTitle(option.label, isRecommended: option.isRecommended)
                        .font(.footnote)
                        .foregroundStyle(FlotillaColors.textSecondary)
                    if let description = option.description {
                        styled(description)
                            .font(.caption)
                            .foregroundStyle(FlotillaColors.textTertiary)
                    }
                }
            }
        }
        .padding(.leading, 12)
        .padding(.top, 2)
    }

    private func styled(_ text: String) -> Text {
        Text(highlight?.attributed(text) ?? AttributedString(text))
    }

    private func optionTitle(_ text: String, isRecommended: Bool) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            styled(text)
            if isRecommended {
                Text("Recommended")
                    .font(.caption2.weight(.medium))
                    .foregroundStyle(FlotillaColors.textTertiary)
            }
        }
    }
}

public struct ResolvedInteractionRow: View, @preconcurrency Equatable {
    let text: String
    let isPositive: Bool

    public init(text: String, isPositive: Bool) {
        self.text = text
        self.isPositive = isPositive
    }

    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.text == rhs.text && lhs.isPositive == rhs.isPositive
    }

    public var body: some View {
        Label {
            Text(text).lineLimit(2)
        } icon: {
            Image(systemName: isPositive ? "checkmark.shield" : "xmark.shield")
                .foregroundStyle(isPositive ? FlotillaColors.success : FlotillaColors.textTertiary)
        }
        .font(.footnote)
        .foregroundStyle(FlotillaColors.textSecondary)
    }
}

public struct TurnFailedRow: View, @preconcurrency Equatable {
    let message: String
    var highlight: TranscriptHighlight?

    public init(message: String, highlight: TranscriptHighlight? = nil) {
        self.message = message
        self.highlight = highlight
    }

    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.message == rhs.message && lhs.highlight == rhs.highlight
    }

    public var body: some View {
        Label {
            Text(highlight?.attributed(message) ?? AttributedString(message))
        } icon: {
            Image(systemName: "exclamationmark.triangle.fill")
        }
            .font(.footnote.weight(.medium))
            .foregroundStyle(FlotillaColors.danger)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(10)
            .background(FlotillaColors.dangerSurface, in: RoundedRectangle(cornerRadius: FlotillaRadius.card, style: .continuous))
    }
}

public struct SystemNoteRow: View, @preconcurrency Equatable {
    let text: String
    var highlight: TranscriptHighlight?

    public init(text: String, highlight: TranscriptHighlight? = nil) {
        self.text = text
        self.highlight = highlight
    }

    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.text == rhs.text && lhs.highlight == rhs.highlight
    }

    public var body: some View {
        Text(highlight?.attributed(text) ?? AttributedString(text))
            .font(.caption)
            .foregroundStyle(FlotillaColors.textTertiary)
            .frame(maxWidth: .infinity)
    }
}

public struct HandoffRow: View, @preconcurrency Equatable {
    let from: AgentKind
    let to: AgentKind

    public init(from: AgentKind, to: AgentKind) {
        self.from = from
        self.to = to
    }

    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.from == rhs.from && lhs.to == rhs.to
    }

    public var body: some View {
        HStack(spacing: 6) {
            ProviderLogo(agent: from).frame(width: 14, height: 14)
            Image(systemName: "arrow.right").font(.caption2)
            ProviderLogo(agent: to).frame(width: 14, height: 14)
            Text("Handed off to \(to.displayName)")
        }
        .font(.caption)
        .foregroundStyle(FlotillaColors.textTertiary)
        .frame(maxWidth: .infinity)
        .padding(.vertical, 4)
        .accessibilityElement(children: .combine)
    }
}
