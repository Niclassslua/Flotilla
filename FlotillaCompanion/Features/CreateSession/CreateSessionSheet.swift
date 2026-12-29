import SwiftUI
import SessionKit
import DesignSystem
import CompanionKit

/// Same fields and defaults as the Mac's create-session flow.
struct CreateSessionSheet: View {
    let macID: MacHost.ID
    let onCreated: (CompanionSession.ID) -> Void

    @Environment(CompanionStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @FocusState private var isGoalFocused: Bool

    @State private var goal = ""
    @State private var projectID: UUID?
    @State private var agent: AgentKind = .claudeCode
    @State private var model = ""
    @State private var effort: AgentEffort?
    @State private var createWorktree = true
    @State private var fetchFirst = true
    @State private var mode: SessionMode = .act
    @State private var isCreating = false

    var body: some View {
        let catalog = store.catalog(on: macID)
        NavigationStack {
            Form {
                Section {
                    TextField("Describe the outcome…", text: $goal, axis: .vertical)
                        .lineLimit(3...8)
                        .focused($isGoalFocused)
                        .accessibilityIdentifier("CreateSession.GoalField")
                    if agent.supportsPlanMode {
                        HStack {
                            SessionModeToggle(mode: $mode, accessibilityIdentifier: "CreateSession.ModePicker")
                            Spacer()
                            if SessionMode.suggestsPlanCommand(in: goal) {
                                Button("/plan") { mode = .plan; goal = "" }
                                    .font(.subheadline)
                                    .foregroundStyle(FlotillaColors.accent)
                                    .accessibilityIdentifier("CreateSession.Command.Plan")
                            }
                        }
                    }
                } footer: {
                    if agent.supportsPlanMode {
                        Text(mode == .plan ? mode.explanation : "Type /plan to plan before making changes.")
                    }
                }

                Section("Workspace") {
                    Picker("Project", selection: $projectID) {
                        Label {
                            Text("General")
                        } icon: {
                            ProjectMark(title: "General", systemImage: "tray.full", size: 20)
                        }
                        .tag(UUID?.none)
                        ForEach(store.projects(on: macID)) { project in
                            Label {
                                Text(project.name)
                            } icon: {
                                ProjectMark(
                                    title: project.name,
                                    icon: project.icon,
                                    accentColor: project.accentColor,
                                    size: 20
                                )
                            }
                            .tag(Optional(project.id))
                        }
                    }
                    if projectID != nil {
                        Toggle("New worktree", isOn: $createWorktree.animation())
                            .tint(.green)
                        if createWorktree {
                            Toggle("Fetch first", isOn: $fetchFirst)
                                .tint(.green)
                        }
                    }
                }

                AgentModelEffortControls(agent: $agent, model: $model, effort: $effort, catalog: catalog, agents: AgentKind.allCases.filter { catalog.entries[$0] != nil })
            }
            .tint(FlotillaColors.accent)
            .navigationTitle("New Session")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", systemImage: "xmark") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(action: create) {
                        if isCreating {
                            ProgressView()
                                .controlSize(.small)
                                .frame(width: 20, height: 20)
                        } else {
                            Image(systemName: "arrow.up")
                                .frame(width: 20, height: 20)
                        }
                    }
                        .accessibilityLabel(isCreating ? "Creating session" : "Create session")
                        .accessibilityIdentifier("CreateSession.CreateButton")
                        .companionGlassButtonStyle(prominent: true)
                        .tint(FlotillaColors.accent)
                        .disabled(isCreating || goal.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || !store.isActionable(macID: macID))
                }
            }
            .onAppear {
                isGoalFocused = true
                applyRememberedChoice(for: projectID)
            }
            .onChange(of: projectID) { _, newValue in applyRememberedChoice(for: newValue) }
            .onChange(of: catalog) { applyRememberedChoice(for: projectID) }
            .onChange(of: agent) { _, newValue in
                if !newValue.supportsPlanMode { mode = .act }
            }
            .onChange(of: goal) { _, newValue in
                if agent.supportsPlanMode, SessionMode.planCommandGoal(in: newValue) != nil,
                   newValue.trimmingCharacters(in: .whitespacesAndNewlines) != "/plan" {
                    mode = .plan
                }
            }
        }
        .presentationDetents([.large])
    }

    private func applyRememberedChoice(for project: UUID?) {
        let catalog = store.catalog(on: macID)
        if let choice = store.rememberedChoice(for: project), catalog.entries[choice.agent] != nil {
            agent = choice.agent
            model = choice.model
            effort = choice.effort
        } else if model.isEmpty || catalog.entries[agent] == nil {
            if catalog.entries[agent] == nil {
                agent = AgentKind.allCases.first { catalog.entries[$0] != nil } ?? .claudeCode
            }
            let entry = store.catalog(on: macID).entry(for: agent)
            model = entry.defaultModel
            effort = entry.defaultEffort
        }
    }

    private func create() {
        isCreating = true
        // The Mac refuses Plan mode for an agent without one; better than
        // starting a session that may edit files after a typed /plan.
        let asksForPlan = SessionMode.suggestsPlanCommand(in: goal) || SessionMode.planCommandGoal(in: goal) != nil
        let request = NewSessionRequest(
            goal: goal.trimmingCharacters(in: .whitespacesAndNewlines),
            projectID: projectID,
            agent: agent,
            model: model,
            effort: agent.supportsEffortSelection ? effort : nil,
            initialMode: !agent.supportsPlanMode && asksForPlan ? .plan : mode,
            createWorktree: projectID != nil && createWorktree,
            fetchFirst: fetchFirst
        )
        Task {
            if let id = await store.createSession(request, on: macID) {
                dismiss()
                onCreated(id)
            }
            isCreating = false
        }
    }
}

/// Moves a session to another agent, carrying its conversation. The Mac picks
/// the new agent's default model and effort (docs/companion.md, A18).
struct HandoffSheet: View {
    let session: CompanionSession
    let macID: MacHost.ID

    @Environment(CompanionStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var agent: AgentKind
    @State private var note = ""
    @State private var isConfirming = false
    @State private var isHandingOff = false

    init(session: CompanionSession, macID: MacHost.ID) {
        self.session = session
        self.macID = macID
        _agent = State(initialValue: session.handoffTargets.first ?? session.agent)
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    HStack(spacing: 10) {
                        ProviderLogo(agent: session.agent).frame(width: 20, height: 20)
                        Image(systemName: "arrow.right").foregroundStyle(FlotillaColors.textTertiary)
                        ProviderLogo(agent: agent).frame(width: 20, height: 20)
                        Text("\(session.agent.displayName) → \(agent.displayName)")
                            .font(.subheadline)
                    }
                } footer: {
                    Text("The conversation moves to the new agent, which starts with its default model and effort. The session keeps its project and worktree.")
                }

                Section("Hand off to") {
                    Picker("Agent", selection: $agent) {
                        ForEach(session.handoffTargets) { target in
                            Label {
                                Text(target.displayName)
                            } icon: {
                                ProviderLogo(agent: target).frame(width: 18, height: 18)
                            }
                            .tag(target)
                        }
                    }
                    .pickerStyle(.inline)
                    .labelsHidden()
                }

                Section("Reason (optional)") {
                    TextField("Why hand off?", text: $note, axis: .vertical)
                        .lineLimit(2...4)
                }
            }
            .tint(FlotillaColors.accent)
            .navigationTitle("Hand Off")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", systemImage: "xmark") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Hand Off") { isConfirming = true }
                        .companionGlassButtonStyle(prominent: true)
                        .tint(FlotillaColors.accent)
                        .disabled(isHandingOff || session.handoffTargets.isEmpty || !store.isActionable(sessionID: session.id))
                }
            }
            .confirmationDialog("Hand off to \(agent.displayName)?", isPresented: $isConfirming, titleVisibility: .visible) {
                Button("Hand Off") {
                    isHandingOff = true
                    Task {
                        let entry = store.catalog(on: macID).entry(for: agent)
                        if await store.handoff(session.id, HandoffRequest(agent: agent, model: entry.defaultModel, effort: entry.defaultEffort, note: note)) {
                            dismiss()
                        }
                        isHandingOff = false
                    }
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("\(session.agent.displayName) stops and \(agent.displayName) continues from the same conversation.")
            }
        }
        .presentationDetents([.medium, .large])
    }
}

#Preview("Create") {
    CreateSessionSheet(macID: MockFixtures.MacID.studio) { _ in }
        .environment(CompanionStore(data: MockCompanionDataSource()))
        .preferredColorScheme(.dark)
}
