import Foundation
import Observation
import SessionKit

public enum CoreProjectionError: LocalizedError, Equatable, Sendable {
    case unavailable
    case commandFailed(String)

    public var errorDescription: String? {
        switch self {
        case .unavailable: "The Rust Core worker is unavailable."
        case .commandFailed(let message): message
        }
    }
}

/// Read-only `@MainActor` projection over `flotilla-core`'s `Core` worker.
///
/// Subscribes to `Core` events via `EventSink` -> `AsyncStream<CoreEvent>` and
/// translates `CoreSessionRecord` / `CoreProjectRecord` values into `SessionKit`
/// domain models.
///
/// - Important: `EventSink.onEvent` executes synchronously on the `flotilla-core`
///   worker thread and must only enqueue events onto the `AsyncStream`. It must
///   never call `Core.fleetSnapshot()`, `Core.sessionsSnapshot()`,
///   `Core.sessionSnapshot(sessionId:)`, or `Core.shutdown()`.
@Observable
@MainActor
public final class CoreProjectionAdapter {
    private final class SinkAdapter: EventSink {
        private let continuation: AsyncStream<CoreEvent>.Continuation

        init(continuation: AsyncStream<CoreEvent>.Continuation) {
            self.continuation = continuation
        }

        func onEvent(event: CoreEvent) {
            continuation.yield(event)
        }
    }

    public private(set) var projects: [SessionKit.Project] = []
    public private(set) var sessions: [SessionKit.Session] = []
    public private(set) var isAvailable: Bool = true
    public private(set) var lastAppliedSeq: UInt64 = 0

    public var onEvent: (@MainActor (CoreEvent) -> Void)?

    private let core: Core
    private let continuation: AsyncStream<CoreEvent>.Continuation
    private var eventTask: Task<Void, Never>?
    private struct PendingCommand {
        var failure: String?
        let completion: @MainActor (Result<Void, Error>) -> Void
    }

    private var pendingCommands: [String: PendingCommand] = [:]

    public convenience init() {
        try! self.init { sink in
            Core(sink: sink)
        }
    }

    public convenience init(config: CoreConfig) throws {
        try self.init { sink in
            try Core.withConfig(config: config, sink: sink)
        }
    }

    public init(coreFactory: (EventSink) throws -> Core) throws {
        var capturedContinuation: AsyncStream<CoreEvent>.Continuation!
        let stream = AsyncStream<CoreEvent> { continuation in
            capturedContinuation = continuation
        }
        self.continuation = capturedContinuation
        let sink = SinkAdapter(continuation: capturedContinuation)
        self.core = try coreFactory(sink)

        self.eventTask = Task { @MainActor [weak self] in
            for await envelope in stream {
                guard let self, !Task.isCancelled else { break }
                self.apply(envelope)
            }
        }
    }

    deinit {
        continuation.finish()
    }

    /// Sends an untracked command to the `Core` worker.
    /// Throws `CoreProjectionError.unavailable` if `Core` has already shut down.
    @discardableResult
    public func send(_ command: Command) throws -> Bool {
        guard isAvailable else {
            throw CoreProjectionError.unavailable
        }
        guard core.send(command: command) else {
            markUnavailable()
            throw CoreProjectionError.unavailable
        }
        return true
    }

    /// Sends a correlated command and awaits `Event.commandCompleted`.
    /// Returns `true` if the command completed without `OperationFailed` or `TransitionRefused`.
    @discardableResult
    public func sendTracked(_ command: Command) async throws -> Bool {
        do {
            try await sendRequired(command)
            return true
        } catch CoreProjectionError.commandFailed {
            return false
        }
    }

    /// Throws the correlated operation error if Core rejected the command.
    public func sendRequired(_ command: Command) async throws {
        try await withCheckedThrowingContinuation { continuation in
            sendTracked(command) { continuation.resume(with: $0) }
        }
    }

    /// Enqueues immediately so synchronous callers preserve command ordering.
    public func sendTracked(
        _ command: Command,
        completion: @escaping @MainActor (Result<Void, Error>) -> Void
    ) {
        guard isAvailable else {
            completion(.failure(CoreProjectionError.unavailable))
            return
        }
        let commandID = UUID().uuidString
        pendingCommands[commandID] = PendingCommand(completion: completion)
        if !core.sendTracked(commandId: commandID, command: command) {
            markUnavailable()
        }
    }

    /// Atomically bootstraps or refreshes `projects` and `sessions` from `Core.fleetSnapshot()`.
    /// Updates `lastAppliedSeq` to `snapshot.version` so any older queued events are ignored.
    public func refreshSnapshot() throws {
        guard isAvailable else {
            throw CoreProjectionError.unavailable
        }
        do {
            let snapshot = try core.fleetSnapshot()
            projects = snapshot.projects.compactMap(CoreStoreBridge.toDomain)
            sessions = snapshot.sessions.compactMap(CoreStoreBridge.toDomain)
            lastAppliedSeq = max(lastAppliedSeq, snapshot.version)
        } catch let error as CoreError where error == .Unavailable {
            markUnavailable()
            throw CoreProjectionError.unavailable
        }
    }

    /// Fetches a single session snapshot from `Core`.
    /// Throws `CoreProjectionError.unavailable` after `shutdown()`.
    public func sessionSnapshot(id: UUID) throws -> SessionKit.Session? {
        guard isAvailable else {
            throw CoreProjectionError.unavailable
        }
        do {
            return try core.sessionSnapshot(sessionId: id.uuidString)
                .flatMap(CoreStoreBridge.toDomain)
        } catch let error as CoreError where error == .Unavailable {
            markUnavailable()
            throw CoreProjectionError.unavailable
        }
    }

    /// Shuts down the `Core` worker and finishes the event stream.
    public func shutdown() {
        guard isAvailable else { return }
        markUnavailable()
        continuation.finish()
        eventTask?.cancel()
        eventTask = nil
        core.shutdown()
    }

    private func markUnavailable() {
        isAvailable = false
        let pending = pendingCommands
        pendingCommands.removeAll()
        for command in pending.values {
            command.completion(.failure(CoreProjectionError.unavailable))
        }
    }

    private func apply(_ envelope: CoreEvent) {
        if let commandID = envelope.commandId {
            switch envelope.event {
            case .operationFailed(_, _, let message):
                if pendingCommands[commandID]?.failure == nil {
                    pendingCommands[commandID]?.failure = message
                }
            case .transitionRefused:
                pendingCommands[commandID]?.failure = "The session status transition was refused."
            case .commandCompleted(_, let succeeded):
                if let pending = pendingCommands.removeValue(forKey: commandID) {
                    if succeeded {
                        pending.completion(.success(()))
                    } else {
                        pending.completion(.failure(CoreProjectionError.commandFailed(
                            pending.failure ?? "The Rust Core command failed."
                        )))
                    }
                }
            default:
                break
            }
        }

        // Ignore events already covered by an atomic FleetSnapshot.
        guard envelope.seq > lastAppliedSeq else {
            onEvent?(envelope)
            return
        }
        lastAppliedSeq = envelope.seq

        switch envelope.event {
        case .projectSaved(let record):
            if let project = CoreStoreBridge.toDomain(record) {
                if let index = projects.firstIndex(where: { $0.id == project.id }) {
                    projects[index] = project
                } else {
                    projects.append(project)
                }
            }

        case .projectDeleted(let projectId):
            if let id = UUID(uuidString: projectId) {
                projects.removeAll { $0.id == id }
            }

        case .sessionCreated(let record):
            if let session = CoreStoreBridge.toDomain(record) {
                if let index = sessions.firstIndex(where: { $0.id == session.id }) {
                    sessions[index] = session
                } else {
                    sessions.append(session)
                }
            }

        case .statusChanged(let sessionId, _, let to, let waitingReason, _):
            if let id = UUID(uuidString: sessionId),
               let index = sessions.firstIndex(where: { $0.id == id }) {
                sessions[index].status = to.swift
                sessions[index].waitingReason = to.swift == .waitingForInput ? waitingReason?.swift : nil
            }

        case .metadataUpdated(let sessionId, let agentSessionId, let title):
            if let id = UUID(uuidString: sessionId),
               let index = sessions.firstIndex(where: { $0.id == id }) {
                sessions[index].agentSessionID = agentSessionId
                sessions[index].title = title
            }

        case .sessionDeleted(let sessionId):
            if let id = UUID(uuidString: sessionId) {
                sessions.removeAll { $0.id == id }
            }

        case .fleetLoaded,
             .sessionStarted,
             .sessionRestored,
             .scrollbackCaptured,
             .processExited,
             .transitionRefused,
             .waitingNotificationRequested,
             .restoreRetryFreshRecommended,
             .operationFailed,
             .commandCompleted:
            break
        }

        onEvent?(envelope)
    }
}


extension Command {
    public static func startSession(sessionId: String, cols: UInt16, rows: UInt16, reattaching: Bool) -> Self {
        .startSession(sessionId: sessionId, cols: cols, rows: rows, reattaching: reattaching, deliverGoal: true)
    }

    /// Source-compatible constructor for callers creating a session without an issue.
    public static func createSession(
        id: String?, title: String, goal: String, agent: AgentKind, model: String?,
        effort: AgentEffort?, projectId: String?, workingDirectory: String,
        useNewWorktree: Bool, branchName: String?, startingMode: SessionMode, autoStart: Bool
    ) -> Self {
        .createSession(
            id: id, title: title, goal: goal, agent: agent, model: model,
            effort: effort, projectId: projectId, workingDirectory: workingDirectory,
            useNewWorktree: useNewWorktree, branchName: branchName, startingMode: startingMode,
            autoStart: autoStart, linkedIssue: nil
        )
    }
}
