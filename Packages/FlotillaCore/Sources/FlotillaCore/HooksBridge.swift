import Foundation
import SessionKit

public struct CoreHookStatusObservation: Equatable, Sendable {
    public let status: SessionKit.SessionStatus
    public let waitingReason: SessionKit.SessionWaitingReason?
    public let cause: String

    public init(status: SessionKit.SessionStatus, waitingReason: SessionKit.SessionWaitingReason?, cause: String) {
        self.status = status
        self.waitingReason = status == .waitingForInput ? waitingReason : nil
        self.cause = cause
    }
}

public struct CoreHookPermissionRequest: Equatable, Sendable {
    public let agent: SessionKit.AgentKind
    public let toolName: String
    public let primaryArgument: String?
    public let timestamp: Date

    public init(
        agent: SessionKit.AgentKind,
        toolName: String,
        primaryArgument: String?,
        timestamp: Date = .now
    ) {
        self.agent = agent
        self.toolName = toolName
        self.primaryArgument = primaryArgument
        self.timestamp = timestamp
    }
}

public struct CoreHookSessionIdentity: Equatable, Sendable {
    public let agent: SessionKit.AgentKind
    public let nativeSessionID: String
    public let source: String?

    public init(agent: SessionKit.AgentKind, nativeSessionID: String, source: String?) {
        self.agent = agent
        self.nativeSessionID = nativeSessionID
        self.source = source
    }
}

public struct CoreHookLine: Equatable, Sendable {
    public let status: CoreHookStatusObservation?
    public let permission: CoreHookPermissionRequest?
    public let identity: CoreHookSessionIdentity?

    init(_ ffi: HookLine) {
        self.status = ffi.status.map {
            CoreHookStatusObservation(
                status: SessionKit.SessionStatus($0.status),
                waitingReason: SessionKit.SessionWaitingReason($0.waitingReason),
                cause: $0.cause
            )
        }
        self.permission = ffi.permission.map {
            CoreHookPermissionRequest(
                agent: $0.agent.swift,
                toolName: $0.toolName,
                primaryArgument: $0.primaryArgument
            )
        }
        self.identity = ffi.identity.map {
            CoreHookSessionIdentity(
                agent: $0.agent.swift,
                nativeSessionID: $0.nativeSessionId,
                source: $0.source
            )
        }
    }
}

public struct CoreHookTailStart: Equatable, Sendable {
    public let offset: UInt64
    public let fileIdentity: UInt64?

    public init(offset: UInt64 = 0, fileIdentity: UInt64? = nil) {
        self.offset = offset
        self.fileIdentity = fileIdentity
    }

    var ffi: HookTailStart {
        HookTailStart(offset: offset, fileIdentity: fileIdentity)
    }

    init(_ ffi: HookTailStart) {
        self.offset = ffi.offset
        self.fileIdentity = ffi.fileIdentity
    }
}

public struct CoreHookGlobalConfigPaths: Equatable, Sendable {
    public var antigravityGlobalHooksFile: URL?
    public var cursorGlobalHooksFile: URL?
    public var openCodeGlobalPluginsDirectory: URL?

    public init(
        antigravityGlobalHooksFile: URL? = nil,
        cursorGlobalHooksFile: URL? = nil,
        openCodeGlobalPluginsDirectory: URL? = nil
    ) {
        self.antigravityGlobalHooksFile = antigravityGlobalHooksFile
        self.cursorGlobalHooksFile = cursorGlobalHooksFile
        self.openCodeGlobalPluginsDirectory = openCodeGlobalPluginsDirectory
    }

    var ffi: HookGlobalConfigPaths {
        HookGlobalConfigPaths(
            antigravityGlobalHooksFile: antigravityGlobalHooksFile?.path,
            cursorGlobalHooksFile: cursorGlobalHooksFile?.path,
            opencodeGlobalPluginsDir: openCodeGlobalPluginsDirectory?.path
        )
    }
}

public struct CorePrepareHooksResult: Equatable, Sendable {
    public let succeeded: Bool
    public let tailStart: CoreHookTailStart
}

public struct CoreSessionStatusObservation: Equatable, Sendable {
    public let status: SessionKit.SessionStatus
    public let waitingReason: SessionKit.SessionWaitingReason?
    public let cause: String
    public let suggestsAgentExit: Bool
    public let endsTurn: Bool
}

public struct CoreScreenObservation: Equatable, Sendable {
    public let status: SessionKit.SessionStatus
    public let waitingReason: SessionKit.SessionWaitingReason?
    public let cause: String
    public let suggestsAgentExit: Bool
    public let endsTurn: Bool
}

public final class CoreSessionStatusArbiter: @unchecked Sendable {
    private let core: FlotillaCore.CoreSessionStatusArbiter

    public var lastRejectionCause: String? {
        core.lastRejectionCause
    }

    public init(sessionHasProgressed: Bool = false) {
        core = FlotillaCore.CoreSessionStatusArbiter(sessionHasProgressed: sessionHasProgressed)
    }

    public func accept(_ observation: CoreSessionStatusObservation, source: CoreSessionObservationSource) -> CoreSessionStatusObservation? {
        let coreObs = FlotillaCore.ScreenObservation(
            status: observation.status == .working ? .working : observation.status == .waitingForInput ? .waitingForInput : observation.status == .readyForReview ? .readyForReview : .crashed,
            waitingReason: observation.waitingReason.map { r in
                switch r {
                case .permission: return .permission
                case .question: return .question
                case .planApproval: return .planApproval
                }
            },
            cause: observation.cause,
            suggestsAgentExit: observation.suggestsAgentExit,
            endsTurn: observation.endsTurn
        )
        guard let result = core.accept(coreObs, source: source) else { return nil }
        return CoreSessionStatusObservation(
            status: SessionKit.SessionStatus(rawValue: result.status.rawValue)!,
            waitingReason: result.waitingReason.map { SessionKit.SessionWaitingReason(rawValue: $0.rawValue)! },
            cause: result.cause,
            suggestsAgentExit: result.suggestsAgentExit,
            endsTurn: result.endsTurn
        )
    }
}

public enum CoreCursorDialog: Equatable, Sendable {
    case approval(question: String, subject: String, canAlwaysAllow: Bool)
    case plan(path: String?)
    case typing

    public static func parse(_ screen: String) -> CoreCursorDialog? {
        guard let parsed = FlotillaCore.parseCursorDialog(screen: screen) else { return nil }
        switch parsed {
        case let .approval(question, subject, canAlwaysAllow):
            return .approval(question: question, subject: subject, canAlwaysAllow: canAlwaysAllow)
        case let .plan(path):
            return .plan(path: path)
        case .typing:
            return .typing
        }
    }

    public static func planPath(in lines: [String]) -> String? {
        guard let start = lines.lastIndex(where: { $0.hasPrefix("Saved to ") }) else { return nil }
        var path = String(lines[start].dropFirst("Saved to ".count))
        var next = start + 1
        while !path.hasSuffix(".plan.md"), next < lines.count, !lines[next].isEmpty {
            path += lines[next]
            next += 1
        }
        guard path.hasSuffix(".plan.md") else { return nil }
        return path.hasPrefix("/") ? path : "/" + path
    }
}

public enum CoreHooks {
    public static let eventFileEnvironmentKey = "FLOTILLA_HOOK_EVENT_FILE"
    public static let displayFileSuffix = ".display"
    public static let cursorFollowupSuffix = ".followup"
    public static let antigravityQueueSuffix = ".queue"

    public static let claudeObservedEvents = [
        "SessionStart", "UserPromptSubmit",
        "PostToolUse", "PostToolUseFailure", "PermissionDenied",
        "Notification", "Stop", "StopFailure",
        "PreCompact", "PostCompact", "SubagentStart",
    ]

    public static let cursorHookEvents = [
        "beforeSubmitPrompt",
        "preToolUse", "beforeShellExecution", "beforeMCPExecution",
        "postToolUse", "postToolUseFailure", "afterShellExecution", "afterFileEdit",
        "afterAgentThought", "afterAgentResponse",
        "subagentStart", "preCompact",
        "sessionEnd", "stop",
    ]

    public static func supportsHooks(for agent: SessionKit.AgentKind) -> Bool {
        FlotillaCore.supportsHooks(agent: FlotillaCore.AgentKind(agent))
    }

    public static func eventFilePath(for sessionID: UUID, supportDirectory: URL) -> URL {
        URL(fileURLWithPath: FlotillaCore.hookEventFilePath(
            sessionId: sessionID.uuidString,
            supportDirectory: supportDirectory.path
        ))
    }

    public static func displayFilePath(for sessionID: UUID, supportDirectory: URL) -> URL {
        URL(fileURLWithPath: FlotillaCore.hookDisplayFilePath(
            sessionId: sessionID.uuidString,
            supportDirectory: supportDirectory.path
        ))
    }

    public static func companionSocketPath(supportDirectory: URL) -> URL {
        URL(fileURLWithPath: FlotillaCore.hookCompanionSocketPath(supportDirectory: supportDirectory.path))
    }

    public static func cursorWrapperScriptPath(supportDirectory: URL) -> URL {
        supportDirectory
            .appendingPathComponent("hooks", isDirectory: true)
            .appendingPathComponent("flotilla-cursor.sh", isDirectory: false)
    }

    public static func cleanupSessionFiles(sessionID: UUID, supportDirectory: URL) {
        FlotillaCore.cleanupSessionHookFiles(
            sessionId: sessionID.uuidString,
            supportDirectory: supportDirectory.path
        )
    }

    public static func launchArguments(for agent: SessionKit.AgentKind, supportDirectory: URL) -> [String] {
        FlotillaCore.hookLaunchArguments(
            agent: FlotillaCore.AgentKind(agent),
            supportDirectory: supportDirectory.path
        )
    }

    @discardableResult
    public static func prepareHooks(
        for agent: SessionKit.AgentKind,
        sessionID: UUID,
        workingDirectory: URL,
        supportDirectory: URL,
        paths: CoreHookGlobalConfigPaths = CoreHookGlobalConfigPaths(),
        reattaching: Bool = false
    ) -> CorePrepareHooksResult {
        let result = FlotillaCore.prepareHooks(
            agent: FlotillaCore.AgentKind(agent),
            sessionId: sessionID.uuidString,
            workingDirectory: workingDirectory.path,
            supportDirectory: supportDirectory.path,
            paths: paths.ffi,
            reattaching: reattaching
        )
        return CorePrepareHooksResult(
            succeeded: result.ok,
            tailStart: CoreHookTailStart(result.tailStart)
        )
    }

    public static func parseHookLine(_ line: String, agent: SessionKit.AgentKind) -> CoreHookLine {
        CoreHookLine(FlotillaCore.parseHookLine(line: line, agent: FlotillaCore.AgentKind(agent)))
    }

    public static func observeScreen(_ screen: String, agent: SessionKit.AgentKind?) -> CoreScreenObservation? {
        guard let obs = FlotillaCore.observeScreen(
            screen: screen,
            agent: agent.map { $0.ffi }
        ) else {
            return nil
        }
        return CoreScreenObservation(
            status: SessionKit.SessionStatus(obs.status),
            waitingReason: SessionKit.SessionWaitingReason(obs.waitingReason),
            cause: obs.cause,
            suggestsAgentExit: obs.suggestsAgentExit,
            endsTurn: obs.endsTurn
        )
    }

    @discardableResult
    public static func removeLegacyClaudeHookGroups(in workingDirectory: URL) -> Bool {
        FlotillaCore.removeLegacyClaudeHookGroupsFfi(workingDirectory: workingDirectory.path)
    }

    public static func removeLegacyOpenCodeProjectPlugins(in workingDirectory: URL) {
        FlotillaCore.removeLegacyOpencodeProjectPluginsFfi(workingDirectory: workingDirectory.path)
    }
}

public final class CoreHookTailerBridge: @unchecked Sendable {
    private final class SinkAdapter: HookEventSink {
        let onLine: @Sendable (HookLine) -> Void
        init(_ onLine: @escaping @Sendable (HookLine) -> Void) { self.onLine = onLine }
        func onLine(line: HookLine) { onLine(line) }
    }

    private let filePath: URL
    private let agent: SessionKit.AgentKind
    private let tailStart: CoreHookTailStart
    private let pollIntervalMs: UInt64
    private let statusContinuation: AsyncStream<CoreHookStatusObservation>.Continuation
    public let observationStream: AsyncStream<CoreHookStatusObservation>
    private let permissionContinuation: AsyncStream<CoreHookPermissionRequest>.Continuation
    public let permissionRequestStream: AsyncStream<CoreHookPermissionRequest>
    private let identityContinuation: AsyncStream<CoreHookSessionIdentity>.Continuation
    public let sessionIdentityStream: AsyncStream<CoreHookSessionIdentity>

    private let lock = NSLock()
    private var tailer: FlotillaCore.CoreHookTailer?

    public init(
        filePath: URL,
        agent: SessionKit.AgentKind,
        start: CoreHookTailStart = CoreHookTailStart(),
        pollInterval: Duration = .milliseconds(400)
    ) {
        self.filePath = filePath
        self.agent = agent
        self.tailStart = start
        let (sec, atto) = pollInterval.components
        let ms = Int64(sec) * 1000 + Int64(atto / 1_000_000_000_000_000)
        self.pollIntervalMs = UInt64(max(10, ms))

        var obsCont: AsyncStream<CoreHookStatusObservation>.Continuation!
        self.observationStream = AsyncStream { obsCont = $0 }
        self.statusContinuation = obsCont

        var permCont: AsyncStream<CoreHookPermissionRequest>.Continuation!
        self.permissionRequestStream = AsyncStream { permCont = $0 }
        self.permissionContinuation = permCont

        var idCont: AsyncStream<CoreHookSessionIdentity>.Continuation!
        self.sessionIdentityStream = AsyncStream { idCont = $0 }
        self.identityContinuation = idCont
    }

    public func start() {
        lock.lock()
        defer { lock.unlock() }
        guard tailer == nil else { return }

        let statusCont = self.statusContinuation
        let permCont = self.permissionContinuation
        let idCont = self.identityContinuation
        let sink = SinkAdapter { ffiLine in
            let parsed = CoreHookLine(ffiLine)
            if let status = parsed.status { statusCont.yield(status) }
            if let permission = parsed.permission { permCont.yield(permission) }
            if let identity = parsed.identity { idCont.yield(identity) }
        }
        tailer = FlotillaCore.CoreHookTailer.start(
            filePath: filePath.path,
            agent: FlotillaCore.AgentKind(agent),
            start: tailStart.ffi,
            pollIntervalMs: pollIntervalMs,
            sink: sink
        )
    }

    public func stop() {
        lock.lock()
        let active = tailer
        tailer = nil
        lock.unlock()
        active?.stop()
    }

    deinit {
        tailer?.stop()
        statusContinuation.finish()
        permissionContinuation.finish()
        identityContinuation.finish()
    }
}
