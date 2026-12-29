import SwiftUI
import os
import SessionKit
import DesignSystem
import GitKit
import TranscriptKit
import CompanionKit
import TranscriptUI

/// Read-only window onto a shared session's conversation (spec §7.3, Q20):
/// read without taking over. Nothing is created locally beyond the git
/// objects the listing already fetched.
struct SharedSessionViewer: View {
    static let sceneID = "shared-session-viewer"
    private static let log = Logger(subsystem: "com.niclassslua.flotilla", category: "SessionSharing")

    /// What the window is keyed by — enough to rebuild the listing from git.
    struct Target: Codable, Hashable {
        let repositoryPath: String
        let remoteRef: String
        let localRef: String
        let sha: String
        /// Set when the share was listed from an open project, which is what
        /// makes Take Over available here.
        let projectID: UUID?

        init(listing: SharedSessionImporter.Listing, projectID: UUID?) {
            repositoryPath = listing.repository.path
            remoteRef = listing.share.remoteRef
            localRef = listing.share.localRef
            sha = listing.share.sha
            self.projectID = projectID
        }

        var share: FetchedShare { FetchedShare(remoteRef: remoteRef, localRef: localRef, sha: sha) }
    }

    let target: Target
    @Bindable var store: AppStore

    init(target: Target, store: AppStore, initialQuery: String = "") {
        self.target = target
        self.store = store
        _query = State(initialValue: initialQuery)
        _isSearching = State(initialValue: !initialQuery.isEmpty)
    }

    @State private var hostWindow = HostWindow()
    @State private var listing: SharedSessionImporter.Listing?
    @State private var items: [TranscriptItem] = []
    @State private var error: String?
    @State private var query: String
    @State private var isSearching: Bool
    @State private var matchIndex = 0
    @State private var expandedQuestions: [String: Bool] = [:]
    @State private var isTakingOver = false

    private var project: Project? {
        target.projectID.flatMap { id in store.projects.first { $0.id == id } }
    }

    var body: some View {
        VStack(spacing: 0) {
            contextBar
            Divider()
            if isSearching {
                TranscriptSearchBar(
                    query: $query,
                    matchCount: matches.count,
                    currentIndex: matchIndex,
                    onNext: { step(1) },
                    onPrevious: { step(-1) },
                    onClose: { isSearching = false; query = "" }
                )
                Divider()
            }
            transcript
        }
        .frame(minWidth: 620, minHeight: 520)
        .background(FlotillaColors.canvas)
        .navigationTitle(listing?.manifest?.session.title ?? "Shared Session")
        .navigationSubtitle(listing?.manifest.map { "Shared by @\($0.sender.githubLogin)" } ?? "")
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                Button {
                    isSearching.toggle()
                } label: {
                    Label("Search", systemImage: "magnifyingglass")
                }
                .keyboardShortcut("f", modifiers: .command)
                .help("Search the conversation (⌘F)")
                if project != nil, listing?.canOpen == true {
                    Button {
                        isTakingOver = true
                    } label: {
                        Label("Take Over…", systemImage: "arrow.triangle.branch")
                            .labelStyle(.titleAndIcon)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(FlotillaColors.accent)
                    .help("Continue this session in a worktree of your own")
                    .accessibilityIdentifier("SharedViewer.TakeOver")
                }
            }
        }
        .task(id: target) { await load() }
        .background(HostWindowReader(box: hostWindow))
        // A take-over of this snapshot — from this window or the import list —
        // selects the new session; the viewer has done its job then.
        .onChange(of: store.selectedSessionID) { _, id in
            guard let id, store.sessions.first(where: { $0.id == id })?.sharedFrom?.snapshotSHA == target.sha else { return }
            Self.log.notice("take-over of \(target.sha, privacy: .public) selected \(id, privacy: .public); closing viewer")
            isTakingOver = false
            // `dismissWindow(id:value:)` is called here but leaves the window
            // open (traced on macOS 26), as did `dismiss()`; close it directly.
            hostWindow.window?.close()
        }
        .sheet(isPresented: $isTakingOver) {
            if let listing, let project {
                TakeOverSheet(listing: listing, project: project, store: store) { _ in
                    isTakingOver = false
                } onCancel: {
                    isTakingOver = false
                }
            }
        }
    }

    /// Who shared it, with which agent, and the code it carries — plus a
    /// clear "read-only" so nobody looks for a prompt field.
    @ViewBuilder
    private var contextBar: some View {
        HStack(spacing: FlotillaSpacing.medium) {
            if let manifest = listing?.manifest {
                ProviderLogo.fixedSize(for: manifest.session.agent, size: 16)
                HStack(spacing: 5) {
                    SharingAvatar(login: manifest.sender.githubLogin, size: 16)
                    Text("@\(manifest.sender.githubLogin)")
                        .foregroundStyle(FlotillaColors.textPrimary)
                    Text("· \(manifest.session.agent.displayName) · \(manifest.sharedAt.formatted(date: .abbreviated, time: .shortened))")
                        .foregroundStyle(FlotillaColors.textSecondary)
                }
                .font(FlotillaTypography.caption.weight(.medium))
                .lineLimit(1)
                .truncationMode(.tail)
                Divider().frame(height: 14)
                SharingCodeState(
                    branch: manifest.code.headBranch,
                    commit: manifest.code.headCommit,
                    hasUncommittedChanges: manifest.code.hasUncommittedChanges
                )
                .font(FlotillaTypography.caption)
                .foregroundStyle(FlotillaColors.textSecondary)
                .layoutPriority(1)
                Spacer(minLength: FlotillaSpacing.small)
                if manifest.transcript.slicedAtCompaction {
                    SharingChip(text: "since last compaction", symbol: "scissors")
                        .help("The agent compacted this conversation; the share starts at its summary.")
                }
                SharingChip(text: "Read-only", symbol: "eye")
                    .help("A copy of the conversation. Take Over to continue it.")
                    .accessibilityIdentifier("SharedViewer.ReadOnly")
            } else {
                Text(target.remoteRef)
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(FlotillaColors.textTertiary)
                Spacer()
            }
        }
        .padding(.horizontal, FlotillaSpacing.large)
        .frame(height: 38)
        .background(FlotillaColors.surface.opacity(0.6))
    }

    private var matches: [TranscriptSearchMatch] {
        guard isSearching else { return [] }
        return TranscriptSearch.matches(in: items, query: query)
    }

    private var currentMatch: TranscriptSearchMatch? {
        let matches = matches
        return matches.indices.contains(matchIndex) ? matches[matchIndex] : nil
    }

    private func highlight(for itemID: String, among matches: [TranscriptSearchMatch], current: TranscriptSearchMatch?) -> TranscriptHighlight? {
        // Only items that match, so the others keep their rendered views.
        guard matches.contains(where: { $0.itemID == itemID }) else { return nil }
        return TranscriptHighlight(query: query, isCurrent: current?.itemID == itemID)
    }

    /// To the item first, which brings it into the lazy list and expands a
    /// tool group; then to the call inside the group once it has laid out.
    private func scrollToCurrent(_ proxy: ScrollViewProxy) {
        guard let match = currentMatch else { return }
        withAnimation { proxy.scrollTo(match.itemID, anchor: .center) }
        guard let callID = match.callID else { return }
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(120))
            withAnimation { proxy.scrollTo(callID, anchor: .center) }
        }
    }

    private func step(_ delta: Int) {
        guard !matches.isEmpty else { return }
        matchIndex = (matchIndex + delta + matches.count) % matches.count
    }

    @ViewBuilder
    private var transcript: some View {
        if let error {
            VStack(spacing: FlotillaSpacing.small) {
                Image(systemName: "exclamationmark.bubble")
                    .font(.system(size: 28, weight: .light))
                    .foregroundStyle(FlotillaColors.textTertiary)
                Text("Couldn't open this share")
                    .font(FlotillaTypography.body.weight(.semibold))
                Text(error)
                    .font(FlotillaTypography.callout)
                    .foregroundStyle(FlotillaColors.textSecondary)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 420)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("SharedViewer.Error")
        } else if items.isEmpty {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollViewReader { proxy in
                ScrollView {
                    let matches = matches
                    let current = matches.indices.contains(matchIndex) ? matches[matchIndex] : nil
                    LazyVStack(alignment: .leading, spacing: 14) {
                        ForEach(items) { item in
                            row(item, matches: matches, current: current).id(item.id)
                        }
                    }
                    .padding(18)
                    .frame(maxWidth: 820)
                    .frame(maxWidth: .infinity)
                }
                .accessibilityIdentifier("SharedViewer.Transcript")
                .onChange(of: matchIndex) { _, _ in scrollToCurrent(proxy) }
                .onChange(of: query) { _, _ in
                    matchIndex = 0
                    scrollToCurrent(proxy)
                }
            }
        }
    }

    @ViewBuilder
    private func row(_ item: TranscriptItem, matches: [TranscriptSearchMatch], current: TranscriptSearchMatch?) -> some View {
        let highlight = highlight(for: item.id, among: matches, current: current)
        switch item {
        case let .user(_, text): UserMessageRow(text: text, highlight: highlight)
        case let .assistant(_, text): AssistantMessageRow(markdown: text, highlight: highlight)
        case let .toolGroup(id, calls):
            SharedToolGroupRow(
                calls: calls,
                highlight: highlight,
                matchCount: matches.filter { $0.groupID == id }.count,
                isRevealed: current?.groupID == id
            )
        case let .questions(id, call, questions):
            QuestionsRow(
                rowID: id,
                call: call,
                questions: questions,
                isWaiting: false,
                highlight: highlight,
                revealedKey: current?.groupID,
                expanded: $expandedQuestions
            )
        case let .system(_, text): SystemNoteRow(text: text, highlight: highlight)
        case let .image(_, _, base64, filename): SharedImageRow(base64: base64, filename: filename)
        case let .handoff(_, from, to): HandoffRow(from: from, to: to)
        case let .resolved(_, text, isPositive): ResolvedInteractionRow(text: text, isPositive: isPositive)
        case let .failed(_, message): TurnFailedRow(message: message, highlight: highlight)
        }
    }

    private func load() async {
        let repository = URL(fileURLWithPath: target.repositoryPath)
        let listing = await store.sharedSessionImporter.listing(for: target.share, in: repository)
        self.listing = listing
        do {
            let entries = try await store.sharedSessionImporter.transcript(of: listing)
            let events = entries.enumerated().compactMap { index, entry in
                TranscriptEvent.Content(entry).map { TranscriptEvent(id: String(index), content: $0) }
            }
            items = TranscriptLayout.items(from: events)
            if items.isEmpty { error = "This share has no conversation to show." }
        } catch {
            self.error = error.localizedDescription
        }
    }
}

/// Collapsed tool calls; expand to read what each did. The companion's
/// `ToolGroupRow` links into its own file and diff screens, which a shared,
/// read-only transcript has no use for.
struct SharedToolGroupRow: View {
    let calls: [ToolCall]
    var highlight: TranscriptHighlight?
    /// Search matches inside this group, shown while it's collapsed.
    var matchCount = 0
    /// The search is on a match in this group, so it has to be open.
    var isRevealed = false
    @State private var isExpanded: Bool

    init(calls: [ToolCall], isExpanded: Bool = false, highlight: TranscriptHighlight? = nil, matchCount: Int = 0, isRevealed: Bool = false) {
        self.calls = calls
        self.highlight = highlight
        self.matchCount = matchCount
        self.isRevealed = isRevealed
        _isExpanded = State(initialValue: isExpanded)
    }

    private var failures: Int { calls.filter(\.isError).count }

    var body: some View {
        VStack(alignment: .leading, spacing: FlotillaSpacing.small) {
            Button {
                withAnimation(.snappy) { isExpanded.toggle() }
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: "chevron.right")
                        .font(.system(size: 9, weight: .bold))
                        .rotationEffect(.degrees(isExpanded ? 90 : 0))
                        .frame(width: 10)
                    Image(systemName: calls.count == 1 ? calls[0].systemImage : "wrench.and.screwdriver")
                        .frame(width: 16)
                    Text(calls.count == 1 ? SharedToolText.display(calls[0].summary) : "Ran \(calls.count) tools")
                        .lineLimit(1)
                        .truncationMode(.middle)
                    if calls.count > 1 {
                        Text(toolNames)
                            .foregroundStyle(FlotillaColors.textTertiary)
                            .lineLimit(1)
                    }
                    if matchCount > 0, !isExpanded {
                        SharingChip(text: matchCount == 1 ? "1 match" : "\(matchCount) matches", symbol: "magnifyingglass", tint: FlotillaColors.warning)
                    }
                    if failures > 0 {
                        Text(calls.count == 1 ? "failed" : "\(failures) failed")
                            .font(FlotillaTypography.caption2.weight(.semibold))
                            .foregroundStyle(FlotillaColors.danger)
                            .padding(.horizontal, 5)
                            .padding(.vertical, 1)
                            .background(FlotillaColors.dangerSurface, in: Capsule())
                    }
                    Spacer(minLength: 0)
                }
                .font(FlotillaTypography.callout)
                .foregroundStyle(FlotillaColors.textSecondary)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(accessibilityTitle)
            .accessibilityValue(isExpanded ? "Expanded" : "Collapsed")

            if isExpanded {
                VStack(alignment: .leading, spacing: FlotillaSpacing.small) {
                    ForEach(calls) { call in
                        SharedToolCallCard(call: call, highlight: highlight).id(call.id)
                    }
                }
                .padding(.leading, 16)
                .transition(.opacity)
            }
        }
        .onChange(of: isRevealed, initial: true) { _, revealed in
            if revealed { isExpanded = true }
        }
    }

    private var accessibilityTitle: String {
        let base = calls.count == 1 ? SharedToolText.display(calls[0].summary) : "Ran \(calls.count) tools: \(toolNames)"
        return failures > 0 ? "\(base), \(failures) failed" : base
    }

    /// `Read, Edit, Write` — distinct names, in order.
    private var toolNames: String {
        var seen: [String] = []
        for call in calls where !seen.contains(call.displayName) { seen.append(call.displayName) }
        return seen.joined(separator: ", ")
    }
}

/// One tool call: its subject, then a diff, a command, or its inputs, then
/// its output.
private struct SharedToolCallCard: View {
    let call: ToolCall
    var highlight: TranscriptHighlight?

    private func marked(_ text: String) -> AttributedString {
        highlight?.attributed(text) ?? AttributedString(text)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) {
                Image(systemName: call.isError ? "xmark.circle.fill" : call.systemImage)
                    .foregroundStyle(call.isError ? FlotillaColors.danger : FlotillaColors.textSecondary)
                    .frame(width: 16)
                Text(marked(call.displayName))
                    .font(FlotillaTypography.caption.weight(.semibold))
                    .foregroundStyle(FlotillaColors.textPrimary)
                if let path = call.filePath {
                    Text(marked(SharedToolText.display(path)))
                        .font(.system(size: 11.5, design: .monospaced))
                        .foregroundStyle(FlotillaColors.textSecondary)
                        .lineLimit(1)
                        .truncationMode(.head)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, FlotillaSpacing.medium)
            .padding(.vertical, FlotillaSpacing.small)

            Divider()

            VStack(alignment: .leading, spacing: 0) {
                inputBody
                if let output = call.output, !output.isEmpty, showsOutput {
                    Divider()
                    codeText(output, color: call.isError ? FlotillaColors.danger : FlotillaColors.textSecondary)
                }
            }
        }
        .background(FlotillaColors.surface, in: RoundedRectangle(cornerRadius: FlotillaRadius.control, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: FlotillaRadius.control, style: .continuous)
                .strokeBorder(call.isError ? FlotillaColors.danger.opacity(0.4) : FlotillaColors.separator, lineWidth: FlotillaBorderWidth.hairline)
        }
        .clipShape(RoundedRectangle(cornerRadius: FlotillaRadius.control, style: .continuous))
    }

    @ViewBuilder
    private var inputBody: some View {
        if let old = call.input["old_string"], let new = call.input["new_string"] {
            diff(removed: old, added: new)
        } else if let content = call.input["content"], call.isEdit {
            diff(removed: nil, added: content)
        } else if let patch = call.input["input"] ?? call.input["patch"], call.tool == "apply_patch" {
            patchText(patch)
        } else if let command = call.input["command"] ?? call.input["cmd"] {
            codeText("$ " + SharedToolText.display(command), color: FlotillaColors.textPrimary)
        } else {
            let rest = call.input.filter { !["file_path", "path"].contains($0.key) }
            if !rest.isEmpty {
                codeText(rest.sorted { $0.key < $1.key }.map { "\($0.key): \($0.value)" }.joined(separator: "\n"), color: FlotillaColors.textSecondary)
            }
        }
    }

    /// An edit's own result ("updated successfully") repeats the diff.
    private var showsOutput: Bool {
        !(call.isEdit && !call.isError) || (call.output.map { highlight?.matches($0) == true } ?? false)
    }

    private func diff(removed: String?, added: String) -> some View {
        let hunk = SharedToolText.hunk(
            removed: removed.map { SharedToolText.display($0) } ?? "",
            added: SharedToolText.clipped(SharedToolText.display(added))
        )
        return VStack(alignment: .leading, spacing: 0) {
            diffLines(hunk.before, sign: " ", color: FlotillaColors.textTertiary, surface: .clear)
            diffLines(hunk.removed, sign: "−", color: FlotillaColors.diffRemoved, surface: FlotillaColors.diffRemovedSurface)
            diffLines(hunk.added, sign: "+", color: FlotillaColors.diffAdded, surface: FlotillaColors.diffAddedSurface)
            diffLines(hunk.after, sign: " ", color: FlotillaColors.textTertiary, surface: .clear)
        }
        .padding(.vertical, FlotillaSpacing.xSmall)
    }

    private func diffLines(_ lines: [String], sign: String, color: Color, surface: Color) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                HStack(alignment: .top, spacing: FlotillaSpacing.small) {
                    Text(sign).foregroundStyle(color).frame(width: 10)
                    Text(marked(line.isEmpty ? " " : line))
                        .foregroundStyle(sign == " " ? FlotillaColors.textSecondary : FlotillaColors.textPrimary)
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, FlotillaSpacing.medium)
                .background(surface)
            }
        }
        .font(.system(size: 11.5, design: .monospaced))
        .textSelection(.enabled)
    }

    private func patchText(_ patch: String) -> some View {
        let lines = SharedToolText.clipped(SharedToolText.display(patch)).components(separatedBy: "\n")
        return VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                let (color, surface): (Color, Color) = line.hasPrefix("+") && !line.hasPrefix("+++")
                    ? (FlotillaColors.textPrimary, FlotillaColors.diffAddedSurface)
                    : line.hasPrefix("-") && !line.hasPrefix("---")
                        ? (FlotillaColors.textPrimary, FlotillaColors.diffRemovedSurface)
                        : (FlotillaColors.textSecondary, .clear)
                Text(marked(line.isEmpty ? " " : line))
                    .foregroundStyle(color)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, FlotillaSpacing.medium)
                    .background(surface)
            }
        }
        .font(.system(size: 11.5, design: .monospaced))
        .textSelection(.enabled)
        .padding(.vertical, FlotillaSpacing.xSmall)
    }

    private func codeText(_ text: String, color: Color) -> some View {
        Text(marked(SharedToolText.clipped(SharedToolText.display(text))))
            .font(.system(size: 11.5, design: .monospaced))
            .foregroundStyle(color)
            .textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, FlotillaSpacing.medium)
            .padding(.vertical, FlotillaSpacing.small)
    }
}

/// Display-only text tidying for shared tool calls.
enum SharedToolText {
    /// `<worktree>/Sources/A.swift` reads as the repo-relative path it is.
    static func display(_ text: String) -> String {
        text.replacingOccurrences(of: SharePackage.worktreeToken + "/", with: "")
    }

    /// An edit as context, removed and added lines: the lines the old and
    /// new text share at the start and end are context, not changes.
    static func hunk(removed: String, added: String) -> (before: [String], removed: [String], added: [String], after: [String]) {
        var old = removed.isEmpty ? [] : removed.components(separatedBy: "\n")
        var new = added.components(separatedBy: "\n")
        var before: [String] = []
        while let first = old.first, first == new.first {
            before.append(first)
            old.removeFirst()
            new.removeFirst()
        }
        var after: [String] = []
        while let last = old.last, last == new.last {
            after.insert(last, at: 0)
            old.removeLast()
            new.removeLast()
        }
        return (before, old, new, after)
    }

    static func clipped(_ text: String, limit: Int = 4_000) -> String {
        text.count > limit ? String(text.prefix(limit)) + "\n…" : text
    }
}

private struct SharedImageRow: View {
    let base64: String
    let filename: String?

    var body: some View {
        if let data = Data(base64Encoded: base64), let image = NSImage(data: data) {
            Image(nsImage: image)
                .resizable()
                .scaledToFit()
                .frame(maxWidth: 360, maxHeight: 260, alignment: .leading)
                .clipShape(RoundedRectangle(cornerRadius: FlotillaRadius.card, style: .continuous))
                .help(filename ?? "Image")
        } else {
            Label("Image couldn't be shown", systemImage: "photo.badge.exclamationmark")
                .font(.footnote)
                .foregroundStyle(FlotillaColors.textTertiary)
        }
    }
}


/// The `NSWindow` hosting a view, recorded once the view is in a window.
@MainActor
final class HostWindow {
    weak var window: NSWindow?
}

private struct HostWindowReader: NSViewRepresentable {
    let box: HostWindow

    func makeNSView(context: Context) -> ReaderView {
        let view = ReaderView()
        view.box = box
        return view
    }

    func updateNSView(_ nsView: ReaderView, context: Context) {}

    final class ReaderView: NSView {
        var box: HostWindow?
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            box?.window = window
        }
    }
}
