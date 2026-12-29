import Foundation
import FlotillaCore
import ProcessKit
import SessionKit

@MainActor
protocol CorePilotDriving: SessionProcessStarting {
    func attach(to store: AppStore)
    func refreshSnapshot(in store: AppStore) -> Bool
    func deliverMessage(_ text: String, to sessionID: UUID) async throws
    func process(for sessionID: UUID) -> PTYProcessProtocol?
    func createSession(
        title: String,
        goal: String,
        agent: SessionKit.AgentKind,
        model: String?,
        effort: SessionKit.AgentEffort?,
        initialMode: SessionKit.SessionMode,
        projectFolder: URL?,
        useNewWorktree: Bool,
        linkedIssue: IssueLink?,
        selectAfterCreating: Bool,
        in store: AppStore
    ) async -> UUID?
    func restartSession(sessionID: UUID, fresh: Bool, in store: AppStore) async
    func deleteSession(
        sessionID: UUID,
        deleteWorktree: Bool,
        deleteBranch: Bool,
        in store: AppStore
    ) async
    func saveProject(_ project: Project, in store: AppStore)
    func deleteProject(id: UUID, in store: AppStore)
    func saveSession(_ session: Session, in store: AppStore)
    func transitionSession(sessionID: UUID, to status: SessionKit.SessionStatus, in store: AppStore)
    func shutdown()
}

@MainActor
final class CorePilotDriver: CorePilotDriving {
    private let projection: CoreProjectionAdapter
    private weak var store: AppStore?
    private var processes: [UUID: CorePTYAdapter] = [:]

    init(projection: CoreProjectionAdapter) {
        self.projection = projection
    }

    func attach(to store: AppStore) {
        self.store = store
        projection.onEvent = { [weak self] envelope in
            self?.handleEvent(envelope)
        }

        do {
            try projection.send(.loadFleet)
            try projection.refreshSnapshot()
            store.applyCoreSnapshot(projects: projection.projects, sessions: projection.sessions)
        } catch {
            store.lastOperationError = "Rust Core failed to load fleet: \(error.localizedDescription)"
        }

        Task { [weak self, weak store] in
            guard let self, let store else { return }
            do {
                try await self.projection.sendRequired(.restoreAll)
                try self.projection.refreshSnapshot()
                store.applyCoreSnapshot(projects: self.projection.projects, sessions: self.projection.sessions)
            } catch {
                store.lastOperationError = "Rust Core restore failed: \(error.localizedDescription)"
            }
        }

        sendMutation(
            .enablePolling(home: FileManager.default.homeDirectoryForCurrentUser.path),
            in: store
        )
    }

    func process(for sessionID: UUID) -> PTYProcessProtocol? {
        processes[sessionID]
    }

    func refreshSnapshot(in store: AppStore) -> Bool {
        do {
            try projection.refreshSnapshot()
            store.applyCoreSnapshot(projects: projection.projects, sessions: projection.sessions)
            return true
        } catch {
            store.lastOperationError = "Session data could not be loaded: \(error.localizedDescription)"
            return false
        }
    }

    func deliverMessage(_ text: String, to sessionID: UUID) async throws {
        try await projection.sendRequired(.deliverMessage(sessionId: sessionID.uuidString, text: text))
    }

    func startSession(_ session: Session, deliverGoal: Bool) async throws {
        try await projection.sendRequired(.saveSession(session: CoreStoreBridge.toRecord(session)))
        try await projection.sendRequired(.startSession(
            sessionId: session.id.uuidString,
            cols: 120,
            rows: 36,
            reattaching: session.agentSessionID != nil && !deliverGoal,
            deliverGoal: deliverGoal
        ))
    }

    func terminate(sessionID: UUID, includingDetached: Bool) async -> Bool {
        do {
            try await projection.sendRequired(.stopSession(
                sessionId: sessionID.uuidString, includingDetached: includingDetached
            ))
            processes.removeValue(forKey: sessionID)?.terminate()
            return true
        } catch {
            store?.lastOperationError = error.localizedDescription
            return false
        }
    }

    func createSession(
        title: String,
        goal: String,
        agent: SessionKit.AgentKind,
        model: String?,
        effort: SessionKit.AgentEffort?,
        initialMode: SessionKit.SessionMode,
        projectFolder: URL?,
        useNewWorktree: Bool,
        linkedIssue: IssueLink?,
        selectAfterCreating: Bool,
        in store: AppStore
    ) async -> UUID? {
        store.lastCreationError = nil
        let sessionID = UUID()

        var projectID: UUID?
        let workingDirectory: URL
        if let projectFolder {
            do {
                try ProtectedFolderAccess.requireReadable(projectFolder)
            } catch {
                store.lastCreationError = error.localizedDescription
                return nil
            }
            if let existing = store.projects.first(where: { $0.rootPath.standardizedFileURL == projectFolder.standardizedFileURL }) {
                projectID = existing.id
            } else {
                let project = Project(
                    name: projectFolder.lastPathComponent,
                    rootPath: projectFolder
                )
                projectID = project.id
                do {
                    try await projection.sendRequired(.saveProject(project: CoreStoreBridge.toRecord(project)))
                } catch {
                    store.lastCreationError = error.localizedDescription
                    return nil
                }
            }
            workingDirectory = projectFolder
        } else {
            let generalDir = FileManager.default.homeDirectoryForCurrentUser
                .appendingPathComponent(".flotilla", isDirectory: true)
                .appendingPathComponent("general-session", isDirectory: true)
            try? FileManager.default.createDirectory(at: generalDir, withIntermediateDirectories: true)
            workingDirectory = generalDir
        }

        do {
            try await projection.sendRequired(.createSession(
                id: sessionID.uuidString,
                title: title,
                goal: goal,
                agent: agent.ffi,
                model: model,
                effort: effort.map(Self.ffiEffort),
                projectId: projectID?.uuidString,
                workingDirectory: workingDirectory.path,
                useNewWorktree: projectFolder != nil && useNewWorktree,
                branchName: nil,
                startingMode: initialMode == .act ? .act : .plan,
                autoStart: true,
                linkedIssue: linkedIssue.map {
                    CoreIssueLinkRecord(number: Int64($0.number), title: $0.title, url: $0.url.absoluteString)
                }
            ))
            try? projection.refreshSnapshot()
            store.applyCoreSnapshot(projects: projection.projects, sessions: projection.sessions)
            guard store.sessions.contains(where: { $0.id == sessionID }) else { return nil }
            if selectAfterCreating {
                store.selectedSessionID = sessionID
            }
            return sessionID
        } catch {
            store.lastCreationError = error.localizedDescription
            return nil
        }
    }

    func restartSession(sessionID: UUID, fresh: Bool, in store: AppStore) async {
        store.lastOperationError = nil
        processes.removeValue(forKey: sessionID)?.terminate()
        do {
            try await projection.sendRequired(.restartSession(sessionId: sessionID.uuidString, fresh: fresh))
            try? projection.refreshSnapshot()
            store.applyCoreSnapshot(projects: projection.projects, sessions: projection.sessions)
        } catch {
            store.lastOperationError = "Session could not be restarted: \(error.localizedDescription)"
        }
    }

    func deleteSession(
        sessionID: UUID,
        deleteWorktree: Bool,
        deleteBranch: Bool,
        in store: AppStore
    ) async {
        store.lastOperationError = nil
        processes.removeValue(forKey: sessionID)?.terminate()
        if store.selectedSessionID == sessionID {
            store.selectedSessionID = nil
        }
        do {
            try await projection.sendRequired(.deleteSession(
                sessionId: sessionID.uuidString,
                removeWorktree: deleteWorktree,
                deleteBranch: deleteBranch
            ))
            try? projection.refreshSnapshot()
            store.applyCoreSnapshot(projects: projection.projects, sessions: projection.sessions)
        } catch {
            store.lastOperationError = "The session could not be deleted: \(error.localizedDescription)"
        }
    }

    func saveProject(_ project: Project, in store: AppStore) {
        sendMutation(.saveProject(project: CoreStoreBridge.toRecord(project)), in: store)
    }

    func deleteProject(id: UUID, in store: AppStore) {
        sendMutation(.deleteProject(projectId: id.uuidString), in: store)
    }

    func saveSession(_ session: Session, in store: AppStore) {
        sendMutation(.saveSession(session: CoreStoreBridge.toRecord(session)), in: store)
    }

    func transitionSession(sessionID: UUID, to status: SessionKit.SessionStatus, in store: AppStore) {
        sendMutation(.transition(sessionId: sessionID.uuidString, to: Self.ffiStatus(status)), in: store)
    }

    private func sendMutation(_ command: Command, in store: AppStore) {
        projection.sendTracked(command) { [weak store] result in
            if case .failure(let error) = result {
                store?.lastOperationError = error.localizedDescription
            }
        }
    }

    func shutdown() {
        for (_, process) in processes {
            process.terminate()
        }
        processes.removeAll()
        projection.shutdown()
    }

    private func handleEvent(_ envelope: CoreEvent) {
        guard let store else { return }
        store.applyCoreSnapshot(projects: projection.projects, sessions: projection.sessions)

        switch envelope.event {
        case .sessionStarted(let sessionId, let tmuxSession):
            if let uuid = UUID(uuidString: sessionId), let tmuxSession {
                attachTerminal(for: uuid, tmuxSession: tmuxSession)
            }

        case .sessionRestored(let sessionId, _):
            if let uuid = UUID(uuidString: sessionId) {
                attachTerminal(for: uuid, tmuxSession: "flotilla-\(sessionId)")
            }

        case .statusChanged(let sessionId, let from, let to, _, let finished):
            if finished,
               to == .readyForReview,
               from != .readyForReview,
               let uuid = UUID(uuidString: sessionId),
               let session = store.sessions.first(where: { $0.id == uuid }) {
                store.onSessionFinished?(session)
            }

        case .sessionDeleted(let sessionId):
            if let uuid = UUID(uuidString: sessionId) {
                processes.removeValue(forKey: uuid)?.terminate()
            }

        case .processExited(let sessionId, let paneExit):
            guard let uuid = UUID(uuidString: sessionId) else { return }
            let exit: TmuxPaneExit?
            switch paneExit {
            case .status(let code): exit = .status(code)
            case .signal(let signal): exit = .signal(signal)
            case nil: exit = nil
            }
            store.applyCoreProcessExit(sessionID: uuid, exit: exit)
            if exit == nil {
                processes.removeValue(forKey: uuid)?.terminate()
            }

        case .operationFailed(let operation, _, let message):
            guard envelope.commandId == nil else { return }
            if operation == "create_session" {
                store.lastCreationError = message
            } else {
                store.lastOperationError = message
            }

        case .restoreRetryFreshRecommended(let sessionId):
            if let uuid = UUID(uuidString: sessionId) {
                store.unrestorableSessions.insert(uuid)
            }

        case .waitingNotificationRequested(let sessionId, _, _):
            if let uuid = UUID(uuidString: sessionId),
               let session = store.sessions.first(where: { $0.id == uuid }) {
                store.onWaitingNotification?(session)
            }

        case .fleetLoaded,
             .projectSaved,
             .projectDeleted,
             .sessionCreated,
             .metadataUpdated,
             .scrollbackCaptured,
             .transitionRefused,
             .commandCompleted:
            break
        }
    }

    private func attachTerminal(for sessionID: UUID, tmuxSession: String) {
        if let existing = processes[sessionID], existing.isRunning {
            return
        }
        guard let tmuxURL = PATHExecutableLocator().locate("tmux") else { return }
        let adapter = CorePTYAdapter(id: sessionID)
        adapter.terminationHandler = { [weak self, weak adapter] _ in
            Task { @MainActor [weak self, weak adapter] in
                guard let self, let adapter, self.processes[sessionID] === adapter else { return }
                self.processes.removeValue(forKey: sessionID)
            }
        }
        do {
            try adapter.start(
                executable: tmuxURL,
                // Apps opened from Finder have no LANG, so without `-u` tmux draws non-ASCII as `_`.
                arguments: ["-u"] + TmuxSessionWrapping.socketArguments() + ["attach-session", "-t", tmuxSession],
                environment: ["TERM": "xterm-256color"],
                workingDirectory: FileManager.default.temporaryDirectory,
                initialSize: PTYSize(cols: 120, rows: 36)
            )
            processes[sessionID] = adapter
        } catch {
            store?.lastOperationError = "Could not attach terminal for session: \(error.localizedDescription)"
        }
    }

    private static func ffiStatus(_ status: SessionKit.SessionStatus) -> FlotillaCore.SessionStatus {
        switch status {
        case .working: .working
        case .waitingForInput: .waitingForInput
        case .readyForReview: .readyForReview
        case .crashed: .crashed
        }
    }

    private static func ffiEffort(_ effort: SessionKit.AgentEffort) -> FlotillaCore.AgentEffort {
        switch effort {
        case .off: .off
        case .minimal: .minimal
        case .low: .low
        case .medium: .medium
        case .high: .high
        case .xhigh: .xhigh
        case .max: .max
        case .ultra: .ultra
        }
    }
}
