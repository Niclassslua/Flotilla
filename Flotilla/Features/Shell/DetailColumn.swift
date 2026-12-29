import SwiftUI
import AppKit
import SessionKit
import DesignSystem
import TerminalKit

struct DetailColumn: View {
    @Environment(\.flotillaLiquidGlassEnabled) private var liquidGlassEnabled
    @Environment(\.openSettings) private var openSettings
    @Environment(\.openWindow) private var openWindow
    @Bindable var store: AppStore
    @Bindable var navigator: WorkspaceNavigator
    @Bindable var settingsViewModel: SettingsViewModel
    @Bindable var startupCheck: StartupCheckViewModel
    let terminalManager: TerminalManager
    let activityStore: SessionActivityStore
    let onOpenSession: (UUID) -> Void
    let onOpenProject: (UUID) -> Void
    let onCreateSession: () -> Void
    let onCommandPalette: () -> Void

    @State private var activeGridSessionID: UUID?
    @State private var gitSidebarSessionID: UUID?
    /// App-owned so the screenshot window follows the same session.
    @Environment(AgentScreenshotMonitor.self) private var screenshotMonitor
    @State private var isScreenshotsExplicitlyPresented = false
    /// Lives here rather than in Home so revisiting Home shows the last
    /// answer at once instead of re-reading every repository.
    @State private var homeInsights = HomeInsights()

    var body: some View {
        let _ = navigator.presentedSheet
        Group {
            switch navigator.selection {
            case .overview:
                overviewContent
            case .allSessions, .smartList:
                sessionsContent
            case .project(let projectID):
                projectContent(projectID: projectID)
            case .projectTool(let projectID, let tool):
                projectToolContent(projectID: projectID, tool: tool)
            case .session(let sessionID):
                sessionContent(sessionID: sessionID)
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) { banners }
        .navigationTitle(scopeTitle)
        .navigationSubtitle(scopeSubtitle)
        // Extends under the window toolbar so its glass capsules refract the
        // same surface the content sits on, rather than a separate band.
        .flotillaLiquidSurface(
            FlotillaColors.canvas,
            glassTintOpacity: FlotillaGlassTint.detail,
            ignoresSafeAreaEdges: .top
        )
        .inspector(isPresented: inspectorPresented) {
            inspectorContent
                .inspectorColumnWidth(
                    min: FlotillaLayoutWidth.inspectorMin,
                    ideal: FlotillaLayoutWidth.inspectorIdeal,
                    max: FlotillaLayoutWidth.inspectorMax
                )
        }
        .onChange(of: navigator.checksRequest, initial: true) { _, sessionID in
            guard let sessionID else { return }
            navigator.checksRequest = nil
            showChecks(sessionID: sessionID)
        }
        .onChange(of: activeGitSidebarSession?.id) { _, sessionID in
            guard gitSidebarSessionID != nil else { return }
            gitSidebarSessionID = sessionID
        }
        .onChange(of: activeSession?.id, initial: true) {
            isScreenshotsExplicitlyPresented = false
            screenshotMonitor.focus(activeSession)
        }
    }

    @ViewBuilder
    private var overviewContent: some View {
        HomeDashboardView(
            store: store,
            openProject: onOpenProject,
            openSession: onOpenSession,
            openChecks: { navigator.requestChecks(for: $0) },
            settingsViewModel: settingsViewModel,
            insights: homeInsights
        )
    }

    /// Every presentation reads one scope, so switching between them changes
    /// how the fleet is shown and never which sessions are in it.
    @ViewBuilder
    private var sessionsContent: some View {
        switch navigator.presentation {
        case .focus:
            focusedSessionContent
        case .grid:
            collection {
                GridView(
                    store: store,
                    terminalManager: terminalManager,
                    activeSessionID: $activeGridSessionID,
                    openSession: onOpenSession,
                    showChecks: { navigator.requestChecks(for: $0) },
                    onCreateSession: onCreateSession,
                    scope: navigator.sessionScope,
                    settingsViewModel: settingsViewModel
                )
            }
        case .board:
            collection {
                KanbanTabView(
                    store: store,
                    terminalManager: terminalManager,
                    activityStore: activityStore,
                    openSession: onOpenSession,
                    scope: navigator.sessionScope
                )
            }
        }
    }

    /// Both fleet presentations sit under the same group bar, so the group
    /// survives switching between them: scope decides *what* is on screen,
    /// presentation decides *how*.
    private func collection(@ViewBuilder content: () -> some View) -> some View {
        VStack(spacing: 0) {
            SessionGroupBar(
                store: store,
                navigator: navigator,
                settingsViewModel: settingsViewModel,
                showsGridControls: navigator.presentation == .grid
            )
            Divider()
            content()
        }
    }

    @ViewBuilder
    private var focusedSessionContent: some View {
        if let session = store.selectedSession {
            VStack(spacing: 0) {
                sessionSurface(for: session)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        } else {
            EmptyWorkspaceView(
                hasSessions: !store.sessions.isEmpty,
                onCreate: onCreateSession
            )
            .accessibilityIdentifier("DetailPlaceholder")
        }
    }

    /// The single place both focused paths (`.focus` presentation and a
    /// `.session` selection) build their content, so the bar cannot appear on
    /// one route and not the other.
    @ViewBuilder
    private func sessionSurface(for session: Session) -> some View {
        VStack(spacing: 0) {
            SessionBar(
                session: session,
                store: store,
                variant: .focus,
                actions: sessionBarActions(for: session)
            )
            Divider()
            terminal(for: session)
        }
    }

    /// The session Git sidebar, Review, and screenshots stay on the bar.
    /// Files lives on the project tool rail (issue #7).
    private func sessionBarActions(for session: Session) -> SessionBarActions {
        SessionBarActions(
            onRename: { store.renameSession(sessionID: session.id, newTitle: $0) },
            onToggleGitSidebar: {
                // With a screenshot covering it, the button reveals Git
                // rather than closing a sidebar the user can't see.
                if showsScreenshots {
                    isScreenshotsExplicitlyPresented = false
                    screenshotMonitor.dismiss()
                    gitSidebarSessionID = session.id
                } else {
                    gitSidebarSessionID = gitSidebarSessionID == session.id ? nil : session.id
                }
            },
            onToggleScreenshots: {
                if showsScreenshots {
                    isScreenshotsExplicitlyPresented = false
                    screenshotMonitor.dismiss()
                } else {
                    isScreenshotsExplicitlyPresented = true
                    gitSidebarSessionID = nil
                }
            },
            hasScreenshots: !screenshotMonitor.screenshots.isEmpty,
            handoffTargets: store.handoffTargets(for: session),
            onHandoff: { target in Task { await store.handoffSession(sessionID: session.id, to: target) } },
            onReview: { openWindow(id: SessionReviewWindow.sceneID, value: session.id) },
            onShowChecks: { showChecks(sessionID: session.id) }
        )
    }

    private func showChecks(sessionID: UUID) {
        guard let session = store.sessions.first(where: { $0.id == sessionID }), session.projectID != nil else { return }
        isScreenshotsExplicitlyPresented = false
        screenshotMonitor.dismiss()
        navigator.sessionGitSidebarViewModel(for: session, gitService: store.gitService).selectedTab = .checks
        gitSidebarSessionID = session.id
    }

    /// The one session shown full-size, if any. Agent screenshots follow it.
    private var activeSession: Session? {
        switch navigator.selection {
        case .session(let sessionID):
            store.sessions.first { $0.id == sessionID }
        case .allSessions, .smartList:
            navigator.presentation == .focus ? store.selectedSession : nil
        case .overview, .project, .projectTool:
            nil
        }
    }

    private var activeGitSidebarSession: Session? {
        let session = activeSession
        return session?.projectID == nil ? nil : session
    }

    private var showsScreenshots: Bool {
        activeSession != nil && (!screenshotMonitor.pending.isEmpty || (isScreenshotsExplicitlyPresented && !screenshotMonitor.screenshots.isEmpty))
    }

    /// Screenshots are a temporary layer over the inspector: they open it on
    /// their own, and once dismissed it returns to Git or closes.
    private var inspectorPresented: Binding<Bool> {
        Binding(
            get: { showsScreenshots || (gitSidebarSessionID != nil && activeGitSidebarSession != nil) },
            set: { isPresented in
                guard !isPresented else { return }
                screenshotMonitor.dismiss()
                isScreenshotsExplicitlyPresented = false
                gitSidebarSessionID = nil
            }
        )
    }

    @ViewBuilder
    private var inspectorContent: some View {
        if showsScreenshots {
            AgentScreenshotPanel(
                screenshots: screenshotMonitor.pending.isEmpty ? screenshotMonitor.screenshots : screenshotMonitor.pending,
                onClose: {
                    isScreenshotsExplicitlyPresented = false
                    screenshotMonitor.dismiss()
                }
            )
        } else {
            gitSidebarContent
        }
    }

    @ViewBuilder
    private var gitSidebarContent: some View {
        if let sessionID = gitSidebarSessionID,
           let session = store.sessions.first(where: { $0.id == sessionID }),
           let project = store.project(for: session) {
            SessionGitSidebar(
                viewModel: navigator.sessionGitSidebarViewModel(
                    for: session,
                    gitService: store.gitService,
                    commitEnvironment: { [store] in
                        store.sessions
                            .first { $0.id == sessionID }
                            .map { store.commitAttribution.commitEnvironment(for: $0) } ?? [:]
                    }
                ),
                store: store,
                session: session,
                project: project,
                onClose: { gitSidebarSessionID = nil },
                onOpenCommit: { commit, branch in
                    navigator.openProjectCommit(
                        commit,
                        branch: branch,
                        scopedTo: session,
                        gitService: store.gitService
                    )
                    gitSidebarSessionID = nil
                }
            )
            .id(sessionID)
        }
    }

    @ViewBuilder
    private func terminal(for session: Session) -> some View {
        if let process = store.process(for: session.id) {
            TerminalHostView(
                controller: terminalManager.controller(
                    for: session,
                    process: process,
                    scrollback: store.scrollback(for: session.id),
                    customReflowHandler: store.customReflowHandler(for: session.id),
                    onPTYResize: store.resizeHandler(for: session.id),
                    outputHandler: { _ in },
                    inputHandler: {}
                ),
                presentation: .session,
                isFocused: true,
                contentInsets: NSEdgeInsets(top: 0, left: 0, bottom: 0, right: 0)
            )
            .id(session.id)
            .accessibilityIdentifier("TerminalView-\(session.title)")
            .overlay {
                agentExitOverlay(for: session)
                    .flotillaAnimation(.normal, value: store.agentExit(for: session.id))
                    .flotillaAnimation(.normal, value: store.isAgentExitOutputRevealed(for: session.id))
            }
        } else {
            terminalUnavailableState(for: session)
                .accessibilityIdentifier("TerminalView-\(session.title)")
                .overlay {
                    agentExitOverlay(for: session)
                        .flotillaAnimation(.normal, value: store.agentExit(for: session.id))
                        .flotillaAnimation(.normal, value: store.isAgentExitOutputRevealed(for: session.id))
                }
        }
    }

    /// tmux keeps a dead agent's pane on screen (`remain-on-exit`), so the
    /// terminal is still mounted after the agent is gone. The exit screen
    /// covers it rather than replacing it: the output just before an exit
    /// is usually the explanation, and "Show Output" hands it back.
    @ViewBuilder
    private func agentExitOverlay(for session: Session) -> some View {
        if let exit = store.agentExit(for: session.id) {
            if store.isAgentExitOutputRevealed(for: session.id) {
                agentExitStrip(for: session, exit: exit)
                    .padding(FlotillaSpacing.large)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            } else {
                agentExitScreen(for: session, exit: exit)
                    .transition(.opacity)
            }
        }
    }

    private func agentExitScreen(for session: Session, exit: TmuxPaneExit) -> some View {
        let agent = session.agent.displayName
        return agentStateContent(
            tint: exit.succeeded ? FlotillaColors.statusReady : FlotillaColors.statusCrashed,
            systemImage: exit.succeeded ? "checkmark.circle.fill" : "exclamationmark.triangle.fill",
            title: exit.succeeded ? "Agent Exited" : "Agent Crashed",
            titleIdentifier: AXID.agentExitScreen.rawValue,
            message: exit.succeeded
                ? "\(agent) finished and closed. Restart the session to pick the conversation back up."
                : "\(agent) exited with \(exit.summary). Its last output is still in the terminal behind this screen."
        ) {
            Button {
                store.revealAgentExitOutput(for: session.id)
            } label: {
                Label("Show Output", systemImage: "text.alignleft")
            }
            .buttonStyle(.bordered)
            .accessibilityIdentifier(AXID.agentExitShowOutput.rawValue)

            restartButton(for: session, identifier: AXID.agentExitRestart.rawValue)
        }
        .background(FlotillaColors.canvas.opacity(0.82))
        .contentShape(Rectangle())
    }

    /// What stays of the exit screen once the output is revealed: enough to
    /// know the agent is gone and to restart it without hunting for a menu.
    private func agentExitStrip(for session: Session, exit: TmuxPaneExit) -> some View {
        HStack(spacing: FlotillaSpacing.medium) {
            Image(systemName: exit.succeeded ? "checkmark.circle.fill" : "exclamationmark.triangle.fill")
                .foregroundStyle(exit.succeeded ? FlotillaColors.statusReady : FlotillaColors.statusCrashed)
                .accessibilityHidden(true)
            Text(exit.succeeded ? "\(session.agent.displayName) exited" : "\(session.agent.displayName) crashed · \(exit.summary)")
                .font(FlotillaTypography.body)
                .foregroundStyle(FlotillaColors.textPrimary)
            Button("Restart Session") {
                Task { await store.restartSession(sessionID: session.id) }
            }
            .buttonStyle(.borderedProminent)
            .tint(FlotillaColors.accent)
            .controlSize(.small)
            .accessibilityIdentifier(AXID.agentExitStripRestart.rawValue)
        }
        .padding(.leading, FlotillaSpacing.large)
        .padding(.trailing, FlotillaSpacing.small)
        .padding(.vertical, FlotillaSpacing.small)
        .flotillaChromeCapsule()
        .flotillaShadow(.level2)
    }

    private func terminalUnavailableState(for session: Session) -> some View {
        let hasCrashed = session.status == .crashed
        return agentStateContent(
            tint: hasCrashed ? FlotillaColors.statusCrashed : FlotillaColors.textTertiary,
            systemImage: hasCrashed ? "exclamationmark.triangle.fill" : "terminal.fill",
            title: hasCrashed ? "Agent Stopped" : "Session Not Running",
            titleIdentifier: "TerminalPlaceholder",
            message: hasCrashed
                ? "The \(session.agent.displayName) process exited unexpectedly. Review its configuration or restart the session."
                : "No \(session.agent.displayName) process is attached. Check its executable in Settings, then restart the session."
        ) {
            Button {
                openSettings()
            } label: {
                Label("Open Settings", systemImage: "gearshape")
            }
            .buttonStyle(.bordered)
            .accessibilityIdentifier("TerminalPlaceholder.OpenSettings")

            restartButton(for: session, identifier: "Restart Session")
        }
        // The detail column supplies the glass backdrop. An opaque terminal
        // fill here hid it whenever no process was attached.
        .background(liquidGlassEnabled ? Color.clear : FlotillaColors.canvas)
    }

    @ViewBuilder
    private func restartButton(for session: Session, identifier: String) -> some View {
        if store.unrestorableSessions.contains(session.id) {
            Button {
                Task { await store.restartSession(sessionID: session.id, fresh: true) }
            } label: {
                Label("Start New Conversation", systemImage: "plus.bubble")
            }
            .buttonStyle(.bordered)
            .help("The saved conversation could not be reopened. This starts an empty one in the same checkout.")
            .accessibilityIdentifier("Restart Fresh")
        }
        Button {
            Task { await store.restartSession(sessionID: session.id) }
        } label: {
            Label("Restart Session", systemImage: "arrow.clockwise")
        }
        .buttonStyle(.borderedProminent)
        .tint(FlotillaColors.accent)
        .accessibilityIdentifier(identifier)
    }

    /// The shared layout for "this session has no live agent": a tinted
    /// symbol, a title, an explanation, and the actions that recover it.
    private func agentStateContent(
        tint: Color,
        systemImage: String,
        title: String,
        titleIdentifier: String,
        message: String,
        @ViewBuilder actions: () -> some View
    ) -> some View {
        VStack(spacing: FlotillaSpacing.xLarge) {
            ZStack {
                Circle()
                    .fill(tint.opacity(0.10))
                Circle()
                    .strokeBorder(tint.opacity(0.28), lineWidth: FlotillaBorderWidth.thin)
                Image(systemName: systemImage)
                    .font(.system(size: FlotillaIconSize.xLarge, weight: .medium))
                    .foregroundStyle(tint)
            }
            .frame(width: 72, height: 72)
            .accessibilityHidden(true)

            VStack(spacing: FlotillaSpacing.small) {
                Text(title)
                    .font(FlotillaTypography.title)
                    .foregroundStyle(FlotillaColors.textPrimary)
                    .accessibilityIdentifier(titleIdentifier)

                Text(message)
                    .font(FlotillaTypography.body)
                    .foregroundStyle(FlotillaColors.textSecondary)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 440)
            }

            HStack(spacing: FlotillaSpacing.small) {
                actions()
            }
            .controlSize(.large)
        }
        .padding(FlotillaSpacing.xxLarge)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .center)
    }

    private func workspaceContext(for project: Project) -> ProjectWorkspaceContext {
        let settings = settingsViewModel.settings
        return ProjectWorkspaceContext(
            project: project,
            sessions: store.sessions(for: project),
            store: store,
            terminalManager: terminalManager,
            activityStore: activityStore,
            openSession: onOpenSession,
            openCodeSubscription: settings.openCodeSubscription,
            highlightUnseenCommits: settings.git.highlightUnseenCommits,
            createWorktreeByDefault: settings.sessionDefaults.createWorktreeByDefault,
            fetchBeforeCreatingWorktree: settings.git.fetchBeforeCreatingWorktree,
            defaultAgent: AgentKind(rawValue: settings.sessionDefaults.defaultAgentRawValue) ?? .claudeCode
        )
    }

    @ViewBuilder
    private func projectContent(projectID: UUID) -> some View {
        if let project = store.projects.first(where: { $0.id == projectID }) {
            StreamProjectWorkspace(context: workspaceContext(for: project))
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ContentUnavailableView("Project Not Found", systemImage: "folder.badge.questionmark")
        }
    }

    @ViewBuilder
    private func projectToolContent(projectID: UUID, tool: ProjectTool) -> some View {
        if let project = store.projects.first(where: { $0.id == projectID }) {
            let context = workspaceContext(for: project)
            VStack(spacing: 0) {
                SurfaceReturnBar(context: context, tool: tool)
                Divider()
                ProjectSurfaceHost(tool: tool, context: context)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .flotillaLiquidSurface(FlotillaColors.canvas, glassTintOpacity: FlotillaGlassTint.detail)
        } else {
            ContentUnavailableView("Project Not Found", systemImage: "folder.badge.questionmark")
        }
    }

    @ViewBuilder
    private func sessionContent(sessionID: UUID) -> some View {
        if let session = store.sessions.first(where: { $0.id == sessionID }) {
            VStack(spacing: 0) {
                sessionSurface(for: session)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        } else {
            EmptyWorkspaceView(hasSessions: !store.sessions.isEmpty, onCreate: onCreateSession)
        }
    }

    private var scopeTitle: String {
        switch navigator.selection {
        case .overview: return "Home"
        case .allSessions: return "Sessions"
        case .smartList(let list): return list.title
        case .project(let id):
            return store.projects.first(where: { $0.id == id })?.name ?? "Project"
        case .projectTool(let id, let tool):
            let name = store.projects.first(where: { $0.id == id })?.name ?? "Project"
            return "\(tool.title) · \(name)"
        case .session(let id):
            return store.sessions.first(where: { $0.id == id })?.title ?? "Session"
        }
    }

    private var scopeSubtitle: String {
        switch navigator.selection {
        case .overview:
            return HomeFleetStats(sessions: store.sessions).summary
        case .allSessions:
            let working = store.sessions.filter { $0.status == .working }.count
            let needsInput = store.sessions.filter { $0.status == .waitingForInput }.count
            let ready = store.sessions.filter { $0.status == .readyForReview }.count
            return "\(working) working · \(needsInput) need input · \(ready) ready"
        case .smartList(let list):
            let matching = list.filter(store.sessions, ciNeedsYou: store.ciStatusStore.needsYouSessionIDs).count
            return "\(matching) of \(store.sessions.count) session\(store.sessions.count == 1 ? "" : "s")"
        case .projectTool(let id, let tool):
            let name = store.projects.first(where: { $0.id == id })?.name ?? "Project"
            return "\(name) · \(tool.title)"
        case .project(let id):
            let sessions = store.sessions.filter { $0.projectID == id }
            let working = sessions.filter { $0.status == .working }.count
            let needsInput = sessions.filter { $0.status == .waitingForInput }.count
            return "\(sessions.count) sessions · \(working) working · \(needsInput) need input"
        case .session:
            // The session bar states this now, inside the workspace and next
            // to the terminal it describes. Repeating it in the subtitle put
            // the same four facts two points under the window title.
            return ""
        }
    }

    @ViewBuilder
    private var banners: some View {
        VStack(spacing: 0) {
            RelaunchToUpdateBanner()
            StartupWarningBanner(
                missingTools: startupCheck.warningItems(
                    chosenAgents: settingsViewModel.settings.sessionDefaults.hasChosenAgents
                        ? settingsViewModel.settings.sessionDefaults.enabledAgents
                        : nil
                ),
                isDismissed: $startupCheck.isDismissed
            )
            if let warning = store.lastOperationError {
                OperationErrorBanner(
                    message: warning,
                    actionTitle: warning.contains("Files & Folders") ? "Open Settings" : nil,
                    action: warning.contains("Files & Folders")
                        ? {
                            if let url = ProtectedFolderAccess.Denied.settingsURL {
                                NSWorkspace.shared.open(url)
                            }
                        }
                        : nil
                ) {
                    store.lastOperationError = nil
                }
            }
            if let session = store.selectedSession, let pullRequest = store.sharePromptPullRequest(for: session) {
                FlotillaBanner(
                    "PR #\(pullRequest) is open. Share this session so reviewers can see how it came together?",
                    style: .info,
                    actionTitle: "Share…",
                    action: { navigator.presentedSheet = .shareSession(session.id) },
                    dismissAction: { store.dismissSharePrompt(sessionID: session.id, pullRequest: pullRequest) }
                )
                .padding(.horizontal, FlotillaSpacing.medium)
                .padding(.vertical, FlotillaSpacing.small)
                .accessibilityIdentifier("SessionSharePrompt")
            }
        }
    }
}

/// The detail column with nothing to show: either a first run with no sessions
/// at all, or a fleet where none is selected. The first-run branch doubles as
/// onboarding — it names the three moves the app is built around and shows the
/// status signals the user will be reading from then on.
struct EmptyWorkspaceView: View {
    let hasSessions: Bool
    let onCreate: () -> Void

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var appeared = false

    var body: some View {
        Group {
            if hasSessions {
                selectPrompt
            } else {
                onboarding
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background {
            RadialGradient(
                colors: [FlotillaColors.accent.opacity(0.07), .clear],
                center: .center,
                startRadius: 0,
                endRadius: 460
            )
            .allowsHitTesting(false)
        }
        .flotillaLiquidSurface(FlotillaColors.canvas, glassTintOpacity: FlotillaGlassTint.detail)
        .opacity(appeared ? 1 : 0)
        .offset(y: appeared ? 0 : 10)
        .animation(reduceMotion ? nil : .smooth(duration: 0.5), value: appeared)
        .onAppear { appeared = true }
    }

    // MARK: First run

    private var onboarding: some View {
        VStack(spacing: FlotillaSpacing.xLarge) {
            FormationMark(reduceMotion: reduceMotion)

            VStack(spacing: FlotillaSpacing.small) {
                Text("Your agents, in formation")
                    .font(FlotillaTypography.display)
                    .foregroundStyle(FlotillaColors.textPrimary)
                Text("Run coding agents in parallel, each in its own worktree — and keep sight of every one.")
                    .font(FlotillaTypography.body)
                    .foregroundStyle(FlotillaColors.textSecondary)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 400)
            }

            workflowPanel

            VStack(spacing: FlotillaSpacing.medium) {
                Button("Launch First Session", action: onCreate)
                    .buttonStyle(.borderedProminent)
                    .tint(FlotillaColors.accent)
                    .controlSize(.large)
                ShortcutHintRow(hints: [("⌘N", "new session"), ("⌘K", "command palette")])
            }
        }
        .padding(FlotillaSpacing.xxLarge)
        .frame(maxWidth: 560)
    }

    private var workflowPanel: some View {
        VStack(spacing: 0) {
            WorkflowRow(
                icon: "terminal",
                title: "Launch an isolated session",
                detail: "Each agent works in its own git worktree, so parallel runs never step on each other."
            )
            Divider().overlay(FlotillaColors.separator)
            WorkflowRow(icon: "dot.radiowaves.up.forward", title: "Read the signals") {
                SignalLegend()
            }
            Divider().overlay(FlotillaColors.separator)
            WorkflowRow(
                icon: "arrow.left.arrow.right",
                title: "Move without losing context",
                detail: "Hand a session to another agent or jump between worktrees — history and state follow."
            )
        }
        .flotillaPanel()
    }

    // MARK: Fleet with no selection

    private var selectPrompt: some View {
        VStack(spacing: FlotillaSpacing.large) {
            Image(systemName: "sidebar.left")
                .font(.system(size: 34, weight: .light))
                .symbolRenderingMode(.hierarchical)
                .foregroundStyle(FlotillaColors.accent)
                .accessibilityHidden(true)
            VStack(spacing: FlotillaSpacing.small) {
                Text("Choose a session")
                    .font(FlotillaTypography.title)
                    .foregroundStyle(FlotillaColors.textPrimary)
                Text("Select an agent from the sidebar to open its live terminal and workspace.")
                    .font(FlotillaTypography.body)
                    .foregroundStyle(FlotillaColors.textSecondary)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 360)
            }
            VStack(spacing: FlotillaSpacing.medium) {
                Button("New Session", action: onCreate)
                    .buttonStyle(.borderedProminent)
                    .tint(FlotillaColors.accent)
                    .controlSize(.large)
                ShortcutHintRow(hints: [("⌘[", "previous"), ("⌘]", "next"), ("⌘K", "palette")])
            }
        }
        .padding(FlotillaSpacing.xxLarge)
    }
}

/// The app's mark in a soft accent medallion with a slow sonar ring — enough
/// life to read as "live fleet" without becoming a distraction.
private struct FormationMark: View {
    let reduceMotion: Bool

    var body: some View {
        ZStack {
            Circle()
                .fill(FlotillaColors.accent.opacity(0.10))
                .frame(width: 96, height: 96)
            sonarRing
            Image(systemName: "sailboat")
                .font(.system(size: 40, weight: .light))
                .symbolRenderingMode(.hierarchical)
                .foregroundStyle(FlotillaColors.accent)
        }
        .accessibilityHidden(true)
    }

    /// Read off the clock rather than driven by `.repeatForever`. A repeating
    /// animation never closes its transaction, so every geometry change made
    /// while it runs joins it and stays interpolating — the same trap
    /// `StatusBadge` documents, here with the whole screen caught in it: the
    /// panel's labels froze part-way through the entrance and the detail
    /// column laid out at a stale size. Binding the repeat to one property on
    /// the ring (the `SessionRow` beacon's fix) is not enough on this screen,
    /// because the ring's own position moves during the entrance and that
    /// move joins the endless transaction too — it leaves the ring stranded
    /// off the mark. A timeline sets each frame outright, which keeps the
    /// motion out of the layout system entirely.
    @ViewBuilder
    private var sonarRing: some View {
        if reduceMotion {
            ring.opacity(0.6)
        } else {
            TimelineView(.animation(minimumInterval: 1 / 30)) { context in
                let cycle = context.date.timeIntervalSinceReferenceDate
                    .truncatingRemainder(dividingBy: 2.4) / 2.4
                // Ease out, so the ring leaves the mark quickly and fades slowly.
                let progress = 1 - pow(1 - cycle, 3)
                ring
                    .scaleEffect(1 + 0.3 * progress)
                    .opacity(0.6 * (1 - progress))
            }
        }
    }

    private var ring: some View {
        Circle()
            .strokeBorder(FlotillaColors.accent.opacity(0.4), lineWidth: 1)
            .frame(width: 96, height: 96)
    }
}

private struct WorkflowRow<Accessory: View>: View {
    let icon: String
    let title: String
    var detail: String?
    @ViewBuilder var accessory: () -> Accessory

    var body: some View {
        HStack(alignment: .top, spacing: FlotillaSpacing.medium) {
            Image(systemName: icon)
                .font(.system(size: FlotillaIconSize.medium, weight: .medium))
                .foregroundStyle(FlotillaColors.accent)
                .frame(width: 34, height: 34)
                .background(
                    FlotillaColors.accent.opacity(0.12),
                    in: RoundedRectangle(cornerRadius: FlotillaRadius.control, style: .continuous)
                )
            VStack(alignment: .leading, spacing: FlotillaSpacing.xSmall) {
                Text(title)
                    .font(FlotillaTypography.callout.weight(.semibold))
                    .foregroundStyle(FlotillaColors.textPrimary)
                if let detail {
                    // No `.fixedSize(horizontal: false, vertical: true)` here.
                    // It ties the row's height to a width this centred column
                    // never resolves definitely, and AppKit then throws out of
                    // the window's layout pass — the geometry SwiftUI lands on
                    // asks for a constraint update while that pass is still
                    // running, which crashes the app the moment the empty
                    // workspace appears. The text wraps without it.
                    Text(detail)
                        .font(FlotillaTypography.caption)
                        .foregroundStyle(FlotillaColors.textSecondary)
                }
                accessory()
            }
            Spacer(minLength: 0)
        }
        .padding(FlotillaSpacing.large)
    }
}

extension WorkflowRow where Accessory == EmptyView {
    init(icon: String, title: String, detail: String?) {
        self.init(icon: icon, title: title, detail: detail, accessory: { EmptyView() })
    }
}

/// The three fleet signals, spelled out with their real status colours so the
/// legend the user sees here matches the dots on every session row.
private struct SignalLegend: View {
    private let signals: [(color: Color, label: String)] = [
        (FlotillaColors.statusWorking, "Working"),
        (FlotillaColors.statusWaitingForInput, "Needs input"),
        (FlotillaColors.statusReady, "Ready for review"),
    ]

    var body: some View {
        HStack(spacing: FlotillaSpacing.medium) {
            ForEach(signals, id: \.label) { signal in
                HStack(spacing: 5) {
                    Circle()
                        .fill(signal.color)
                        .frame(width: 7, height: 7)
                    Text(signal.label)
                        .font(FlotillaTypography.caption2)
                        .foregroundStyle(FlotillaColors.textSecondary)
                }
            }
        }
        .padding(.top, 2)
    }
}

private struct ShortcutHintRow: View {
    let hints: [(key: String, label: String)]

    var body: some View {
        HStack(spacing: FlotillaSpacing.medium) {
            ForEach(hints, id: \.key) { hint in
                HStack(spacing: 6) {
                    Text(hint.key)
                        .font(FlotillaTypography.caption2.monospaced())
                        .foregroundStyle(FlotillaColors.textSecondary)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(
                            FlotillaColors.surfaceElevated,
                            in: RoundedRectangle(cornerRadius: FlotillaRadius.control)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: FlotillaRadius.control)
                                .strokeBorder(FlotillaColors.separator, lineWidth: FlotillaBorderWidth.hairline)
                        )
                    Text(hint.label)
                        .font(FlotillaTypography.caption2)
                        .foregroundStyle(FlotillaColors.textTertiary)
                }
            }
        }
        .accessibilityHidden(true)
    }
}

struct OperationErrorBanner: View {
    let message: String
    var actionTitle: String? = nil
    var action: (() -> Void)? = nil
    let dismiss: () -> Void

    var body: some View {
        FlotillaBanner(
            message,
            style: .error,
            actionTitle: actionTitle,
            action: action,
            dismissAction: dismiss
        )
    }
}
