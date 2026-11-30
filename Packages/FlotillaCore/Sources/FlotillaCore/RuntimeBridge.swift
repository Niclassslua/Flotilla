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
