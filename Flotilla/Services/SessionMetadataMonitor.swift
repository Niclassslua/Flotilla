import Foundation
import os
import SessionKit

private let discoveryLogger = Logger(subsystem: "com.niclassslua.flotilla", category: "SessionDiscovery")

struct DiscoveredAgentSession: Identifiable, Sendable, Equatable {
    let id: String
    let title: String
    let workingDirectory: URL?
    let createdAt: Date?
    let lastActiveAt: Date?
    let agent: AgentKind
    let isCustomTitle: Bool

    init(
        id: String,
        title: String,
        workingDirectory: URL? = nil,
        createdAt: Date? = nil,
        lastActiveAt: Date? = nil,
        agent: AgentKind,
        isCustomTitle: Bool = false
    ) {
        self.id = id
        self.title = title
        self.workingDirectory = workingDirectory
        self.createdAt = createdAt
        self.lastActiveAt = lastActiveAt
        self.agent = agent
        self.isCustomTitle = isCustomTitle
    }
}

/// Owns background work for a session run; metadata is applied by AppStore.
@MainActor
final class SessionMetadataMonitor {
    struct Timing: Sendable {
        let burstDelays: [Duration]
        let steadyInterval: Duration
        let giveUpAfter: Duration
        let fallbackAfter: Duration
        let pollChunk: Duration

        init(
            burstDelays: [Duration] = [.seconds(1), .milliseconds(2500), .seconds(5), .seconds(9), .seconds(15), .seconds(25)],
            steadyInterval: Duration = .seconds(20),
            giveUpAfter: Duration = .seconds(1800),
            fallbackAfter: Duration = .seconds(180),
            pollChunk: Duration = .seconds(20)
        ) {
            self.burstDelays = burstDelays
            self.steadyInterval = steadyInterval
            self.giveUpAfter = giveUpAfter
            self.fallbackAfter = fallbackAfter
            self.pollChunk = pollChunk
        }
    }

    struct Dependencies {
        var discover: (@MainActor (Session) async -> DiscoveredAgentSession?)?
        var readDescriptor: @MainActor (URL, Duration) async -> AgentSelfReportDescriptor? = { path, timeout in
            await AgentSelfReportCoordinator.waitForDescriptor(at: path, timeout: timeout)
        }

        static func defaultDiscover(
            _ session: Session,
            supportDirectory: URL,
            launchStartedAt: Date?
        ) async -> DiscoveredAgentSession? {
            let since = RustCoreSessionLifecycle.discoverySince(
                createdAt: session.createdAt,
                launchStartedAt: launchStartedAt
            )
            if session.agent == .codexCLI,
               let descriptor = CompanionRuntimeDescriptor.read(
                session.id,
                support: supportDirectory
               ),
               descriptor.agent == .codexCLI,
               let found = try? await CodexAppServerAccess.latestSession(
                endpoint: descriptor.endpoint,
                workingDirectory: session.workingDirectory,
                since: since
               ) {
                discoveryLogger.debug("discovery path=codex_app_server agent=\(session.agent.rawValue, privacy: .public) session=\(session.id.uuidString, privacy: .public) id=\(found.id, privacy: .public)")
                return found
            }

            // Consolidated discovery (docs/rust-core-agents.md, P4):
            // IDs come from transcript discovery (creation time >= max(createdAt, launchStartedAt)
            // + exact cwd); titles are looked up by that exact ID.
            let agent = session.agent
            let knownID = session.agentSessionID
            let workingDirectory = session.workingDirectory
            let found = await Task.detached(priority: .utility) {
                RustCoreAgents.discoverSessionMetadata(
                    agent: agent,
                    knownSessionID: knownID,
                    workingDirectory: workingDirectory,
                    since: since
                )
            }.value
            guard let found else {
                discoveryLogger.debug("discovery path=none agent=\(session.agent.rawValue, privacy: .public) session=\(session.id.uuidString, privacy: .public)")
                return nil
            }

            discoveryLogger.debug("discovery path=core agent=\(session.agent.rawValue, privacy: .public) session=\(session.id.uuidString, privacy: .public) id=\(found.id, privacy: .public)")
            return DiscoveredAgentSession(
                id: found.id,
                title: found.title ?? "",
                workingDirectory: session.workingDirectory,
                lastActiveAt: nil,
                agent: session.agent,
                isCustomTitle: found.isCustomTitle
            )
        }
    }

    private let timing: Timing
    private let dependencies: Dependencies
    private let defaultSupportDirectory: URL
    private var discoveryTasks: [UUID: Task<Void, Never>] = [:]
    private var descriptorTasks: [UUID: Task<Void, Never>] = [:]
    private var generations: [UUID: UUID] = [:]

    init(
        timing: Timing = Timing(),
        dependencies: Dependencies = Dependencies(),
        supportDirectory: URL = TmuxSessionWrapping.defaultSupportDirectory()
    ) {
        self.timing = timing
        self.dependencies = dependencies
        self.defaultSupportDirectory = supportDirectory
    }

    deinit {
        for task in discoveryTasks.values { task.cancel() }
        for task in descriptorTasks.values { task.cancel() }
    }

    func generation(for id: UUID) -> UUID {
        if let generation = generations[id] { return generation }
        let generation = UUID()
        generations[id] = generation
        return generation
    }

    func isCurrent(_ generation: UUID, for id: UUID) -> Bool {
        !Task.isCancelled && generations[id] == generation
    }

    func discover(
        _ session: Session,
        supportDirectory: URL? = nil,
        launchStartedAt: Date? = nil
    ) async -> DiscoveredAgentSession? {
        if let custom = dependencies.discover {
            return await custom(session)
        }
        return await Dependencies.defaultDiscover(
            session,
            supportDirectory: supportDirectory ?? defaultSupportDirectory,
            launchStartedAt: launchStartedAt
        )
    }

    func startDiscovery(
        for id: UUID,
        isActive: @escaping @MainActor () -> Bool,
        shouldContinue: @escaping @MainActor () -> Bool = { true },
        refresh: @escaping @MainActor () async -> Void
    ) {
        discoveryTasks[id]?.cancel()
        let timing = timing
        discoveryTasks[id] = Task {
            var elapsed: Duration = .zero
            var burstIndex = 0
            while elapsed < timing.giveUpAfter {
                guard !Task.isCancelled, isActive(), shouldContinue() else { return }
                let delay = burstIndex < timing.burstDelays.count
                    ? timing.burstDelays[burstIndex] : timing.steadyInterval
                burstIndex += 1
                do { try await Task.sleep(for: delay) } catch { return }
                elapsed += delay
                guard !Task.isCancelled, isActive(), shouldContinue() else { return }
                await refresh()
            }
        }
    }

    func startSelfReport(
        for id: UUID, path: URL, wantsWorktree: Bool,
        exists: @escaping @MainActor () -> Bool,
        isActive: @escaping @MainActor () -> Bool,
        fallback: @escaping @MainActor () async -> WorktreeInfo?,
        apply: @escaping @MainActor (AgentSelfReportDescriptor, WorktreeInfo?) async -> Void
    ) {
        descriptorTasks[id]?.cancel()
        let timing = timing
        let read = dependencies.readDescriptor
        descriptorTasks[id] = Task {
            var elapsed: Duration = .zero
            var fallbackWorktree: WorktreeInfo?
            while elapsed < timing.giveUpAfter {
                let descriptor = await read(path, timing.pollChunk)
                guard !Task.isCancelled, exists() else { return }
                if let descriptor {
                    await apply(descriptor, fallbackWorktree)
                    return
                }
                elapsed += timing.pollChunk
                let active = isActive()
                if wantsWorktree, fallbackWorktree == nil, elapsed >= timing.fallbackAfter || !active {
                    fallbackWorktree = await fallback()
                }
                guard !Task.isCancelled, active else { return }
            }
        }
    }

    func cancel(_ id: UUID) {
        generations[id] = nil
        discoveryTasks.removeValue(forKey: id)?.cancel()
        descriptorTasks.removeValue(forKey: id)?.cancel()
    }

    func cancelAll() {
        for task in discoveryTasks.values { task.cancel() }
        for task in descriptorTasks.values { task.cancel() }
        discoveryTasks.removeAll()
        descriptorTasks.removeAll()
        generations.removeAll()
    }
}
