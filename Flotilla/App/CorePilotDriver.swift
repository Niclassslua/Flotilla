import Foundation
import FlotillaCore
import ProcessKit
import SessionKit

@MainActor
protocol CorePilotDriving: AnyObject {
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
        selectAfterCreating: Bool,
        in store: AppStore
    ) async -> UUID?
    func restartSession(sessionID: UUID, in store: AppStore) async
    func deleteSession(
        sessionID: UUID,
        deleteWorktree: Bool,
        deleteBranch: Bool,
        in store: AppStore
    ) async
    func shutdown()
}

@MainActor
final class CorePilotDriver: CorePilotDriving {
    private let projection: CoreProjectionAdapter
    private weak var store: AppStore?
    private var processes: [UUID: CorePTYAdapter] = [:]
    private var pollTask: Task<Void, Never>?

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
                _ = try await self.projection.sendTracked(.restoreAll)
                try self.projection.refreshSnapshot()
                store.applyCoreSnapshot(projects: self.projection.projects, sessions: self.projection.sessions)
            } catch {
                store.lastOperationError = "Rust Core restore failed: \(error.localizedDescription)"
            }
        }

        pollTask = Task { [weak self, weak store] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(500))
                guard let self, let store, !Task.isCancelled, self.projection.isAvailable else { break }
                for session in store.sessions where session.status != .crashed {
                    let id = session.id.uuidString
                    try? self.projection.send(.pollHooks(sessionId: id))
                    try? self.projection.send(.pollScreen(sessionId: id))
                    if session.agentSessionID == nil {
                        try? self.projection.send(.discoverMetadata(
                            sessionId: id,
                            home: FileManager.default.homeDirectoryForCurrentUser.path,
                            antigravityBrain: nil,
                            allowCli: false
                        ))
                    }
                }
            }
        }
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
        guard let process = processes[sessionID], process.isRunning else {
            throw NSError(
                domain: "com.niclassslua.flotilla.core",
                code: 1,
                userInfo: [NSLocalizedDescriptionKey: "The agent isn't running."]
            )
        }
        process.send(input: Data((text + "\r").utf8))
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
                _ = try? await projection.sendTracked(.saveProject(project: CoreStoreBridge.toRecord(project)))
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
            let succeeded = try await projection.sendTracked(.createSession(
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
                autoStart: true
            ))
            try? projection.refreshSnapshot()
            store.applyCoreSnapshot(projects: projection.projects, sessions: projection.sessions)
            guard succeeded, store.sessions.contains(where: { $0.id == sessionID }) else {
                return nil
            }
            if selectAfterCreating {
                store.selectedSessionID = sessionID
            }
            return sessionID
        } catch {
            store.lastCreationError = error.localizedDescription
            return nil
        }
    }

    func restartSession(sessionID: UUID, in store: AppStore) async {
        store.lastOperationError = nil
        processes.removeValue(forKey: sessionID)?.terminate()
        do {
            _ = try await projection.sendTracked(.restartSession(sessionId: sessionID.uuidString, fresh: false))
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
            _ = try await projection.sendTracked(.deleteSession(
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

    func shutdown() {
        pollTask?.cancel()
        pollTask = nil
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
            if let uuid = UUID(uuidString: sessionId) {
                attachTerminal(for: uuid, tmuxSession: tmuxSession)
            }

        case .sessionRestored(let sessionId, _):
            if let uuid = UUID(uuidString: sessionId) {
                attachTerminal(for: uuid, tmuxSession: "flotilla-\(sessionId)")
            }

        case .statusChanged(let sessionId, let from, let to, _):
            if to == .readyForReview,
               from != .readyForReview,
               let uuid = UUID(uuidString: sessionId),
               let session = store.sessions.first(where: { $0.id == uuid }) {
                store.onSessionFinished?(session)
            }

        case .sessionDeleted(let sessionId):
            if let uuid = UUID(uuidString: sessionId) {
                processes.removeValue(forKey: uuid)?.terminate()
            }

        case .operationFailed(let operation, _, let message):
            if operation == "create_session" {
                store.lastCreationError = message
            } else {
                store.lastOperationError = message
            }

        case .fleetLoaded,
             .projectSaved,
             .projectDeleted,
             .sessionCreated,
             .metadataUpdated,
             .scrollbackCaptured,
             .transitionRefused,
             .waitingNotificationRequested,
             .restoreRetryFreshRecommended,
             .commandCompleted:
            break
        }
    }

    private func attachTerminal(for sessionID: UUID, tmuxSession: String?) {
        if let existing = processes[sessionID], existing.isRunning {
            return
        }
        guard let tmuxURL = PATHExecutableLocator().locate("tmux") else { return }
        let targetSession = tmuxSession ?? "flotilla-\(sessionID.uuidString)"
        let adapter = CorePTYAdapter(id: sessionID)
        adapter.terminationHandler = { [weak self] code in
            Task { @MainActor [weak self] in
                guard let self, self.projection.isAvailable else { return }
                self.processes.removeValue(forKey: sessionID)
                try? self.projection.send(.processExited(
                    sessionId: sessionID.uuidString,
                    exitCode: code,
                    screenText: nil
                ))
            }
        }
        do {
            try adapter.start(
                executable: tmuxURL,
                arguments: TmuxSessionWrapping.socketArguments() + ["attach-session", "-t", targetSession],
                environment: [:],
                workingDirectory: FileManager.default.temporaryDirectory,
                initialSize: PTYSize(cols: 120, rows: 36)
            )
            processes[sessionID] = adapter
        } catch {
            store?.lastOperationError = "Could not attach terminal for session: \(error.localizedDescription)"
        }
    }

    private static func ffiEffort(_ effort: SessionKit.AgentEffort) -> FlotillaCore.AgentEffort {
        switch effort {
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
