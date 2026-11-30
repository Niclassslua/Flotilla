import Foundation
import Observation
import ProcessKit
import SessionKit
import SettingsKit

/// Runs the (non-blocking) startup environment check for optional
/// dependencies. `UI_TESTING_SIMULATE_MISSING_TOOLS` (comma-separated, or
/// the literal `none`) lets a UI test force specific tools to appear
/// missing — or force none missing — deterministically, since the real
/// machine running the test may or may not actually have tmux/gh
/// installed. Unset means "run the real check".
@Observable
@MainActor
final class StartupCheckViewModel {
    private(set) var missingOptionalTools: [String] = []
    private(set) var missingRequiredTools: [String] = []
    private(set) var missingAgents: [AgentKind] = []
    private(set) var foundToolPaths: [String: URL] = [:]
    var isDismissed = false

    /// Warns about a missing agent only if the user works with it. Before they
    /// choose (`chosenAgents == nil`), opencode, antigravity and cursor count
    /// as optional bonus agents — detected, but never nagged about.
    func warningItems(chosenAgents: [AgentKind]?) -> [String] {
        let watched = chosenAgents ?? [.claudeCode, .codexCLI]
        return missingRequiredTools
            + missingOptionalTools
            + missingAgents.filter { watched.contains($0) }.map(\.displayName)
    }

    init(
        settings: AppSettings = AppSettings(),
        locator: any ExecutableLocating = PATHExecutableLocator()
    ) {
        let optionalTools = ["tmux", "gh"]
        let checker = StartupEnvironmentChecker(locator: locator)
        let requiredReport = checker.check(tools: ["git"])
        missingRequiredTools = requiredReport.missingTools.sorted()
        foundToolPaths.merge(requiredReport.foundTools) { current, _ in current }

        switch ProcessInfo.processInfo.environment["UI_TESTING_SIMULATE_MISSING_TOOLS"] {
        case "none":
            missingOptionalTools = []
        case .some(let simulated) where !simulated.isEmpty:
            missingOptionalTools = simulated.split(separator: ",").map(String.init)
        default:
            let optionalReport = checker.check(tools: optionalTools)
            missingOptionalTools = optionalReport.missingTools.sorted()
            foundToolPaths.merge(optionalReport.foundTools) { current, _ in current }
        }

        for agent in AgentKind.allCases {
            let descriptor = RustCoreAgents.descriptor(for: agent)
            let plan = RustCoreAgents.launchPlan(
                agent: agent,
                configuredPath: settings.agentOverrides.paths[descriptor.settingsKey] ?? ""
            )
            let resolved: URL?
            if !plan.configuredPath.isEmpty,
               FileManager.default.isExecutableFile(atPath: plan.configuredPath) {
                resolved = URL(fileURLWithPath: plan.configuredPath)
            } else {
                resolved = locator.locate(plan.binaryName)
            }
            if let resolved {
                foundToolPaths[plan.binaryName] = resolved
            } else {
                missingAgents.append(agent)
            }
        }
    }
}
