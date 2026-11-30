import FlotillaCore
import Foundation

/// Pure decision logic for the session-creation flow's "main checkout vs.
/// new worktree" choice, backed by Rust `git::worktree::plan_checkout`.
public enum CheckoutDecision: Equatable, Sendable {
    case useExistingCheckout(path: URL)
    case createWorktree(basePath: URL, branch: String, destination: URL)
}

public struct WorktreePlanner {
    public init() {}

    public func plan(
        useNewWorktree: Bool,
        projectRoot: URL,
        worktreeBaseDirectory: URL,
        branchName: String
    ) -> CheckoutDecision {
        switch FlotillaCore.planCheckout(
            useNewWorktree: useNewWorktree,
            projectRoot: projectRoot.path,
            worktreeBaseDirectory: worktreeBaseDirectory.path,
            branchName: branchName
        ) {
        case let .useExistingCheckout(path):
            return .useExistingCheckout(path: URL(fileURLWithPath: path, isDirectory: true))
        case let .createWorktree(basePath, branch, destination):
            return .createWorktree(
                basePath: URL(fileURLWithPath: basePath, isDirectory: true),
                branch: branch,
                destination: URL(fileURLWithPath: destination, isDirectory: true)
            )
        }
    }
}
