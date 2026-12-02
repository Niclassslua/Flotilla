import Foundation
import Observation
import UserNotifications
import os
import SessionKit
import ProcessKit
import HooksKit

/// Wires one `SessionScreenMonitor` and one Rust `RustHookTailer` per running
/// session to the app's `AppStore` (status updates) and a
/// `NotificationDispatching` (macOS notifications), via `WaitingNotificationGate`
/// so a notification fires only on the transition into waiting.
@Observable
@MainActor
final class HookCoordinator {
    private let store: AppStore
    let screenReader: any SessionScreenReading
    private let dispatcher: NotificationDispatching
    private let notificationsEnabled: @MainActor () -> Bool
    private let hookSupportDirectory: URL
    private var monitors: [UUID: SessionScreenMonitor] = [:]
    private var hookTailers: [UUID: RustHookTailer] = [:]
    private var hookTasks: [UUID: Task<Void, Never>] = [:]
    private var codexStatusObservers: [UUID: CodexAppServerStatusObserver] = [:]
    private var gates: [UUID: WaitingNotificationGate] = [:]
    private var arbiters: [UUID: SessionStatusObservationArbiter] = [:]
    private var tasks: [UUID: Task<Void, Never>] = [:]

    /// Surfaced in the UI (behind an always-mounted, near-invisible label)
    /// so a UI test can observe that a notification fired without needing
    /// to inspect the real, out-of-process system Notification Center.
    private(set) var lastNotifiedSessionTitle: String?

    init(
        store: AppStore,
        screenReader: any SessionScreenReading,
        dispatcher: NotificationDispatching = SystemNotificationDispatcher(),
        requestsAuthorization: Bool = true,
        isConfiguredToNotify: (@MainActor () -> Bool)? = nil,
        notificationsEnabled: @escaping @MainActor () -> Bool = { true },
        hookSupportDirectory: URL = TmuxSessionWrapping.defaultSupportDirectory()
    ) {
        self.store = store
        self.screenReader = screenReader
        self.dispatcher = dispatcher
        self.notificationsEnabled = notificationsEnabled
        self.hookSupportDirectory = hookSupportDirectory
        store.onAgentChanged = { [weak self] sessionID in
            self?.resync(sessionID: sessionID)
        }
        let shouldObserve = !ProcessInfo.processInfo.environment.keys.contains("UI_TESTING")
            || ProcessInfo.processInfo.environment["UI_TESTING_SIMULATE_WAITING_SESSION"] != nil
        if shouldObserve {
            store.onHooksPrepared = { [weak self] sessionID, tailStart in
                self?.armHookTailer(sessionID: sessionID, tailStart: tailStart)
            }
        }
        let shouldRequestAuth = isConfiguredToNotify?() ?? notificationsEnabled()
        if requestsAuthorization, shouldRequestAuth, ProcessInfo.processInfo.environment["UI_TESTING"] != "1" {
            Task { await Self.requestAuthorizationIfUndetermined() }
        }
        if shouldObserve {
            observeAll()
        }
    }

    static func requestAuthorizationIfUndetermined() async {
        guard ProcessInfo.processInfo.environment["UI_TESTING"] != "1" else { return }
        let center = UNUserNotificationCenter.current()
        guard await center.notificationSettings().authorizationStatus == .notDetermined else { return }
        do {
            _ = try await center.requestAuthorization(options: [.alert, .sound])
        } catch {
            Logger(subsystem: "com.niclassslua.flotilla", category: "notifications")
                .error("Notification authorization failed: \(error.localizedDescription)")
        }
    }

    /// Starts watching any session that isn't being watched yet — safe to
    /// call again whenever the session list changes.
    func observeAll() {
        guard store.corePilot == nil else { return }
        let activeIDs = Set(store.sessions.map(\.id))
        let trackedIDs = Set(monitors.keys).union(hookTailers.keys)
        for sessionID in trackedIDs where !activeIDs.contains(sessionID) || (store.process(for: sessionID) == nil && !store.isLaunching(sessionID)) {
            stopObservation(for: sessionID)
        }
        for session in store.sessions where store.process(for: session.id) != nil {
            observe(sessionID: session.id)
        }
    }

    func resync(sessionID: UUID) {
        stopObservation(for: sessionID)
        observe(sessionID: sessionID)
    }

    private func stopObservation(for sessionID: UUID) {
        monitors[sessionID]?.stop()
        hookTailers[sessionID]?.stop()
        codexStatusObservers[sessionID]?.stop()
        tasks[sessionID]?.cancel()
        hookTasks[sessionID]?.cancel()
        monitors[sessionID] = nil
        hookTailers[sessionID] = nil
        codexStatusObservers[sessionID] = nil
        tasks[sessionID] = nil
        hookTasks[sessionID] = nil
        gates[sessionID] = nil
        arbiters[sessionID] = nil
    }

    private func ensureGateAndArbiter(for session: Session) -> WaitingNotificationGate {
        if let existing = gates[session.id] {
            if arbiters[session.id] == nil {
                arbiters[session.id] = SessionStatusObservationArbiter(sessionHasProgressed: session.status != nil)
            }
            return existing
        }
        let gate = WaitingNotificationGate()
        gates[session.id] = gate
        arbiters[session.id] = SessionStatusObservationArbiter(sessionHasProgressed: session.status != nil)
        return gate
    }

    /// Arms and starts the Rust hook tailer before the provider process launches,
    /// using the exact start offset returned by `RustCoreHooks.prepareHooks` (B11).
    private func armHookTailer(sessionID: UUID, tailStart: RustHookTailStart) {
        guard let session = store.sessions.first(where: { $0.id == sessionID }),
              RustCoreHooks.supportsHooks(for: session.agent) else { return }

        hookTailers[sessionID]?.stop()
        hookTasks[sessionID]?.cancel()
        hookTailers[sessionID] = nil
        hookTasks[sessionID] = nil

        let gate = ensureGateAndArbiter(for: session)
        let tailer = RustHookTailer(
            filePath: RustCoreHooks.eventFilePath(for: sessionID, supportDirectory: hookSupportDirectory),
            agent: session.agent,
            start: tailStart
        )
        hookTailers[sessionID] = tailer
        hookTasks[sessionID] = Task { [weak self] in
            tailer.start()
            await withTaskGroup(of: Void.self) { group in
                group.addTask {
                    for await status in tailer.observationStream {
                        let observation = SessionStatusObservation(
                            status.status,
                            waitingReason: status.waitingReason,
                            cause: status.cause
                        )
                        await self?.handle(
                            observation: observation,
                            source: .hook,
                            sessionID: sessionID,
                            gate: gate
                        )
                    }
                }
                group.addTask {
                    for await event in tailer.permissionRequestStream {
                        await self?.recordPermissionRequest(event, sessionID: sessionID)
                    }
                }
                group.addTask {
                    for await event in tailer.sessionIdentityStream {
                        await self?.store.adoptAgentSessionID(
                            event.nativeSessionID,
                            forSessionID: sessionID
                        )
                    }
                }
            }
        }
    }

    private func observe(sessionID: UUID) {
        guard monitors[sessionID] == nil else { return }
        guard let session = store.sessions.first(where: { $0.id == sessionID }) else { return }

        let monitor = SessionScreenMonitor(
            sessionID: sessionID,
            reader: screenReader,
            agent: session.agent
        )
        let gate = ensureGateAndArbiter(for: session)
        monitors[sessionID] = monitor

        if hookTailers[sessionID] == nil && RustCoreHooks.supportsHooks(for: session.agent) {
            armHookTailer(sessionID: sessionID, tailStart: store.hookTailStart(for: sessionID))
        }

        var codexObserver: CodexAppServerStatusObserver?
        if session.agent == .codexCLI,
           let descriptor = CompanionRuntimeDescriptor.read(sessionID, support: hookSupportDirectory),
           descriptor.agent == .codexCLI {
            let observer = CodexAppServerStatusObserver(session: session, endpoint: descriptor.endpoint)
            observer.onThreadID = { [weak self] id in
                self?.store.adoptAgentSessionID(id, forSessionID: sessionID)
            }
            codexStatusObservers[sessionID] = observer
            codexObserver = observer
        }

        tasks[sessionID] = Task { [weak self] in
            monitor.start()
            codexObserver?.start()
            await withTaskGroup(of: Void.self) { group in
                group.addTask {
                    for await observation in monitor.observationStream {
                        await self?.handle(
                            observation: observation,
                            source: .screen,
                            sessionID: sessionID,
                            gate: gate
                        )
                    }
                }
                if let codexObserver {
                    group.addTask {
                        for await observation in codexObserver.observationStream {
                            await self?.handle(
                                observation: observation,
                                source: .appServer,
                                sessionID: sessionID,
                                gate: gate
                            )
                        }
                    }
                }
            }
        }
    }

    private func handle(
        observation: SessionStatusObservation,
        source: SessionStatusObservationArbiter.Source,
        sessionID: UUID,
        gate: WaitingNotificationGate
    ) async {
        if source == .screen,
           observation.suggestsAgentExit,
           await store.confirmAgentExit(sessionID: sessionID) {
            return
        }
        var arbiter = arbiters[sessionID] ?? SessionStatusObservationArbiter()
        let accepted = arbiter.accept(observation, from: source)
        let sourceLabel: String
        switch source {
        case .hook: sourceLabel = "hook"
        case .appServer: sourceLabel = "Codex app-server"
        case .screen: sourceLabel = "screen"
        }
        let session = store.sessions.first(where: { $0.id == sessionID })
        let sessionTitle = session?.title ?? "untitled"
        let agentLabel = session?.agent.displayName ?? "unknown"
        let currentStatus = SessionStatusTrace.describe(
            session?.status, session?.waitingReason
        )
        let rejectionReason = accepted == nil
            ? (arbiter.lastRejectionCause ?? "arbiter declined it")
            : nil
        SessionStatusTrace.observed(
            sessionID: sessionID,
            title: sessionTitle,
            agent: agentLabel,
            currentStatus: currentStatus,
            source: sourceLabel,
            observation: observation.debugDescription,
            accepted: accepted != nil,
            rejectionReason: rejectionReason
        )
        arbiters[sessionID] = arbiter
        guard let accepted else { return }

        let shouldNotify = gate.shouldNotify(for: accepted.status)
        store.applyObservedStatus(
            accepted.status,
            waitingReason: accepted.waitingReason,
            origin: .observation(source: sourceLabel, cause: accepted.cause),
            toSessionID: sessionID
        )
        await store.syncAgentTitle(forSessionID: sessionID)
        if shouldNotify,
           notificationsEnabled(),
           let session = store.sessions.first(where: { $0.id == sessionID }) {
            lastNotifiedSessionTitle = session.title
            await dispatcher.notifyWaitingForInput(sessionTitle: session.title, sessionID: sessionID)
        }
    }

    private func recordPermissionRequest(_ event: RustHookPermissionRequest, sessionID: UUID) async {
        let pattern = PermissionPattern.normalize(event: event)
        try? store.permissionLogStore.record(
            sessionID: sessionID.uuidString,
            agent: event.agent.rawValue,
            tool: event.toolName,
            pattern: pattern,
            at: event.timestamp
        )
    }
}
