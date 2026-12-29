import SwiftUI
import SessionKit
import DesignSystem
import GitKit
import TranscriptKit

/// Import Shared Session… (a project's `origin`) and Open Shared Session…
/// (any repository URL, read-only). Lists the shares and offers View and,
/// with a project, Take Over… (spec §7).
struct SharedSessionsSheet: View {
    /// `nil` for the projectless entry point: the sheet asks for a URL and
    /// only View is available.
    let projectID: UUID?
    @Bindable var store: AppStore
    let onOpenSession: (UUID) -> Void
    let onDismiss: () -> Void

    @Environment(\.openWindow) private var openWindow
    @State private var remoteInput = ""
    @State private var listings: [SharedSessionImporter.Listing] = []
    @State private var isLoading = false
    @State private var loadError: String?
    @State private var hasLoaded = false
    @State private var takingOver: SharedSessionImporter.Listing?
    /// Set when the projectless URL turns out to be an open project's origin.
    @State private var resolvedProjectID: UUID?

    private var project: Project? {
        (projectID ?? resolvedProjectID).flatMap { id in store.projects.first { $0.id == id } }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: FlotillaSpacing.xLarge) {
            SharingSheetHeader(
                symbol: "tray.and.arrow.down",
                title: projectID == nil ? "Open Shared Session" : "Shared Sessions",
                subject: subject,
                detail: projectID == nil
                    ? "Read a session a teammate shared to a repository you can access."
                    : "Sessions teammates shared to this repository. View one to read it, or take it over to continue in your own worktree."
            )
            if projectID == nil {
                remoteField
            }
            content
            Divider()
            footer
        }
        .padding(FlotillaSpacing.xLarge)
        .frame(width: 620)
        .animation(.snappy(duration: 0.22), value: listings)
        .animation(.snappy(duration: 0.22), value: isLoading)
        .task {
            if projectID != nil { await load() }
        }
        // A take-over started from a viewer window selects the new session in
        // the store; the list it was opened from is finished then.
        .onChange(of: store.selectedSessionID) { _, id in
            guard let id, store.sessions.first(where: { $0.id == id })?.sharedFrom != nil else { return }
            onDismiss()
            onOpenSession(id)
        }
        .sheet(item: $takingOver) { listing in
            if let project {
                TakeOverSheet(listing: listing, project: project, store: store) { sessionID in
                    takingOver = nil
                    onDismiss()
                    onOpenSession(sessionID)
                } onCancel: {
                    takingOver = nil
                }
            }
        }
    }

    private var subject: String? {
        guard let project else { return nil }
        return repositoryName.map { "\(project.name) · \($0)" } ?? project.name
    }

    private var remoteField: some View {
        HStack(spacing: FlotillaSpacing.small) {
            HStack(spacing: FlotillaSpacing.small) {
                Image(systemName: "link")
                    .foregroundStyle(FlotillaColors.textTertiary)
                TextField("owner/repo or a git URL", text: $remoteInput)
                    .textFieldStyle(.plain)
                    .onSubmit { Task { await load() } }
                    .accessibilityIdentifier("SharedSessions.RemoteField")
            }
            .padding(.horizontal, FlotillaSpacing.medium)
            .frame(height: FlotillaControlHeight.medium)
            .background(FlotillaColors.surfaceElevated.opacity(0.55), in: RoundedRectangle(cornerRadius: FlotillaRadius.control, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: FlotillaRadius.control, style: .continuous)
                    .strokeBorder(FlotillaColors.separator, lineWidth: FlotillaBorderWidth.hairline)
            }
            Button("List Shares") { Task { await load() } }
                .sharingPrimaryButton()
                .disabled(remoteInput.trimmingCharacters(in: .whitespaces).isEmpty || isLoading)
                .accessibilityIdentifier("SharedSessions.ListButton")
        }
    }

    @ViewBuilder
    private var content: some View {
        if isLoading {
            HStack(spacing: FlotillaSpacing.medium) {
                ProgressView().controlSize(.small)
                Text("Fetching shares from origin…")
                    .font(FlotillaTypography.callout)
                    .foregroundStyle(FlotillaColors.textSecondary)
            }
            .frame(maxWidth: .infinity, minHeight: 140)
        } else if let loadError {
            VStack(alignment: .leading, spacing: FlotillaSpacing.medium) {
                FlotillaBanner(loadError, style: .error, actionTitle: "Retry") { Task { await load() } }
            }
            .accessibilityIdentifier("SharedSessions.Error")
        } else if hasLoaded && listings.isEmpty {
            VStack(spacing: FlotillaSpacing.small) {
                Image(systemName: "tray")
                    .font(.system(size: 26, weight: .light))
                    .foregroundStyle(FlotillaColors.textTertiary)
                Text("No shared sessions yet")
                    .font(FlotillaTypography.body.weight(.semibold))
                    .foregroundStyle(FlotillaColors.textPrimary)
                Text("When a teammate chooses Share Session… on this repository, it shows up here.")
                    .font(FlotillaTypography.callout)
                    .foregroundStyle(FlotillaColors.textSecondary)
                    .multilineTextAlignment(.center)
            }
            .frame(maxWidth: .infinity, minHeight: 160)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("SharedSessions.Empty")
        } else if !listings.isEmpty {
            VStack(alignment: .leading, spacing: FlotillaSpacing.small) {
                SharingSectionLabel(listings.count == 1 ? "1 shared session" : "\(listings.count) shared sessions")
                // Short lists size the sheet to their rows; long ones scroll.
                ViewThatFits(in: .vertical) {
                    rows
                    ScrollView { rows }
                }
                .frame(maxHeight: 400)
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("SharedSessions.List")
        }
    }

    private var rows: some View {
        VStack(spacing: FlotillaSpacing.small) {
            ForEach(listings) { listing in
                SharedSessionRow(
                    listing: listing,
                    isMine: listing.manifest.map { $0.sender.githubLogin.caseInsensitiveCompare(currentLogin ?? "") == .orderedSame } ?? false,
                    canTakeOver: project != nil,
                    onView: { view(listing) },
                    onTakeOver: { takingOver = listing }
                )
            }
        }
    }

    private var footer: some View {
        HStack {
            if projectID != nil {
                Button {
                    Task { await load() }
                } label: {
                    Label("Refresh", systemImage: "arrow.clockwise")
                }
                .buttonStyle(.borderless)
                .foregroundStyle(FlotillaColors.textSecondary)
                .disabled(isLoading)
                .help("Fetch shares from origin again")
            }
            Spacer()
            Button("Done", action: onDismiss)
                .keyboardShortcut(.cancelAction)
                .sharingSecondaryButton()
                .accessibilityIdentifier("SharedSessions.Close")
        }
    }

    @State private var currentLogin: String?
    @State private var repositoryName: String?

    private func view(_ listing: SharedSessionImporter.Listing) {
        openWindow(id: SharedSessionViewer.sceneID, value: SharedSessionViewer.Target(listing: listing, projectID: project?.id))
    }

    private func load() async {
        isLoading = true
        loadError = nil
        defer { isLoading = false; hasLoaded = true }
        do {
            if let projectID, let project = store.projects.first(where: { $0.id == projectID }) {
                listings = try await store.sharedSessionImporter.listShares(inProject: project.rootPath)
                if repositoryName == nil, let origin = await ShareGit().remoteURL(SessionShareService.remote, at: project.rootPath) {
                    repositoryName = SessionShareService.repositoryName(origin)
                }
                if currentLogin == nil, let gh = store.ghService { currentLogin = try? await gh.currentLogin(at: project.rootPath) }
            } else {
                let url = SharedSessionImporter.normalizedRemote(remoteInput)
                resolvedProjectID = await openProject(withOrigin: url)
                if let resolvedProjectID, let project = store.projects.first(where: { $0.id == resolvedProjectID }) {
                    listings = try await store.sharedSessionImporter.listShares(inProject: project.rootPath)
                } else {
                    listings = try await store.sharedSessionImporter.listShares(atRemoteURL: url)
                }
            }
        } catch {
            listings = []
            loadError = error.localizedDescription
        }
    }

    /// Spec §7.1: a URL that is an open project's origin goes through that
    /// project, so Take Over is offered too.
    private func openProject(withOrigin url: String) async -> UUID? {
        let shareGit = ShareGit()
        for project in store.projects {
            if let origin = await shareGit.remoteURL(SessionShareService.remote, at: project.rootPath),
               Self.sameRemote(origin, url) {
                return project.id
            }
        }
        return nil
    }

    /// `git@github.com:a/b.git`, `https://github.com/a/b` and `…/a/b.git`
    /// all name the same repository.
    static func sameRemote(_ lhs: String, _ rhs: String) -> Bool {
        func key(_ value: String) -> String {
            var v = value.lowercased().trimmingCharacters(in: .whitespacesAndNewlines)
            if v.hasSuffix(".git") { v.removeLast(4) }
            if v.hasPrefix("git@") { v = v.dropFirst(4).replacingOccurrences(of: ":", with: "/") }
            for prefix in ["https://", "http://", "ssh://git@", "ssh://"] where v.hasPrefix(prefix) {
                v.removeFirst(prefix.count)
            }
            return v.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        }
        return key(lhs) == key(rhs)
    }
}

/// One share in the list: what it is, who sent it, the code it carries, and
/// its two actions.
private struct SharedSessionRow: View {
    let listing: SharedSessionImporter.Listing
    let isMine: Bool
    let canTakeOver: Bool
    let onView: () -> Void
    let onTakeOver: () -> Void

    @State private var isHovered = false

    var body: some View {
        HStack(alignment: .top, spacing: FlotillaSpacing.medium) {
            if let manifest = listing.manifest {
                ProviderLogo.fixedSize(for: manifest.session.agent, size: 20)
                    .padding(.top, 1)
                VStack(alignment: .leading, spacing: 5) {
                    HStack(spacing: FlotillaSpacing.small) {
                        Text(manifest.session.title)
                            .font(FlotillaTypography.body.weight(.semibold))
                            .foregroundStyle(FlotillaColors.textPrimary)
                            .lineLimit(1)
                        if isMine {
                            SharingChip(text: "yours", tint: FlotillaColors.accent)
                                .help("Shared from your GitHub account")
                        }
                    }
                    HStack(spacing: 5) {
                        SharingAvatar(login: manifest.sender.githubLogin, size: 15)
                        Text("@\(manifest.sender.githubLogin) · \(prompts(manifest)) · \(manifest.sharedAt.formatted(.relative(presentation: .named)))")
                            .lineLimit(1)
                    }
                    .font(FlotillaTypography.caption)
                    .foregroundStyle(FlotillaColors.textSecondary)
                    if let problem = listing.problem {
                        Label(problem, systemImage: "exclamationmark.triangle.fill")
                            .font(FlotillaTypography.caption)
                            .foregroundStyle(FlotillaColors.warning)
                            .lineLimit(2)
                    } else {
                        SharingCodeState(
                            branch: manifest.code.headBranch,
                            commit: manifest.code.headCommit,
                            hasUncommittedChanges: manifest.code.hasUncommittedChanges
                        )
                        .font(FlotillaTypography.caption)
                        .foregroundStyle(FlotillaColors.textTertiary)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            } else {
                Image(systemName: "questionmark.square.dashed")
                    .font(.system(size: 18))
                    .foregroundStyle(FlotillaColors.textTertiary)
                VStack(alignment: .leading, spacing: 4) {
                    Text(listing.share.remoteRef)
                        .font(.system(size: 12, design: .monospaced))
                        .foregroundStyle(FlotillaColors.textSecondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    if let problem = listing.problem {
                        Text(problem)
                            .font(FlotillaTypography.caption)
                            .foregroundStyle(FlotillaColors.warning)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            HStack(spacing: FlotillaSpacing.small) {
                Button("View", action: onView)
                    .buttonStyle(.bordered)
                    .accessibilityIdentifier("SharedSessions.ViewButton")
                if canTakeOver {
                    Button("Take Over…", action: onTakeOver)
                        .buttonStyle(.borderedProminent)
                        .tint(FlotillaColors.accent)
                        .accessibilityIdentifier("SharedSessions.TakeOverButton")
                }
            }
            .disabled(!listing.canOpen)
            .fixedSize()
            .padding(.top, 1)
        }
        .padding(FlotillaSpacing.medium)
        .background(
            (isHovered ? FlotillaColors.surfaceElevated : FlotillaColors.surfaceElevated.opacity(0.55)),
            in: RoundedRectangle(cornerRadius: FlotillaRadius.card, style: .continuous)
        )
        .overlay {
            RoundedRectangle(cornerRadius: FlotillaRadius.card, style: .continuous)
                .strokeBorder(FlotillaColors.separator, lineWidth: FlotillaBorderWidth.hairline)
        }
        .opacity(listing.canOpen ? 1 : 0.7)
        .contentShape(RoundedRectangle(cornerRadius: FlotillaRadius.card))
        .onHover { isHovered = $0 }
        .onTapGesture(count: 2) { if listing.canOpen { onView() } }
        .contextMenu {
            Button("View", action: onView).disabled(!listing.canOpen)
            if canTakeOver {
                Button("Take Over…", action: onTakeOver).disabled(!listing.canOpen)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("SharedSessions.Row-\(listing.manifest?.session.title ?? listing.share.remoteRef)")
    }

    private func prompts(_ manifest: ShareManifest) -> String {
        manifest.transcript.userTurns == 1 ? "1 prompt" : "\(manifest.transcript.userTurns) prompts"
    }
}

/// Agent and branch for a take-over, then the take-over itself (spec §7.4).
struct TakeOverSheet: View {
    let listing: SharedSessionImporter.Listing
    let project: Project
    @Bindable var store: AppStore
    let onDone: (UUID) -> Void
    let onCancel: () -> Void

    @State private var agent: AgentKind = .claudeCode
    @State private var branch = ""
    @State private var isWorking = false
    @State private var error: String?

    private var targets: [AgentKind] {
        let enabled = store.enabledAgents
        let available = store.sharedSessionImporter.takeOverTargets
        let filtered = available.filter { enabled.contains($0) }
        return filtered.isEmpty ? available : filtered
    }

    var body: some View {
        VStack(alignment: .leading, spacing: FlotillaSpacing.xLarge) {
            if let manifest = listing.manifest {
                SharingSheetHeader(
                    symbol: "arrow.triangle.branch",
                    title: "Take over session",
                    subject: "“\(manifest.session.title)” from @\(manifest.sender.githubLogin)",
                    detail: "Continue the conversation in a worktree of your own. The original stays untouched."
                )

                VStack(alignment: .leading, spacing: FlotillaSpacing.small) {
                    SharingSectionLabel("Continue with")
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 150), spacing: FlotillaSpacing.small)], spacing: FlotillaSpacing.small) {
                        ForEach(targets) { target in
                            agentCard(target, original: manifest.session.agent)
                        }
                    }
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier("TakeOver.AgentPicker")
                }

                VStack(alignment: .leading, spacing: FlotillaSpacing.small) {
                    SharingSectionLabel("New branch")
                    HStack(spacing: FlotillaSpacing.small) {
                        GitBranchIcon(size: 13)
                            .foregroundStyle(FlotillaColors.textTertiary)
                        TextField("Branch", text: $branch)
                            .textFieldStyle(.plain)
                            .font(.system(size: 13, design: .monospaced))
                            .accessibilityIdentifier("TakeOver.BranchField")
                    }
                    .padding(.horizontal, FlotillaSpacing.medium)
                    .frame(height: FlotillaControlHeight.medium)
                    .background(FlotillaColors.surfaceElevated.opacity(0.55), in: RoundedRectangle(cornerRadius: FlotillaRadius.control, style: .continuous))
                    .overlay {
                        RoundedRectangle(cornerRadius: FlotillaRadius.control, style: .continuous)
                            .strokeBorder(FlotillaColors.separator, lineWidth: FlotillaBorderWidth.hairline)
                    }
                    Text("Starts from \(BranchNaming.displayName(for: manifest.code.headBranch)) @ \(manifest.code.headCommit.prefix(7)).")
                        .font(FlotillaTypography.caption)
                        .foregroundStyle(FlotillaColors.textTertiary)
                }

                VStack(alignment: .leading, spacing: FlotillaSpacing.small) {
                    note("person.badge.key", "Your agent continues with your own accounts and keys.")
                    if manifest.code.hasUncommittedChanges {
                        note("pencil.and.list.clipboard", "@\(manifest.sender.githubLogin)’s uncommitted changes arrive uncommitted in the new worktree.")
                    }
                }

                if let error {
                    FlotillaBanner(error, style: .error)
                        .accessibilityIdentifier("TakeOver.Error")
                }
            }

            Divider()

            HStack(spacing: FlotillaSpacing.small) {
                Spacer()
                Button("Cancel", action: onCancel)
                    .keyboardShortcut(.cancelAction)
                    .sharingSecondaryButton()
                    .disabled(isWorking)
                Button { Task { await takeOver() } } label: {
                    HStack(spacing: FlotillaSpacing.small) {
                        if isWorking { ProgressView().controlSize(.small) }
                        Text(isWorking ? "Taking Over…" : "Take Over")
                    }
                }
                .keyboardShortcut(.defaultAction)
                .sharingPrimaryButton()
                .disabled(isWorking || branch.trimmingCharacters(in: .whitespaces).isEmpty)
                .accessibilityIdentifier("TakeOver.Confirm")
            }
        }
        .padding(FlotillaSpacing.xLarge)
        .frame(width: 560)
        .animation(.snappy(duration: 0.18), value: agent)
        .task {
            guard let manifest = listing.manifest else { return }
            agent = targets.contains(manifest.session.agent) ? manifest.session.agent : (targets.first ?? .claudeCode)
            let login = (try? await store.ghService?.currentLogin(at: project.rootPath)) ?? NSUserName()
            branch = await store.sharedSessionImporter.defaultBranchName(for: manifest, recipientLogin: login, in: project.rootPath)
        }
    }

    private func agentCard(_ target: AgentKind, original: AgentKind) -> some View {
        let isSelected = agent == target
        return Button {
            agent = target
        } label: {
            HStack(spacing: FlotillaSpacing.small) {
                ProviderLogo.fixedSize(for: target, size: 18)
                VStack(alignment: .leading, spacing: 1) {
                    Text(target.displayName)
                        .font(FlotillaTypography.callout.weight(.semibold))
                        .foregroundStyle(FlotillaColors.textPrimary)
                        .lineLimit(1)
                    Text(target == original ? "Same agent" : "Converted")
                        .font(FlotillaTypography.caption2)
                        .foregroundStyle(FlotillaColors.textTertiary)
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
                Image(systemName: isSelected ? "checkmark.circle.fill" : "circle")
                    .foregroundStyle(isSelected ? FlotillaColors.accent : FlotillaColors.textTertiary)
            }
            .padding(FlotillaSpacing.medium)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                isSelected ? FlotillaColors.accent.opacity(0.09) : FlotillaColors.surfaceElevated.opacity(0.55),
                in: RoundedRectangle(cornerRadius: FlotillaRadius.card, style: .continuous)
            )
            .overlay {
                RoundedRectangle(cornerRadius: FlotillaRadius.card, style: .continuous)
                    .strokeBorder(isSelected ? FlotillaColors.accent.opacity(0.75) : FlotillaColors.separator, lineWidth: isSelected ? 1 : FlotillaBorderWidth.hairline)
            }
            .contentShape(RoundedRectangle(cornerRadius: FlotillaRadius.card))
        }
        .buttonStyle(.plain)
        .focusEffectDisabled()
        .help(target == original ? "Continues in the agent it was shared from" : "The conversation is converted from \(original.displayName)")
        .accessibilityLabel(target.displayName)
        .accessibilityValue(isSelected ? "Selected" : "Not selected")
        .accessibilityIdentifier("TakeOver.Agent-\(target.rawValue)")
    }

    private func note(_ symbol: String, _ text: String) -> some View {
        Label {
            Text(text)
                .fixedSize(horizontal: false, vertical: true)
        } icon: {
            Image(systemName: symbol)
                .foregroundStyle(FlotillaColors.textTertiary)
                .frame(width: 18)
        }
        .font(FlotillaTypography.callout)
        .foregroundStyle(FlotillaColors.textSecondary)
    }

    private func takeOver() async {
        isWorking = true
        error = nil
        defer { isWorking = false }
        do {
            let id = try await store.importSharedSession(
                listing,
                projectID: project.id,
                target: agent,
                branch: branch.trimmingCharacters(in: .whitespaces)
            )
            onDone(id)
        } catch {
            self.error = error.localizedDescription
        }
    }
}
