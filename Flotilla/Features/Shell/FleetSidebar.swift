import SwiftUI
import SessionKit
import DesignSystem

/// The navigator: search on top, then projects
/// with their sessions beneath them, then unassigned sessions, with a floating
/// New Session control over the list's lower-left corner.
///
/// Present in every scope. It used to appear only in the Sessions facet, so
/// the window's left edge reflowed on every scope switch and half the app's
/// destinations were unreachable without first changing mode.
struct SessionsSidebar: View {
    @Bindable var store: AppStore
    @Binding var selection: Set<SidebarItem>
    @Binding var searchText: String
    let onOpenSession: (UUID) -> Void
    let onRequestDelete: (UUID) -> Void
    let onCreateSession: () -> Void
    /// `nil` hides "New Session from Issue…" — no `gh` to list issues with.
    var onCreateSessionFromIssue: ((UUID) -> Void)? = nil
    /// Whether the grid is the current presentation, which is the only context
    /// where a row's grid-membership control means anything. It no longer
    /// changes what *clicking* a row does — see `SessionSidebarRow`.
    var gridMembership: GridMembership? = nil
    @State private var collapsedProjects: Set<UUID> = []

    var body: some View {
        VStack(spacing: 0) {
            // Search field at top of sidebar
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass")
                    .font(.system(size: 11))
                    .foregroundStyle(FlotillaColors.textSecondary)
                TextField("Search sessions…", text: $searchText)
                    .textFieldStyle(.plain)
                    .font(FlotillaTypography.caption)
                    .autocorrectionDisabled()
                    .textContentType(nil)
                    .accessibilityIdentifier(AXID.sidebarSearch.rawValue)
                if !searchText.isEmpty {
                    Button(action: { searchText = "" }) {
                        Image(systemName: "xmark.circle.fill")
                            .font(.system(size: 11))
                            .foregroundStyle(FlotillaColors.textSecondary)
                    }
                    .buttonStyle(.plain)
                }
                if store.projects.count > 1 {
                    Menu {
                        Button("Expand All") {
                            collapsedProjects.removeAll()
                            SidebarProjectCollapseState.save(collapsedProjects)
                        }
                        .accessibilityIdentifier(AXID.sidebarExpandAllProjects.rawValue)
                        Button("Collapse All") {
                            collapsedProjects = Set(store.projects.map(\.id))
                            SidebarProjectCollapseState.save(collapsedProjects)
                        }
                        .accessibilityIdentifier(AXID.sidebarCollapseAllProjects.rawValue)
                    } label: {
                        Image(systemName: "list.bullet.indent")
                            .font(.system(size: 11))
                            .foregroundStyle(FlotillaColors.textSecondary)
                    }
                    .menuStyle(.borderlessButton)
                    .fixedSize()
                }
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 6)
            .flotillaLiquidSurface(
                FlotillaColors.surfaceElevated.opacity(0.35),
                cornerRadius: 9,
                glassTintOpacity: FlotillaGlassTint.sidebar
            )
            .padding(.horizontal, 10)
            .padding(.top, 10)
            .padding(.bottom, 6)

            FleetSessionList(
                store: store,
                selection: $selection,
                searchText: searchText,
                onOpenSession: onOpenSession,
                onRequestDelete: onRequestDelete,
                onCreateSessionFromIssue: onCreateSessionFromIssue,
                gridMembership: gridMembership,
                collapsedProjects: $collapsedProjects
            )
            .onAppear { collapsedProjects = SidebarProjectCollapseState.load() }
            .overlay(alignment: .bottomLeading) {
                // The 36-point glass stays visually compact; its 44-point
                // frame preserves a comfortable pointer/accessibility target.
                newSessionFAB
            }
        }
        // Continues under the traffic lights: the window toolbar draws no
        // band of its own in glass mode (see `FlotillaShell`).
        .flotillaLiquidSurface(
            FlotillaColors.sidebar,
            glassTintOpacity: FlotillaGlassTint.sidebar,
            stableTintOpacity: 0.12,
            ignoresSafeAreaEdges: .top
        )
    }

    private var newSessionFAB: some View {
        Button(action: onCreateSession) {
            Color.clear
                .frame(width: 36, height: 36)
                .flotillaChromeCircle()
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        // Paint the symbol above the glass surface so it retains full contrast.
        .overlay {
            Image(systemName: "plus")
                .font(.system(size: 14, weight: .bold))
                .foregroundStyle(FlotillaColors.textPrimary)
                .allowsHitTesting(false)
                .accessibilityHidden(true)
        }
        .focusable(false)
        .focusEffectDisabled()
        .help("Create new session (⌘N)")
        .accessibilityLabel("New Session")
        .accessibilityIdentifier("NewSessionButton")
        .padding(.leading, 10)
        .padding(.bottom, 10)
    }
}

// MARK: - Navigator list

/// The split view's sidebar column, in every scope.
///
/// Three tiers in one list, so nothing is a mode: the fleet smart lists, then
/// each project as a selectable row with its sessions beneath it, then
/// unassigned sessions. Projects used to be plain `Section` headers — visible
/// but not selectable — which is why opening one meant leaving the sidebar
/// entirely and going through Home.
struct FleetSessionList: View {
    @Bindable var store: AppStore
    /// Native multi-select: a plain click, arrow key, or Shift/⌘-click
    /// range-selects through AppKit's own table-view handling, which is why
    /// rows no longer need a click-consuming `Button` (see
    /// `SessionSidebarRow`). `FlotillaShell.handleSidebarSelectionChange`
    /// folds a single-tag result back into `navigator.selection`; a
    /// multi-tag result is a batch selection that leaves the detail column
    /// alone.
    @Binding var selection: Set<SidebarItem>
    let searchText: String
    let onOpenSession: (UUID) -> Void
    /// Asks the host to put up the delete confirmation. The list does not
    /// delete anything itself — the sheet is owned by `FlotillaShell`, so
    /// every entry point into deletion shares one confirmation flow.
    let onRequestDelete: (UUID) -> Void
    var onCreateSessionFromIssue: ((UUID) -> Void)? = nil
    /// Non-nil while the grid is the current presentation, enabling each row's
    /// explicit membership control. It no longer changes what clicking a row
    /// does: a click opens a session in every presentation.
    var gridMembership: GridMembership? = nil
    @Binding var collapsedProjects: Set<UUID>
    @State private var editingIconProject: Project? = nil
    @Environment(\.workspaceNavigator) private var navigator

    private var filtered: SidebarFilterResult {
        // ponytail: local Swift filtering for now. Future: replace with
        // `store.rustFleetService.searchFleet()` when Rust core exposes FFI.
        // Upgrade path: transform SearchResult matches back to SidebarFilterResult.
        store.sidebarFilter(matching: searchText)
    }

    private var isSearching: Bool {
        !searchText.trimmingCharacters(in: .whitespaces).isEmpty
    }

    var body: some View {
        List(selection: $selection) {
            if filtered.projects.isEmpty && filtered.generalSessions.isEmpty {
                Text(isSearching ? "No matches" : "No sessions yet")
                    .foregroundStyle(.secondary)
            }

            ForEach(filtered.projects) { project in
                let projectSessions = filtered.sessionsByProject[project.id] ?? []
                let isCollapsed = collapsedProjects.contains(project.id)
                // No header: the project's own row is the header, and unlike a
                // `Section` header it can be selected to open the workspace.
                // Its own chevron button toggles collapse without touching
                // the row's selection tag.
                Section {
                    ProjectHeaderRow(
                        project: project,
                        isSelected: selection.contains(.project(project.id)),
                        isCollapsed: isCollapsed,
                        sessionCount: projectSessions.count,
                        onToggleCollapse: { toggleCollapsed(project.id) }
                    )
                    .contentShape(Rectangle())
                    .tag(SidebarItem.project(project.id))
                    .listRowInsets(EdgeInsets())
                    .listRowBackground(Color.clear)
                    .background(ListSelectionHighlightSuppressor(isSuppressed: true))
                    // `.contain`, or the identifier lands on the collapse
                    // chevron too and clicks meant for the row toggle it.
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier(AXID.sidebarProjectRow.rawValue + project.name)
                    .contextMenu {
                        if let onCreateSessionFromIssue {
                            Button("New Session from Issue…") {
                                onCreateSessionFromIssue(project.id)
                            }
                            Divider()
                        }
                        Button("Import Shared Session…") {
                            navigator.presentedSheet = .sharedSessions(projectID: project.id)
                        }
                        .accessibilityIdentifier("ProjectRow-\(project.name)-ImportShared")
                        Toggle("Collaborative Project", isOn: Binding(
                            get: { project.isCollaborative },
                            set: { store.setProjectCollaborative(id: project.id, $0) }
                        ))
                        .help("Offer to share a session when its pull request opens")
                        .accessibilityIdentifier("ProjectRow-\(project.name)-Collaborative")
                        Divider()
                        Button("Change Icon & Color…") {
                            editingIconProject = project
                        }
                        Menu("Accent Color") {
                            Button("Auto / Default") {
                                store.updateProjectAccentColor(id: project.id, accentColor: nil)
                            }
                            Divider()
                            ForEach(ProjectIconPickerSheet.presetAccentColors) { preset in
                                Button {
                                    store.updateProjectAccentColor(id: project.id, accentColor: preset.hex)
                                } label: {
                                    HStack {
                                        Text(preset.name)
                                        if isCurrentAccent(project: project, hex: preset.hex) {
                                            Image(systemName: "checkmark")
                                        }
                                    }
                                }
                            }
                        }
                        if project.icon != nil {
                            Button("Remove Icon") {
                                store.updateProjectIcon(id: project.id, icon: nil)
                            }
                        }
                        Divider()
                        Button("Reveal in Finder") {
                            NSWorkspace.shared.selectFile(nil, inFileViewerRootedAtPath: project.rootPath.path)
                        }
                    }

                    if !isCollapsed {
                        ForEach(projectSessions) { session in
                            sessionRow(session)
                        }
                    }
                }
            }

            if !filtered.generalSessions.isEmpty {
                Section("General") {
                    ForEach(filtered.generalSessions) { session in
                        sessionRow(session)
                    }
                }
            }
        }
        .listStyle(.sidebar)
        .scrollContentBackground(.hidden)
        .background(Color.clear)
        .accessibilityIdentifier(AXID.sidebarList.rawValue)
        // While the grid is up a single click toggles membership (see
        // `FlotillaShell.handleSidebarSelectionChange`), so double-click is
        // what still opens the session. The table's own double-click action,
        // not a `TapGesture` on the row: a row gesture competes with the
        // click that drives List selection. Menus stay on the rows.
        .contextMenu(forSelectionType: SidebarItem.self, menu: { _ in }, primaryAction: { items in
            guard let gridMembership, items.count == 1, case .session(let id)? = items.first else { return }
            // Undo the toggle the first click of the pair just made.
            gridMembership.onToggle(id)
            onOpenSession(id)
        })
        // Finder/Mail-standard: Delete/Backspace acts on whatever's
        // selected. Only wired for a single selected session for now — a
        // multi-row selection has no batch-delete confirmation sheet yet.
        .onDeleteCommand {
            guard selection.count == 1, case .session(let id)? = selection.first else { return }
            onRequestDelete(id)
        }
        .sheet(item: $editingIconProject) { project in
            ProjectIconPickerSheet(
                project: project,
                onSave: { newIcon, newAccent in
                    store.updateProjectIdentity(id: project.id, icon: newIcon, accentColor: newAccent)
                },
                onDismiss: {
                    editingIconProject = nil
                }
            )
        }
    }

    private func isCurrentAccent(project: Project, hex: String) -> Bool {
        guard let current = project.accentColor else { return false }
        let c1 = current.trimmingCharacters(in: CharacterSet(charactersIn: "#")).uppercased()
        let c2 = hex.trimmingCharacters(in: CharacterSet(charactersIn: "#")).uppercased()
        return c1 == c2
    }

    private func sessionRow(_ session: Session) -> some View {
        SessionSidebarRow(
            session: session,
            isSelected: selection.contains(.session(session.id)),
            store: store,
            onOpenSession: onOpenSession,
            onRequestDelete: onRequestDelete,
            gridMembership: gridMembership
        )
    }

    private func toggleCollapsed(_ id: UUID) {
        if collapsedProjects.contains(id) { collapsedProjects.remove(id) } else { collapsedProjects.insert(id) }
        SidebarProjectCollapseState.save(collapsedProjects)
    }
}

/// Persists which sidebar project sections are folded away. Absent means
/// expanded, so a project created after this was last saved starts open.
enum SidebarProjectCollapseState {
    private static let defaultsKey = "sidebar.collapsedProjects"

    static func load(defaults: UserDefaults = .standard) -> Set<UUID> {
        let strings = defaults.stringArray(forKey: defaultsKey) ?? []
        return Set(strings.compactMap(UUID.init))
    }

    static func save(_ ids: Set<UUID>, defaults: UserDefaults = .standard) {
        defaults.set(ids.map(\.uuidString), forKey: defaultsKey)
    }
}

// MARK: - Navigator row

/// A project's line in the navigator, and the header for the sessions beneath
/// it.
///
/// A 16pt mark and a 12pt title once sat over 13pt session titles and their
/// 28pt provider tiles, so the group read as smaller than the things inside it. Home draws its project cards at 38pt
/// beside an 18pt title; this is the same identity at navigator scale.
private struct ProjectHeaderRow: View {
    @Environment(\.appearsActive) private var appearsActive
    let project: Project
    let isSelected: Bool
    let isCollapsed: Bool
    let sessionCount: Int
    let onToggleCollapse: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            // Its own `Button`, so it consumes the click instead of selecting
            // the row — collapsing a project must not navigate to it.
            Button(action: onToggleCollapse) {
                Image(systemName: "chevron.right")
                    .font(.system(size: 9, weight: .bold))
                    .rotationEffect(.degrees(isCollapsed ? 0 : 90))
                    .frame(width: 10)
                    .foregroundStyle(FlotillaColors.textTertiary)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(isCollapsed ? "Expand \(project.name)" : "Collapse \(project.name)")
            .accessibilityIdentifier(AXID.sidebarProjectCollapseToggle(project.name))

            ProjectMark(project: project, size: 20)

            Text(project.name)
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(FlotillaColors.textPrimary)
                .lineLimit(1)
                .truncationMode(.middle)

            Spacer(minLength: 4)
            Text(sessionCount, format: .number)
                .font(.system(size: 10, weight: .medium))
                .foregroundStyle(FlotillaColors.textTertiary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 10)
        .padding(.vertical, 11)
        // AppKit's highlight is suppressed (see
        // `ListSelectionHighlightSuppressor`), so the row draws its own.
        .background {
            if isSelected {
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .fill(SidebarSelectionFill.color(appearsActive: appearsActive))
                    .padding(.horizontal, 6)
                    .padding(.vertical, 3)
            }
        }
    }
}

/// Grid membership, exposed to a row as an explicit control rather than by
/// overloading the click.
///
/// This used to be `GridSidebarSelection`, and while the grid was on screen it
/// silently changed what clicking a row *meant* — same rows, same gesture,
/// opposite outcome, switched by unlabelled state. Membership is now its own
/// affordance, and a click opens a session in every presentation.
struct GridMembership {
    let memberIDs: Set<UUID>
    let onToggle: (UUID) -> Void
}

// MARK: - Shared search filtering

/// A project stays visible if its name matches `query` or at least one of
/// its sessions does; in the latter case only the matching sessions are
/// kept under it so results stay dense instead of showing whole projects.
struct SidebarFilterResult {
    let projects: [Project]
    let sessionsByProject: [UUID: [Session]]
    let generalSessions: [Session]
}

extension AppStore {
    func sidebarFilter(matching rawQuery: String) -> SidebarFilterResult {
        let query = rawQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else {
            return SidebarFilterResult(
                projects: projects,
                sessionsByProject: Dictionary(grouping: sessions.filter { $0.projectID != nil }) { $0.projectID! },
                generalSessions: sessions.filter { $0.projectID == nil }
            )
        }
        let matchingProjects = projects.filter { $0.name.localizedCaseInsensitiveContains(query) }
        let matchingProjectIDs = Set(matchingProjects.map(\.id))

        let matchingSessions = sessions.filter {
            $0.title.localizedCaseInsensitiveContains(query) ||
            $0.goal.localizedCaseInsensitiveContains(query) ||
            ($0.worktree?.branchName.localizedCaseInsensitiveContains(query) ?? false)
        }

        var sessionsByProject: [UUID: [Session]] = [:]
        for session in matchingSessions {
            if let pid = session.projectID {
                sessionsByProject[pid, default: []].append(session)
            }
        }
        for project in projects where matchingProjectIDs.contains(project.id) && sessionsByProject[project.id] == nil {
            sessionsByProject[project.id] = sessions(for: project)
        }

        let resultProjects = projects.filter { sessionsByProject.keys.contains($0.id) }
        let generalSessions = matchingSessions.filter { $0.projectID == nil }

        return SidebarFilterResult(
            projects: resultProjects,
            sessionsByProject: sessionsByProject,
            generalSessions: generalSessions
        )
    }
}

// MARK: - Session row component

struct SessionSidebarRow: View {
    @Environment(\.appearsActive) private var appearsActive
    @Environment(\.workspaceNavigator) private var navigator
    let session: Session
    /// Whether this row is the item `navigator.selection` currently has
    /// open, from `FleetSessionList`'s `Set` membership check.
    let isSelected: Bool
    let store: AppStore
    let onOpenSession: (UUID) -> Void
    let onRequestDelete: (UUID) -> Void
    var gridMembership: GridMembership? = nil

    @State private var isHovering = false

    private var isGridMember: Bool {
        gridMembership?.memberIDs.contains(session.id) ?? false
    }

    /// Branch and worktree path, abbreviated with `~` the way every other Mac
    /// app shows a home-relative location.
    private var locationDescription: String {
        let path = (session.worktree?.worktreePath ?? session.workingDirectory)
            .path
            .replacingOccurrences(
                of: FileManager.default.homeDirectoryForCurrentUser.path,
                with: "~"
            )
        guard let branch = session.worktree?.branchName else { return path }
        return "\(BranchNaming.displayName(for: branch))\n\(path)"
    }

    /// AppKit's highlight is suppressed, so this rounded fill is the only
    /// selection chrome, active or not.
    private var rowFill: Color {
        if isSelected { return SidebarSelectionFill.color(appearsActive: appearsActive) }
        if isHovering { return FlotillaColors.textPrimary.opacity(0.07) }
        return .clear
    }

    var body: some View {
        SessionCard(
            session: session,
            variant: .row,
            diffStatStore: store.diffStatStore,
            activityStore: nil,
            ci: store.ciStatusStore.snapshot(for: session.id),
            isSelected: isSelected,
            onTap: { onOpenSession(session.id) },
            onDelete: { onRequestDelete(session.id) },
            onRestart: { Task { await store.restartSession(sessionID: session.id) } },
            onRevealInFinder: { },
            onCopyPath: { },
            onCopyBranch: { },
            terminal: { EmptyView() }
        )
        // Inner padding: breathing room *inside* the border.
        .padding(.horizontal, 12)
        .padding(.vertical, 1)
        .background {
            RoundedRectangle(cornerRadius: 7, style: .continuous)
                .fill(rowFill)
        }
        // Membership is drawn on the row's own chrome rather than added to its
        // contents: a border, with a checkmark straddling the corner. Nothing
        // is inserted into the row's layout, so the dense list keeps its
        // rhythm and non-members are completely unmarked.
        .overlay {
            if isGridMember {
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .strokeBorder(FlotillaColors.accent.opacity(0.8), lineWidth: 1.5)
            }
        }
        .overlay(alignment: .topTrailing) {
            if isGridMember {
                Image(systemName: "checkmark.circle.fill")
                    .font(.system(size: 11, weight: .bold))
                    .foregroundStyle(FlotillaColors.accent)
                    // A ring in the sidebar colour so the glyph reads as
                    // sitting *on* the border rather than beside it. Held
                    // inside the frame rather than offset out of it — with no
                    // horizontal padding left, anything outside gets clipped.
                    .background(FlotillaColors.sidebar, in: Circle())
                    .padding(.top, -5)
                    .padding(.trailing, 4)
                    .accessibilityHidden(true)
            }
        }
        // The gap between rows. Applied after the background and overlays —
        // before them it just grows the bordered box instead of separating one
        // box from the next.
        .padding(.vertical, 1)
        .accessibilityLabel(isGridMember ? "\(session.title), in grid" : session.title)
        // The worktree path, which is otherwise only in the delete sheet and
        // behind right-click → Copy Path. Costs no screen space, so it does
        // not have to compete with the branch and agent already in the window
        // subtitle.
        .help(locationDescription)
        .animation(.easeOut(duration: 0.1), value: isHovering)
        .onHover { isHovering = $0 }
        .listRowInsets(EdgeInsets())
        // Clear cells so the column surface shows through; rows paint their
        // own selection fill.
        .listRowBackground(Color.clear)
        .background(ListSelectionHighlightSuppressor(isSuppressed: true))
        .modifier(SwipeToDeleteSession(
            accessibilityID: "SessionRow-\(session.title)-SwipeDelete",
            onConfirm: { onRequestDelete(session.id) }
        ))
        .tag(SidebarItem.session(session.id))
        .accessibilityIdentifier(AXID.sessionRow(session.title))
        .contextMenu {
            Button("Open Session") {
                onOpenSession(session.id)
            }
            if let gridMembership {
                Button(isGridMember ? "Remove from Grid" : "Add to Grid") {
                    gridMembership.onToggle(session.id)
                }
            }
            Divider()
            Button("Restart Session") {
                Task { await store.restartSession(sessionID: session.id) }
            }
            .accessibilityIdentifier("Restart Session")
            Button("Reveal in Finder") {
                let path = session.worktree?.worktreePath ?? session.workingDirectory
                NSWorkspace.shared.activateFileViewerSelecting([path])
            }
            Button("Copy Path") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString((session.worktree?.worktreePath ?? session.workingDirectory).path, forType: .string)
            }
            Button("Copy Branch") {
                if let branch = session.worktree?.branchName {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(branch, forType: .string)
                }
            }
            Divider()
            shareMenuItems
            Divider()
            Button("Delete Session…", role: .destructive) {
                onRequestDelete(session.id)
            }
            .accessibilityIdentifier("SessionRow-\(session.title)-DeleteMenuItem")
        }
    }

    /// Share Session… is disabled with the reason as its help text rather
    /// than hidden, so it is discoverable on sessions that can't be shared.
    @ViewBuilder
    private var shareMenuItems: some View {
        let unavailable = store.shareUnavailableReason(for: session)
        Button(session.share == nil ? "Share Session…" : "Update Share…") {
            navigator.presentedSheet = .shareSession(session.id)
        }
        .disabled(unavailable != nil)
        .help(unavailable ?? "Publish this session to its repository for a teammate")
        .accessibilityIdentifier("SessionRow-\(session.title)-Share")
        if let share = session.share {
            Button("Copy Share Ref") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(share.refName, forType: .string)
            }
            Button("Unshare") {
                Task {
                    do {
                        try await store.unshareSession(sessionID: session.id)
                    } catch {
                        store.lastOperationError = "Unshare failed: \(error.localizedDescription)"
                    }
                }
            }
            .accessibilityIdentifier("SessionRow-\(session.title)-Unshare")
        }
    }
}

/// The rounded selection every sidebar row draws for itself.
enum SidebarSelectionFill {
    static func color(appearsActive: Bool) -> Color {
        appearsActive ? FlotillaColors.surfaceElevated : FlotillaColors.surfaceElevated.opacity(0.55)
    }
}

/// Turns AppKit's own selection highlight off on the `NSTableView` behind the
/// sidebar `List`, whose rows draw their selection themselves.
///
/// There's no SwiftUI API for this. Leaving the highlight uncovered shows
/// AppKit's full-width gray band behind the row whenever the window is
/// inactive; covering it with an opaque `listRowBackground` fights the
/// translucent column surface.
struct ListSelectionHighlightSuppressor: NSViewRepresentable {
    let isSuppressed: Bool

    func makeNSView(context: Context) -> ProbeView {
        ProbeView()
    }

    func updateNSView(_ nsView: ProbeView, context: Context) {
        nsView.isSuppressed = isSuppressed
    }

    final class ProbeView: NSView {
        var isSuppressed = false {
            didSet { if oldValue != isSuppressed { apply() } }
        }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            apply()
        }

        private func apply() {
            var view = superview
            while let current = view, !(current is NSTableView) { view = current.superview }
            guard let table = view as? NSTableView else { return }
            // `.sourceList` is what `.listStyle(.sidebar)` itself installs.
            let style: NSTableView.SelectionHighlightStyle = isSuppressed ? .none : .sourceList
            if table.selectionHighlightStyle != style { table.selectionHighlightStyle = style }
        }
    }
}

private struct SwipeToDeleteSession: ViewModifier {
    let accessibilityID: String
    let onConfirm: () -> Void

    func body(content: Content) -> some View {
        content.swipeActions(edge: .trailing, allowsFullSwipe: true) {
            Button(role: .destructive, action: onConfirm) {
                Label("Delete", systemImage: "trash")
            }
            .accessibilityIdentifier(accessibilityID)
        }
    }
}
