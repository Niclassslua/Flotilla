import Foundation

public struct CoreCommandOutput: Equatable, Sendable {
    public let exitCode: Int32
    public let stdout: String
    public let stderr: String
}

public struct CoreCommandTimeoutError: Error, Equatable, LocalizedError {
    public let seconds: TimeInterval

    public init(seconds: TimeInterval) {
        self.seconds = seconds
    }

    public var errorDescription: String? {
        "The command did not finish within \(Int(seconds))s and was cancelled."
    }
}

/// Async Swift bridge over Rust's `run_command`, keeping blocking I/O off the
/// Swift concurrency cooperative pool and propagating task cancellation.
public enum CoreCommandRunner {
    private static let queue = DispatchQueue(
        label: "com.niclassslua.flotilla.core.command-runner",
        qos: .userInitiated,
        attributes: .concurrent
    )

    public static func runBlocking<T: Sendable>(
        _ work: @escaping @Sendable () throws -> T
    ) async throws -> T {
        try Task.checkCancellation()
        return try await withCheckedThrowingContinuation { continuation in
            queue.async {
                do {
                    continuation.resume(returning: try work())
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    public static func run(
        executable: String,
        arguments: [String],
        workingDirectory: String?,
        environmentOverrides: [String: String] = [:],
        stdin: Data? = nil,
        timeout: TimeInterval = 60
    ) async throws -> CoreCommandOutput {
        try Task.checkCancellation()
        let token = CommandCancelToken()
        let timeoutMs = UInt64(max(1, (timeout * 1000).rounded()))
        let spec = CommandSpec(
            executable: executable,
            arguments: arguments,
            workingDirectory: workingDirectory,
            environmentOverrides: environmentOverrides,
            removedEnvironmentKeys: [],
            stdin: stdin,
            timeoutMs: timeoutMs
        )
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                queue.async {
                    do {
                        let output = try FlotillaCore.runCommand(spec: spec, cancel: token)
                        continuation.resume(returning: CoreCommandOutput(
                            exitCode: output.exitCode,
                            stdout: output.stdout,
                            stderr: output.stderr
                        ))
                    } catch let error as CommandError {
                        switch error {
                        case .Timeout:
                            continuation.resume(throwing: CoreCommandTimeoutError(seconds: timeout))
                        case .Cancelled:
                            continuation.resume(throwing: CancellationError())
                        case let .SpawnFailed(message):
                            continuation.resume(throwing: NSError(
                                domain: NSPOSIXErrorDomain,
                                code: Int(ENOENT),
                                userInfo: [NSLocalizedDescriptionKey: message]
                            ))
                        }
                    } catch {
                        continuation.resume(throwing: error)
                    }
                }
            }
        } onCancel: {
            token.cancel()
        }
    }
}

public enum CorePath {
    public static func augmentedPATH(_ pathEnvironment: String, homeDirectory: URL? = nil) -> String {
        if let homeDirectory {
            return FlotillaCore.augmentedPathForHome(pathEnvironment: pathEnvironment, home: homeDirectory.path)
        }
        return FlotillaCore.augmentedPath(pathEnvironment: pathEnvironment)
    }

    public static func locate(
        _ name: String,
        pathEnvironment: String? = nil,
        homeDirectory: URL? = nil,
        additionalSearchPaths: [String] = []
    ) -> URL? {
        FlotillaCore.locateExecutable(
            name: name,
            pathEnvironment: pathEnvironment,
            homeDirectory: homeDirectory?.path,
            additionalSearchPaths: additionalSearchPaths
        ).map { URL(fileURLWithPath: $0) }
    }
}

public enum CoreTmuxServerLifetime: Sendable, Equatable {
    case ownedChild
    case daemon

    var ffi: TmuxServerLifetime {
        switch self {
        case .ownedChild: return .ownedChild
        case .daemon: return .daemon
        }
    }
}

public struct CoreTmuxConfig: Sendable, Equatable {
    public let socketName: String
    public let supportDir: String
    public let lifetime: CoreTmuxServerLifetime
    public let fallbackIfUnavailable: Bool
    public let tmuxTmpDir: String?

    public init(
        socketName: String,
        supportDir: String,
        lifetime: CoreTmuxServerLifetime = .ownedChild,
        fallbackIfUnavailable: Bool = false,
        tmuxTmpDir: String? = nil
    ) {
        self.socketName = socketName
        self.supportDir = supportDir
        self.lifetime = lifetime
        self.fallbackIfUnavailable = fallbackIfUnavailable
        self.tmuxTmpDir = tmuxTmpDir
    }

    public var ffi: TmuxConfig {
        TmuxConfig(
            socketName: socketName,
            supportDir: supportDir,
            lifetime: lifetime.ffi,
            fallbackIfUnavailable: fallbackIfUnavailable,
            tmuxTmpDir: tmuxTmpDir
        )
    }
}

public struct CoreTmuxWrapPlan: Equatable, Sendable {
    public let executable: URL
    public let arguments: [String]
    public let environment: [String: String]
}

public struct CoreTmuxSize: Equatable, Sendable {
    public let cols: Int
    public let rows: Int
}

public enum CoreTmuxPaneExit: Equatable, Sendable {
    case status(Int32)
    case signal(String)

    init(_ ffi: TmuxPaneExit) {
        switch ffi {
        case let .status(code): self = .status(code)
        case let .signal(sig): self = .signal(sig)
        }
    }
}

public enum CoreTmuxEnsureStatus: Equatable, Sendable {
    case runningUnderFlotilla
    case reusingOrphanedServer
    case unavailable

    init(_ ffi: TmuxEnsureStatus) {
        switch ffi {
        case .runningUnderFlotilla: self = .runningUnderFlotilla
        case .reusingOrphanedServer: self = .reusingOrphanedServer
        case .unavailable: self = .unavailable
        }
    }
}

public struct CoreTmuxEnsureResult: Equatable, Sendable {
    public let status: CoreTmuxEnsureStatus
    public let orphanWarning: String?
}

public struct CoreTmuxDeliveryError: Error, Equatable, LocalizedError {
    public let command: String
    public let exitCode: Int32

    public var errorDescription: String? {
        "tmux \(command) failed with exit status \(exitCode)"
    }
}

public enum CoreTmux {
    public static let deadPaneBanner: String = globalOptions()
        .first(where: { $0.first == "remain-on-exit-format" })?
        .last
        ?? "[Agent exited with #{?pane_dead_signal,signal #{pane_dead_signal},status #{pane_dead_status}}]"

    public static func blockedEnvironmentKeys(in environment: [String: String]) -> Set<String> {
        Set(FlotillaCore.blockedEnvKeys(environment: environment))
    }

    public static func sanitizedEnvironment(
        _ environment: [String: String],
        bundleIdentifier: String?
    ) -> [String: String] {
        FlotillaCore.sanitizeEnvironment(environment: environment, bundleIdentifier: bundleIdentifier)
    }

    public static func sessionName(for sessionID: UUID) -> String {
        FlotillaCore.tmuxSessionName(sessionId: sessionID.uuidString)
    }

    public static func globalOptions() -> [[String]] {
        FlotillaCore.tmuxGlobalOptions()
    }

    public static func configurationContents(lifetime: CoreTmuxServerLifetime = .ownedChild) -> String {
        FlotillaCore.tmuxConfigurationContents(lifetime: lifetime.ffi)
    }

    public static func writeConfigurationFile(
        supportDirectory: URL,
        lifetime: CoreTmuxServerLifetime = .ownedChild
    ) -> URL? {
        FlotillaCore.writeTmuxConfigurationFile(
            supportDirectory: supportDirectory.path,
            lifetime: lifetime.ffi
        ).map { URL(fileURLWithPath: $0) }
    }

    public static func socketPath(config: CoreTmuxConfig) -> String {
        FlotillaCore.tmuxSocketPath(config: config.ffi)
    }

    public static func wrap(
        agentExecutable: URL,
        arguments: [String],
        environment: [String: String],
        workingDirectory: URL,
        sessionID: UUID,
        tmuxExecutable: URL?,
        configurationFile: URL?,
        environmentKeysToUnset: [String],
        supportDirectory: URL,
        socketName: String,
        bundleIdentifier: String?
    ) -> CoreTmuxWrapPlan {
        let plan = FlotillaCore.tmuxWrap(request: TmuxWrapRequest(
            agentExecutable: agentExecutable.path,
            arguments: arguments,
            environment: environment,
            workingDirectory: workingDirectory.path,
            sessionId: sessionID.uuidString,
            tmuxExecutable: tmuxExecutable?.path,
            configurationFile: configurationFile?.path,
            environmentKeysToUnset: environmentKeysToUnset,
            supportDirectory: supportDirectory.path,
            socketName: socketName,
            bundleIdentifier: bundleIdentifier
        ))
        return CoreTmuxWrapPlan(
            executable: URL(fileURLWithPath: plan.executable),
            arguments: plan.arguments,
            environment: plan.environment
        )
    }

    public static func parsePaneExit(_ line: String) -> CoreTmuxPaneExit? {
        FlotillaCore.parseTmuxPaneExit(line: line).map(CoreTmuxPaneExit.init)
    }

    public static func isWedgeStderr(_ stderr: String) -> Bool {
        FlotillaCore.tmuxIsWedgeStderr(stderr: stderr)
    }

    public static func serverIsUsable(tmuxExecutable: URL, config: CoreTmuxConfig) -> Bool {
        FlotillaCore.tmuxServerIsUsable(tmuxExecutable: tmuxExecutable.path, config: config.ffi)
    }

    public static func serverPID(tmuxExecutable: URL, config: CoreTmuxConfig) -> pid_t? {
        FlotillaCore.tmuxServerPid(tmuxExecutable: tmuxExecutable.path, config: config.ffi)
    }

    public static func parentPID(of pid: pid_t) -> pid_t? {
        FlotillaCore.parentPid(pid: pid)
    }

    public static func clientSize(
        tmuxExecutable: URL,
        config: CoreTmuxConfig,
        sessionName: String
    ) -> CoreTmuxSize? {
        FlotillaCore.tmuxClientSize(
            tmuxExecutable: tmuxExecutable.path,
            config: config.ffi,
            sessionName: sessionName
        ).map { CoreTmuxSize(cols: Int($0.cols), rows: Int($0.rows)) }
    }

    public static func refreshClient(
        tmuxExecutable: URL,
        config: CoreTmuxConfig,
        sessionName: String
    ) {
        FlotillaCore.tmuxRefreshClient(
            tmuxExecutable: tmuxExecutable.path,
            config: config.ffi,
            sessionName: sessionName
        )
    }

    public static func deadPaneExit(
        tmuxExecutable: URL,
        config: CoreTmuxConfig,
        sessionName: String
    ) -> CoreTmuxPaneExit? {
        FlotillaCore.tmuxDeadPaneExit(
            tmuxExecutable: tmuxExecutable.path,
            config: config.ffi,
            sessionName: sessionName
        ).map(CoreTmuxPaneExit.init)
    }

    public static func killSession(
        tmuxExecutable: URL,
        config: CoreTmuxConfig,
        sessionName: String
    ) -> Bool {
        FlotillaCore.tmuxKillSession(
            tmuxExecutable: tmuxExecutable.path,
            config: config.ffi,
            sessionName: sessionName
        )
    }

    public static func listSessions(
        tmuxExecutable: URL,
        config: CoreTmuxConfig
    ) -> [String] {
        FlotillaCore.tmuxListSessions(tmuxExecutable: tmuxExecutable.path, config: config.ffi)
    }

    public static func capturePane(
        tmuxExecutable: URL,
        config: CoreTmuxConfig,
        sessionName: String
    ) -> String? {
        FlotillaCore.tmuxCapturePane(
            tmuxExecutable: tmuxExecutable.path,
            config: config.ffi,
            sessionName: sessionName
        )
    }

    public static func setGlobalOptions(
        tmuxExecutable: URL,
        config: CoreTmuxConfig
    ) async {
        let executablePath = tmuxExecutable.path
        let ffiConfig = config.ffi
        try? await CoreCommandRunner.runBlocking {
            FlotillaCore.tmuxSetGlobalOptions(tmuxExecutable: executablePath, config: ffiConfig)
        }
    }

    public static func deliverGoal(
        tmuxExecutable: URL,
        config: CoreTmuxConfig,
        sessionName: String,
        goal: String
    ) throws {
        let token = CommandCancelToken()
        do {
            try FlotillaCore.tmuxDeliverGoal(
                tmuxExecutable: tmuxExecutable.path,
                config: config.ffi,
                sessionName: sessionName,
                goal: goal,
                cancel: token
            )
        } catch let error as TmuxError {
            switch error {
            case let .CommandFailed(command, exitCode):
                throw CoreTmuxDeliveryError(command: command, exitCode: exitCode)
            case .Cancelled:
                throw CancellationError()
            }
        }
    }

    public static func deliverGoalAsync(
        tmuxExecutable: URL,
        config: CoreTmuxConfig,
        sessionName: String,
        goal: String
    ) async throws {
        try Task.checkCancellation()
        let token = CommandCancelToken()
        let executablePath = tmuxExecutable.path
        let ffiConfig = config.ffi
        try await withTaskCancellationHandler {
            try await CoreCommandRunner.runBlocking {
                do {
                    try FlotillaCore.tmuxDeliverGoal(
                        tmuxExecutable: executablePath,
                        config: ffiConfig,
                        sessionName: sessionName,
                        goal: goal,
                        cancel: token
                    )
                } catch let error as TmuxError {
                    switch error {
                    case let .CommandFailed(command, exitCode):
                        throw CoreTmuxDeliveryError(command: command, exitCode: exitCode)
                    case .Cancelled:
                        throw CancellationError()
                    }
                }
            }
        } onCancel: {
            token.cancel()
        }
    }
}

public final class CoreTmuxSupervisor: @unchecked Sendable {
    private let inner: FlotillaCore.TmuxSupervisor

    public init(config: CoreTmuxConfig) {
        self.inner = FlotillaCore.TmuxSupervisor(config: config.ffi)
    }

    public func ensureRunning(tmuxExecutable: URL) -> CoreTmuxEnsureResult {
        let result = inner.ensureRunning(tmuxExecutable: tmuxExecutable.path)
        return CoreTmuxEnsureResult(
            status: CoreTmuxEnsureStatus(result.status),
            orphanWarning: result.orphanWarning
        )
    }

    public func shutdownSync() {
        inner.shutdown()
    }

    public func shutdownAsync() async {
        let inner = self.inner
        try? await CoreCommandRunner.runBlocking {
            inner.shutdown()
        }
    }
}
