import SwiftUI
import AppKit
import SessionKit
import DesignSystem
import GitKit
import TranscriptKit

/// Share Session… / Update Share…: shows what will leave the Mac — the
/// conversation, the code state, masked secrets, and who can read it —
/// before anything is pushed. Spec §6.2.
struct ShareSessionSheet: View {
    let sessionID: UUID
    @Bindable var store: AppStore
    let onDismiss: () -> Void

    init(sessionID: UUID, store: AppStore, onDismiss: @escaping () -> Void, startsReviewing: Bool = false) {
        self.sessionID = sessionID
        self.store = store
        self.onDismiss = onDismiss
        _isReviewing = State(initialValue: startsReviewing)
    }

    private enum Phase {
        case preparing
        case ready(SessionShareService.Draft)
        case publishing(SessionShareService.Draft)
        case failed(String)
        case done(SessionShareService.Draft, linked: Int?, warning: String?)
    }

    @State private var phase: Phase = .preparing
    /// The pull request to link; `nil` is "Don't link".
    @State private var linkedPullRequest: Int?
    @State private var isReviewing = false
    @State private var showsDetails = false
    @State private var copiedRef = false
    /// Fixed when the sheet opens: publishing sets `session.share`, and the
    /// title must not flip to "Update share" on the success screen.
    @State private var wasSharedWhenOpened: Bool?

    var body: some View {
        VStack(alignment: .leading, spacing: FlotillaSpacing.xLarge) {
            header
            content
            Divider()
            footer
        }
        .padding(FlotillaSpacing.xLarge)
        .frame(width: 580)
        .animation(.snappy(duration: 0.22), value: phaseKey)
        .animation(.snappy(duration: 0.22), value: isReviewing)
        .animation(.snappy(duration: 0.22), value: showsDetails)
        .task { await prepare() }
    }

    private var session: Session? { store.sessions.first { $0.id == sessionID } }
    private var isUpdate: Bool { wasSharedWhenOpened ?? (session?.share != nil) }

    // MARK: Header

    @ViewBuilder
    private var header: some View {
        switch phase {
        case let .done(draft, _, _):
            SharingSheetHeader(
                symbol: "checkmark",
                tint: FlotillaColors.success,
                title: isUpdate ? "Share updated" : "Session shared",
                subject: session?.title,
                detail: "Teammates with access to \(draft.repository) can open it from Import Shared Session… and read it or take it over."
            )
        case .failed:
            SharingSheetHeader(
                symbol: "exclamationmark.triangle",
                tint: FlotillaColors.danger,
                title: isUpdate ? "Couldn't update the share" : "Couldn't share",
                subject: session?.title
            )
        default:
            SharingSheetHeader(
                symbol: isUpdate ? "arrow.triangle.2.circlepath" : "square.and.arrow.up",
                title: isUpdate ? "Update share" : "Share session",
                subject: session?.title,
                detail: isUpdate
                    ? "Replaces the shared copy with the conversation and code as they are now."
                    : "Publishes a copy of the conversation and the code it changed to the repository, so a teammate can read it or carry on."
            )
        }
    }

    // MARK: Content

    @ViewBuilder
    private var content: some View {
        switch phase {
        case .preparing:
            HStack(spacing: FlotillaSpacing.medium) {
                ProgressView().controlSize(.small)
                Text("Reading the conversation and checking for secrets…")
                    .font(FlotillaTypography.callout)
                    .foregroundStyle(FlotillaColors.textSecondary)
            }
            .frame(maxWidth: .infinity, minHeight: 160)
        case let .ready(draft), let .publishing(draft):
            details(draft)
                .disabled(isPublishing)
        case let .failed(message):
            FlotillaBanner(message, style: .error)
                .accessibilityIdentifier("ShareSheet.Error")
        case let .done(draft, linked, warning):
            doneContent(draft, linked: linked, warning: warning)
                .accessibilityIdentifier("ShareSheet.Done")
        }
    }

    private func details(_ draft: SessionShareService.Draft) -> some View {
        VStack(alignment: .leading, spacing: FlotillaSpacing.large) {
            VStack(alignment: .leading, spacing: FlotillaSpacing.small) {
                SharingSectionLabel("What’s included")
                SharingCard {
                    conversationRow(draft)
                    Divider().padding(.leading, 42)
                    SharingFactRow("Code", icon: { GitBranchIcon(size: 13) }) {
                        SharingCodeState(
                            branch: draft.headBranch,
                            uncommittedFiles: draft.uncommittedFileCount,
                            hasUncommittedChanges: draft.uncommittedFileCount > 0,
                            showsBranchIcon: false
                        )
                    }
                    Divider().padding(.leading, 42)
                    secretsRow(draft)
                    if isReviewing {
                        secretsReview(draft)
                            .transition(.opacity.combined(with: .move(edge: .top)))
                    }
                }
            }

            VStack(alignment: .leading, spacing: FlotillaSpacing.small) {
                SharingSectionLabel("Who can see it")
                SharingCard {
                    SharingFactRow("Repository", icon: { Image(systemName: visibilitySymbol(draft.visibility)) }) {
                        Text(draft.repository)
                    } accessory: {
                        SharingChip(text: visibilityText(draft.visibility), tint: draft.visibility == .public ? FlotillaColors.warning : FlotillaColors.textSecondary)
                    }
                    if draft.pullRequest != nil || !draft.pullRequestChoices.isEmpty {
                        Divider().padding(.leading, 42)
                        pullRequestRow(draft)
                    }
                }
            }

            if draft.visibility == .public {
                FlotillaBanner("This repository is public: anyone can read this session, including its code.", style: .warning)
            }
            ForEach(draft.warnings, id: \.self) { warning in
                FlotillaBanner(warning, style: .warning)
            }
        }
    }

    private func pullRequestRow(_ draft: SessionShareService.Draft) -> some View {
        SharingFactRow("Pull request", icon: { Image(systemName: "text.bubble") }) {
            Picker("Pull request", selection: $linkedPullRequest) {
                Text("Don’t link").tag(Int?.none)
                Divider()
                // A closed or merged PR already linked isn't in the open list.
                if let current = draft.pullRequest, !draft.pullRequestChoices.contains(where: { $0.number == current }) {
                    Text("#\(current)").tag(Int?.some(current))
                }
                ForEach(draft.pullRequestChoices) { choice in
                    Text(pullRequestLabel(choice, branch: draft.headBranch)).tag(Int?.some(choice.number))
                }
            }
            .labelsHidden()
            .pickerStyle(.menu)
            .frame(maxWidth: 400, alignment: .leading)
            .accessibilityIdentifier("ShareSheet.PullRequest")
        }
        .help("Adds one comment with the share's name to this pull request, edited in place when you update the share.")
    }

    private func pullRequestLabel(_ choice: GhPullRequestSummary, branch: String) -> String {
        "#\(choice.number) \(choice.title)" + (choice.headRefName == branch ? " (this branch)" : "")
    }

    private func conversationRow(_ draft: SessionShareService.Draft) -> some View {
        SharingFactRow("Conversation", icon: { ProviderLogo(agent: draft.session.agent) }) {
            Text("\(plural(draft.userTurns, "prompt")) · \(plural(draft.entries.count, "entry", "entries"))")
        } accessory: {
            if draft.slicedAtCompaction {
                SharingChip(text: "since last compaction", symbol: "scissors")
                    .help("The agent compacted this conversation; the share starts at its summary, as the agent itself would.")
            }
        }
    }

    private func secretsRow(_ draft: SessionShareService.Draft) -> some View {
        SharingFactRow("Secrets", icon: {
            Image(systemName: draft.hits.isEmpty ? "checkmark.shield" : "lock.shield.fill")
                .foregroundStyle(FlotillaColors.success)
        }) {
            Text(draft.hits.isEmpty ? "None found" : "\(plural(draft.hits.count, "value")) masked before sharing")
        } accessory: {
            if !draft.hits.isEmpty {
                Button {
                    isReviewing.toggle()
                } label: {
                    HStack(spacing: 3) {
                        Text(isReviewing ? "Hide" : "Review")
                        Image(systemName: "chevron.down")
                            .font(.system(size: 9, weight: .semibold))
                            .rotationEffect(.degrees(isReviewing ? 180 : 0))
                    }
                }
                .buttonStyle(.borderless)
                .foregroundStyle(FlotillaColors.accent)
                .accessibilityIdentifier("ShareSheet.ReviewSecrets")
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ShareSheet.Secrets")
    }

    private func secretsReview(_ draft: SessionShareService.Draft) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: FlotillaSpacing.small) {
                ForEach(draft.hits) { hit in
                    VStack(alignment: .leading, spacing: FlotillaSpacing.xSmall) {
                        SharingChip(text: SecretRuleName.display(hit.rule), symbol: "key.fill", tint: FlotillaColors.success)
                        RedactedSnippet(text: hit.context)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(FlotillaSpacing.small)
                    .background(FlotillaColors.canvas.opacity(0.6), in: RoundedRectangle(cornerRadius: FlotillaRadius.control, style: .continuous))
                }
            }
            .padding(.horizontal, FlotillaSpacing.medium)
            .padding(.bottom, FlotillaSpacing.medium)
        }
        .frame(maxHeight: 180)
        .fixedSize(horizontal: false, vertical: true)
        .accessibilityIdentifier("ShareSheet.SecretsReview")
    }

    private func doneContent(_ draft: SessionShareService.Draft, linked: Int?, warning: String?) -> some View {
        VStack(alignment: .leading, spacing: FlotillaSpacing.large) {
            SharingCard {
                SharingFactRow("Repository", icon: { Image(systemName: visibilitySymbol(draft.visibility)) }) {
                    Text(draft.repository)
                }
                if let pullRequest = linked, warning == nil {
                    Divider().padding(.leading, 42)
                    SharingFactRow("Pull request", icon: { Image(systemName: "text.bubble") }) {
                        Text("Linked on PR #\(pullRequest)")
                    } accessory: {
                        Image(systemName: "checkmark.circle.fill").foregroundStyle(FlotillaColors.success)
                    }
                }
                Divider().padding(.leading, 42)
                SharingFactRow("Share name", icon: { Image(systemName: "number") }) {
                    Text(draft.refName)
                        .font(.system(size: 11.5, design: .monospaced))
                        .truncationMode(.middle)
                        .textSelection(.enabled)
                        .help(draft.refName)
                        .accessibilityIdentifier("ShareSheet.Ref")
                } accessory: {
                    copyRefButton(draft.refName)
                }
                if let project {
                    Divider().padding(.leading, 42)
                    SharingFactRow("Collaborate", icon: { Image(systemName: "person.2") }) {
                        Text("Offer to share when a PR opens here")
                    } accessory: {
                        Toggle("Offer to share when a pull request opens in \(project.name)", isOn: Binding(
                            get: { project.isCollaborative },
                            set: { store.setProjectCollaborative(id: project.id, $0) }
                        ))
                        .toggleStyle(.switch)
                        .controlSize(.small)
                        .tint(FlotillaColors.accent)
                        .labelsHidden()
                        .accessibilityIdentifier("ShareSheet.Collaborative")
                    }
                }
            }
            if let warning {
                FlotillaBanner(warning, style: .warning)
            }
        }
    }

    private func copyRefButton(_ ref: String) -> some View {
        Button {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(ref, forType: .string)
            copiedRef = true
            Task {
                try? await Task.sleep(for: .seconds(1.5))
                copiedRef = false
            }
        } label: {
            Label(copiedRef ? "Copied" : "Copy", systemImage: copiedRef ? "checkmark" : "doc.on.doc")
                .labelStyle(.titleAndIcon)
                .contentTransition(.symbolEffect(.replace))
        }
        .buttonStyle(.borderless)
        .controlSize(.small)
        .accessibilityIdentifier("ShareSheet.CopyRef")
    }

    // MARK: Footer

    @ViewBuilder
    private var footer: some View {
        HStack(spacing: FlotillaSpacing.small) {
            switch phase {
            case let .ready(draft), let .publishing(draft):
                refDisclosure(draft)
            default:
                EmptyView()
            }
            Spacer()
            switch phase {
            case .done:
                Button("Done", action: onDismiss)
                    .keyboardShortcut(.defaultAction)
                    .sharingPrimaryButton()
                    .accessibilityIdentifier("ShareSheet.Close")
            case let .ready(draft):
                Button("Cancel", action: onDismiss)
                    .keyboardShortcut(.cancelAction)
                    .sharingSecondaryButton()
                Button { Task { await publish(draft) } } label: {
                    Label(publishTitle(draft), systemImage: draft.isUpdate ? "arrow.triangle.2.circlepath" : "square.and.arrow.up")
                }
                .keyboardShortcut(.defaultAction)
                .sharingPrimaryButton(tint: draft.visibility == .public ? FlotillaColors.warning : FlotillaColors.accent)
                .accessibilityIdentifier("ShareSheet.ShareButton")
            case let .publishing(draft):
                Button("Cancel") {}
                    .sharingSecondaryButton()
                    .disabled(true)
                Button {} label: {
                    HStack(spacing: FlotillaSpacing.small) {
                        ProgressView().controlSize(.small)
                        Text(draft.isUpdate ? "Updating…" : "Sharing…")
                    }
                }
                .sharingPrimaryButton()
                .disabled(true)
            case .failed:
                Button("Cancel", action: onDismiss)
                    .keyboardShortcut(.cancelAction)
                    .sharingSecondaryButton()
                Button("Try Again") {
                    phase = .preparing
                    Task { await prepare() }
                }
                .keyboardShortcut(.defaultAction)
                .sharingPrimaryButton()
            case .preparing:
                Button("Cancel", action: onDismiss)
                    .keyboardShortcut(.cancelAction)
                    .sharingSecondaryButton()
            }
        }
    }

    /// The ref is git plumbing: there for the curious, out of the way otherwise.
    private func refDisclosure(_ draft: SessionShareService.Draft) -> some View {
        Button {
            showsDetails.toggle()
        } label: {
            Image(systemName: "info.circle")
        }
        .buttonStyle(.borderless)
        .foregroundStyle(FlotillaColors.textTertiary)
        .help("Where the share is stored")
        .popover(isPresented: $showsDetails, arrowEdge: .bottom) {
            VStack(alignment: .leading, spacing: FlotillaSpacing.small) {
                Text("Stored on origin as a hidden ref")
                    .font(FlotillaTypography.callout.weight(.semibold))
                Text(draft.refName)
                    .font(.system(size: 11.5, design: .monospaced))
                    .textSelection(.enabled)
                    .accessibilityIdentifier("ShareSheet.Ref")
                Text("It doesn't appear among the repository's branches, and a normal fetch doesn't download it. Unshare deletes it.")
                    .font(FlotillaTypography.caption)
                    .foregroundStyle(FlotillaColors.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .padding(FlotillaSpacing.large)
            .frame(width: 380)
        }
    }

    // MARK: Helpers

    private var isPublishing: Bool {
        if case .publishing = phase { return true }
        return false
    }

    private var phaseKey: Int {
        switch phase {
        case .preparing: 0
        case .ready: 1
        case .publishing: 2
        case .failed: 3
        case .done: 4
        }
    }

    private func publishTitle(_ draft: SessionShareService.Draft) -> String {
        if draft.isUpdate { return "Update Share" }
        return draft.visibility == .public ? "Share Publicly" : "Share"
    }

    private func visibilitySymbol(_ visibility: RepositoryVisibility?) -> String {
        visibility == .public ? "globe" : "lock"
    }

    private func visibilityText(_ visibility: RepositoryVisibility?) -> String {
        switch visibility {
        case .public: "Public"
        case .private: "Private"
        case .internal: "Internal"
        case nil: "Read access"
        }
    }

    private func plural(_ count: Int, _ singular: String, _ pluralForm: String? = nil) -> String {
        "\(count) \(count == 1 ? singular : (pluralForm ?? singular + "s"))"
    }

    private var project: Project? {
        store.projects.first { $0.id == session?.projectID }
    }

    private func prepare() async {
        if wasSharedWhenOpened == nil { wasSharedWhenOpened = session?.share != nil }
        do {
            let draft = try await store.prepareShare(sessionID: sessionID)
            linkedPullRequest = draft.pullRequest
            phase = .ready(draft)
        } catch {
            phase = .failed(error.localizedDescription)
        }
    }

    private func publish(_ draft: SessionShareService.Draft) async {
        phase = .publishing(draft)
        do {
            let warning = try await store.publishShare(draft, linking: linkedPullRequest)
            phase = .done(draft, linked: linkedPullRequest, warning: warning)
        } catch {
            phase = .failed(error.localizedDescription)
        }
    }
}

/// Human names for `SecretRedactor` rule ids.
enum SecretRuleName {
    static func display(_ rule: String) -> String {
        switch rule {
        case "private-key": "Private key"
        case "aws": "AWS key"
        case "github-token": "GitHub token"
        case "anthropic": "Anthropic key"
        case "openai": "OpenAI key"
        case "slack": "Slack token"
        case "stripe": "Stripe key"
        case "google": "Google key"
        case "jwt": "JWT"
        case "url-credentials": "Password in URL"
        case "env-assignment": "Secret variable"
        case "known-env-value": "Environment value"
        default: rule
        }
    }
}
