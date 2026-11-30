import FlotillaCore
import Foundation

public protocol ExecutableLocating: Sendable {
    func locate(_ name: String) -> URL?
}

/// Locates command-line tools in both the inherited environment and the
/// conventional install locations used by Finder-launched macOS apps via
/// Rust's single PATH search (`runtime/path.rs`).
public struct PATHExecutableLocator: ExecutableLocating, Sendable {
    private let pathEnvironment: String
    private let homeDirectory: URL
    private let additionalSearchPaths: [String]

    public init(
        pathEnvironment: String = ProcessInfo.processInfo.environment["PATH"] ?? "",
        homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser,
        additionalSearchPaths: [String] = []
    ) {
        self.pathEnvironment = pathEnvironment
        self.homeDirectory = homeDirectory
        self.additionalSearchPaths = additionalSearchPaths
    }

    public static func augmentedPATH(
        pathEnvironment: String,
        homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> String {
        CorePath.augmentedPATH(pathEnvironment, homeDirectory: homeDirectory)
    }

    public func locate(_ name: String) -> URL? {
        CorePath.locate(
            name,
            pathEnvironment: pathEnvironment,
            homeDirectory: homeDirectory,
            additionalSearchPaths: additionalSearchPaths
        )
    }
}

public struct StartupReport: Equatable {
    public var foundTools: [String: URL]
    public var missingTools: [String]

    public init(foundTools: [String: URL], missingTools: [String]) {
        self.foundTools = foundTools
        self.missingTools = missingTools
    }

    public func isInstalled(_ name: String) -> Bool {
        foundTools[name] != nil
    }
}

/// Non-blocking startup check: reports what's installed/missing, never
/// throws, and never prevents the app from continuing to launch.
public struct StartupEnvironmentChecker {
    private let locator: ExecutableLocating

    public init(locator: ExecutableLocating = PATHExecutableLocator()) {
        self.locator = locator
    }

    public func check(tools: [String]) -> StartupReport {
        var found: [String: URL] = [:]
        var missing: [String] = []
        for tool in tools {
            if let url = locator.locate(tool) {
                found[tool] = url
            } else {
                missing.append(tool)
            }
        }
        return StartupReport(foundTools: found, missingTools: missing)
    }
}
