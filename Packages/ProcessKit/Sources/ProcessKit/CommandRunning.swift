import FlotillaCore
import Foundation

public struct CommandResult: Equatable, Sendable {
    public let exitCode: Int32
    public let stdout: String
    public let stderr: String

    public init(exitCode: Int32, stdout: String, stderr: String) {
        self.exitCode = exitCode
        self.stdout = stdout
        self.stderr = stderr
    }
}

/// Seam between callers and the actual subprocess call — views/view models
/// never shell out directly; only implementations of this protocol do.
public protocol CommandRunning: Sendable {
    func run(_ arguments: [String], executable: URL, workingDirectory: URL) async throws -> CommandResult
    /// Runs with `environment` layered over the runner's own for this one
    /// call — how a single git command gets hooks the rest don't.
    func run(
        _ arguments: [String],
        executable: URL,
        workingDirectory: URL,
        environment: [String: String]
    ) async throws -> CommandResult
    /// Runs with `input` written to the child's stdin, then stdin closed.
    func run(
        _ arguments: [String],
        executable: URL,
        workingDirectory: URL,
        input: Data
    ) async throws -> CommandResult
}

public extension CommandRunning {
    /// Runners that never feed stdin run unchanged, ignoring `input`.
    func run(
        _ arguments: [String],
        executable: URL,
        workingDirectory: URL,
        input: Data
    ) async throws -> CommandResult {
        try await run(arguments, executable: executable, workingDirectory: workingDirectory)
    }

    /// Runners with no environment of their own to extend run unchanged.
    func run(
        _ arguments: [String],
        executable: URL,
        workingDirectory: URL,
        environment: [String: String]
    ) async throws -> CommandResult {
        try await run(arguments, executable: executable, workingDirectory: workingDirectory)
    }
}

public struct ProcessCommandRunner: CommandRunning {
    private let timeout: TimeInterval
    private let environmentOverrides: [String: String]

    public init(timeout: TimeInterval = 60, environmentOverrides: [String: String] = [:]) {
        self.environmentOverrides = environmentOverrides
        self.timeout = timeout
    }

    public func run(_ arguments: [String], executable: URL, workingDirectory: URL) async throws -> CommandResult {
        try await execute(arguments, executable: executable, workingDirectory: workingDirectory, extraEnvironment: [:])
    }

    public func run(
        _ arguments: [String],
        executable: URL,
        workingDirectory: URL,
        input: Data
    ) async throws -> CommandResult {
        try await execute(arguments, executable: executable, workingDirectory: workingDirectory, extraEnvironment: [:], input: input)
    }

    public func run(
        _ arguments: [String],
        executable: URL,
        workingDirectory: URL,
        environment: [String: String]
    ) async throws -> CommandResult {
        try await execute(arguments, executable: executable, workingDirectory: workingDirectory, extraEnvironment: environment)
    }

    private func execute(
        _ arguments: [String],
        executable: URL,
        workingDirectory: URL,
        extraEnvironment: [String: String],
        input: Data? = nil
    ) async throws -> CommandResult {
        let mergedOverrides = environmentOverrides.merging(extraEnvironment) { _, override in override }
        do {
            let output = try await CoreCommandRunner.run(
                executable: executable.path,
                arguments: arguments,
                workingDirectory: workingDirectory.path,
                environmentOverrides: mergedOverrides,
                stdin: input,
                timeout: timeout
            )
            return CommandResult(exitCode: output.exitCode, stdout: output.stdout, stderr: output.stderr)
        } catch is CoreCommandTimeoutError {
            throw CommandTimeoutError(seconds: timeout)
        }
    }
}

/// A command exceeded its `ProcessCommandRunner` timeout and was terminated.
public struct CommandTimeoutError: Error, Equatable, LocalizedError {
    public let seconds: TimeInterval

    public var errorDescription: String? {
        "The command did not finish within \(Int(seconds))s and was cancelled."
    }
}
