import Foundation
import SessionKit

/// SessionKit-typed view of `FlotillaCore.AgentDescriptor`, keeping `FlotillaCore`
/// out of app files that already use `SessionKit`'s model names.
public struct CoreAgentDescriptor: Sendable, Equatable, Identifiable {
    public enum ResumeKind: Sendable, Equatable {
        case assignable
        case discoverable
        case unsupported
    }

    public var id: SessionKit.AgentKind { kind }
    public let kind: SessionKit.AgentKind
    public let displayName: String
    public let binaryName: String
    public let settingsKey: String
    public let effortLevels: [SessionKit.AgentEffort]
    public let effortLabels: [SessionKit.AgentEffort: String]
    public let fallbackModels: [String]
    public let multilineNewline: Data
    public let resumeKind: ResumeKind
    public let accessibilityIDPrefix: String

    public var supportsEffort: Bool { !effortLevels.isEmpty }

    public func effortLabel(for level: SessionKit.AgentEffort) -> String {
        effortLabels[level] ?? level.displayName
    }
}

public enum CoreResumeIntent: Sendable, Equatable {
    case freshWithAssignedIdentity(String)
    case resume(String)
    case none
}

public struct CoreLaunchPlan: Sendable, Equatable {
    public var binaryName: String
    public var configuredPath: String
    public var arguments: [String]
    public var environment: [String: String]
    public var initialInput: Data?

    public init(
        binaryName: String,
        configuredPath: String,
        arguments: [String],
        environment: [String: String],
        initialInput: Data?
    ) {
        self.binaryName = binaryName
        self.configuredPath = configuredPath
        self.arguments = arguments
        self.environment = environment
        self.initialInput = initialInput
    }
}

public enum CoreAgents {
    public static func descriptor(for kind: SessionKit.AgentKind) -> CoreAgentDescriptor {
        let d = FlotillaCore.agentDescriptor(kind: FlotillaCore.AgentKind(kind))
        let resumeKind: CoreAgentDescriptor.ResumeKind = switch d.resume {
        case .assignable: .assignable
        case .discoverable: .discoverable
        case .unsupported: .unsupported
        }
        var labels: [SessionKit.AgentEffort: String] = [:]
        for entry in d.effortLabels {
            labels[SessionKit.AgentEffort(entry.effort)] = entry.label
        }
        return CoreAgentDescriptor(
            kind: SessionKit.AgentKind(d.kind),
            displayName: d.displayName,
            binaryName: d.binaryName,
            settingsKey: d.settingsKey,
            effortLevels: d.effortLevels.map(SessionKit.AgentEffort.init),
            effortLabels: labels,
            fallbackModels: d.fallbackModels,
            multilineNewline: d.multilineNewline,
            resumeKind: resumeKind,
            accessibilityIDPrefix: d.accessibilityIdPrefix
        )
    }

    public static func launchPlan(
        agent: SessionKit.AgentKind,
        goal: String? = nil,
        model: String? = nil,
        effort: SessionKit.AgentEffort? = nil,
        mode: SessionKit.SessionMode = .act,
        resumeIntent: CoreResumeIntent = .none,
        extraArguments: [String] = [],
        configuredPath: String = "",
        baseEnvironment: [String: String] = [:],
        hookArguments: [String] = [],
        sessionTitle: String? = nil,
        hostName: String? = nil,
        hostBundleIdentifier: String? = nil
    ) -> CoreLaunchPlan {
        let coreResume: FlotillaCore.ResumeIntent = switch resumeIntent {
        case .freshWithAssignedIdentity(let id): .freshWithAssignedIdentity(id: id)
        case .resume(let id): .resume(id: id)
        case .none: .none
        }
        let plan = FlotillaCore.launchPlan(request: FlotillaCore.LaunchRequest(
            agent: FlotillaCore.AgentKind(agent),
            goal: goal,
            model: model,
            effort: effort.map(FlotillaCore.AgentEffort.init),
            mode: FlotillaCore.SessionMode(mode),
            resumeIntent: coreResume,
            extraArguments: extraArguments,
            configuredPath: configuredPath,
            baseEnvironment: baseEnvironment,
            hookArguments: hookArguments,
            sessionTitle: sessionTitle,
            hostName: hostName,
            hostBundleIdentifier: hostBundleIdentifier
        ))
        return CoreLaunchPlan(
            binaryName: plan.binaryName,
            configuredPath: plan.configuredPath,
            arguments: plan.arguments,
            environment: plan.environment,
            initialInput: plan.initialInput
        )
    }

    public static func hostAwarenessInstructions(hostName: String, bundleIdentifier: String) -> String {
        FlotillaCore.hostAwarenessInstructions(hostName: hostName, bundleIdentifier: bundleIdentifier)
    }

    public static func hostAwarenessLaunchArguments(
        for agent: SessionKit.AgentKind,
        hostName: String,
        bundleIdentifier: String
    ) -> [String] {
        FlotillaCore.hostAwarenessLaunchArguments(
            agent: FlotillaCore.AgentKind(agent),
            hostName: hostName,
            bundleIdentifier: bundleIdentifier
        )
    }

    public static func augmentedPATH(_ pathEnvironment: String) -> String {
        FlotillaCore.augmentedPath(pathEnvironment: pathEnvironment)
    }
}
