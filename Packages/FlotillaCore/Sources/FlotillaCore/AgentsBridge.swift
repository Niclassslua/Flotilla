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

    public static func synthesizeTitle(_ rawText: String, maxLength: Int = 48) -> String? {
        FlotillaCore.synthesizeTitle(rawText: rawText, maxLength: UInt32(max(0, maxLength)))
    }

    public static func antigravityCandidatePaths(for workspace: URL) -> [String] {
        FlotillaCore.antigravityCandidatePaths(workspace: workspace.path)
    }

    @discardableResult
    public static func ensureAntigravityWorkspaceTrusted(
        workspace: URL,
        settingsURL: URL? = nil
    ) throws -> Bool {
        try FlotillaCore.ensureAntigravityWorkspaceTrusted(
            workspace: workspace.path,
            settingsPath: settingsURL?.path
        )
    }

    /// A session's native id (discovered when unknown) and title. `home`
    /// and `antigravityBrain` override the real locations (tests);
    /// `allowCLI` permits asking the agent's CLI.
    public static func discoverSessionMetadata(
        agent: SessionKit.AgentKind,
        knownSessionID: String?,
        workingDirectory: URL,
        since: Date?,
        home: URL? = nil,
        antigravityBrain: URL? = nil,
        allowCLI: Bool = true
    ) -> CoreDiscoveredSessionMeta? {
        FlotillaCore.discoverSessionMetadata(
            agent: FlotillaCore.AgentKind(agent),
            knownSessionId: knownSessionID,
            workingDirectory: workingDirectory.path,
            since: since,
            home: home?.path,
            antigravityBrain: antigravityBrain?.path,
            allowCli: allowCLI
        ).map { CoreDiscoveredSessionMeta(id: $0.id, title: $0.title, isCustomTitle: $0.isCustomTitle) }
    }

    public static func sessionTitle(
        for agent: SessionKit.AgentKind,
        sessionID: String,
        workingDirectory: URL,
        home: URL? = nil,
        antigravityBrain: URL? = nil,
        allowCLI: Bool = true
    ) -> (title: String, isCustomTitle: Bool)? {
        FlotillaCore.sessionTitleForId(
            agent: FlotillaCore.AgentKind(agent),
            sessionId: sessionID,
            workingDirectory: workingDirectory.path,
            home: home?.path,
            antigravityBrain: antigravityBrain?.path,
            allowCli: allowCLI
        ).map { ($0.title, $0.isCustomTitle) }
    }
}

public struct CoreDiscoveredSessionMeta: Sendable, Equatable {
    public let id: String
    public let title: String?
    public let isCustomTitle: Bool
}

public struct CoreAgentEffortOption: Sendable, Equatable, Identifiable {
    public let level: SessionKit.AgentEffort
    public let label: String
    public let summary: String
    public let isModelDefault: Bool

    public var id: SessionKit.AgentEffort { level }

    public init(
        level: SessionKit.AgentEffort,
        label: String,
        summary: String,
        isModelDefault: Bool = false
    ) {
        self.level = level
        self.label = label
        self.summary = summary
        self.isModelDefault = isModelDefault
    }
}

public struct CoreAgentModelProfile: Sendable, Equatable, Identifiable {
    public let slug: String
    public let displayName: String?
    public let description: String?
    public let effortOptions: [CoreAgentEffortOption]

    public var id: String { slug }

    public init(
        slug: String,
        displayName: String? = nil,
        description: String? = nil,
        effortOptions: [CoreAgentEffortOption]
    ) {
        self.slug = slug
        self.displayName = displayName
        self.description = description
        self.effortOptions = effortOptions
    }

    public var defaultEffort: SessionKit.AgentEffort? {
        effortOptions.first(where: \.isModelDefault)?.level
    }
}

public struct CoreModelFamily: Sendable, Equatable, Identifiable {
    public let baseSlug: String
    public let displayName: String
    public let variants: [SessionKit.AgentEffort: String]
    public let soleSlug: String?

    public var id: String { baseSlug }

    public init(
        baseSlug: String,
        displayName: String,
        variants: [SessionKit.AgentEffort: String],
        soleSlug: String? = nil
    ) {
        self.baseSlug = baseSlug
        self.displayName = displayName
        self.variants = variants
        self.soleSlug = soleSlug
    }

    public func resolvedSlug(for effort: SessionKit.AgentEffort?) -> String? {
        FlotillaCore.modelFamilyResolvedSlug(
            family: toCore(),
            effort: effort.map(FlotillaCore.AgentEffort.init)
        )
    }

    fileprivate func toCore() -> FlotillaCore.ModelFamily {
        let sortedVariants = variants
            .map { ModelFamilyVariant(effort: FlotillaCore.AgentEffort($0.key), slug: $0.value) }
            .sorted { $0.effort.rawRank < $1.effort.rawRank }
        return FlotillaCore.ModelFamily(
            baseSlug: baseSlug,
            displayName: displayName,
            variants: sortedVariants,
            soleSlug: soleSlug
        )
    }

    fileprivate static func fromCore(_ f: FlotillaCore.ModelFamily) -> CoreModelFamily {
        var map: [SessionKit.AgentEffort: String] = [:]
        for v in f.variants {
            map[SessionKit.AgentEffort(v.effort)] = v.slug
        }
        return CoreModelFamily(
            baseSlug: f.baseSlug,
            displayName: f.displayName,
            variants: map,
            soleSlug: f.soleSlug
        )
    }
}

private extension FlotillaCore.AgentEffort {
    var rawRank: Int {
        SessionKit.AgentEffort(self).rank
    }
}

private extension CoreAgentEffortOption {
    func toCore() -> FlotillaCore.AgentEffortOption {
        FlotillaCore.AgentEffortOption(
            level: FlotillaCore.AgentEffort(level),
            label: label,
            summary: summary,
            isModelDefault: isModelDefault
        )
    }

    static func fromCore(_ o: FlotillaCore.AgentEffortOption) -> CoreAgentEffortOption {
        CoreAgentEffortOption(
            level: SessionKit.AgentEffort(o.level),
            label: o.label,
            summary: o.summary,
            isModelDefault: o.isModelDefault
        )
    }
}

private extension CoreAgentModelProfile {
    func toCore() -> FlotillaCore.AgentModelProfile {
        FlotillaCore.AgentModelProfile(
            slug: slug,
            displayName: displayName,
            description: description,
            effortOptions: effortOptions.map { $0.toCore() }
        )
    }

    static func fromCore(_ p: FlotillaCore.AgentModelProfile) -> CoreAgentModelProfile {
        CoreAgentModelProfile(
            slug: p.slug,
            displayName: p.displayName,
            description: p.description,
            effortOptions: p.effortOptions.map(CoreAgentEffortOption.fromCore)
        )
    }
}

public enum CoreEffortCatalog {
    public static func supportedLevels(for agent: SessionKit.AgentKind) -> [SessionKit.AgentEffort] {
        FlotillaCore.effortSupportedLevels(agent: FlotillaCore.AgentKind(agent)).map(SessionKit.AgentEffort.init)
    }

    public static func supports(_ level: SessionKit.AgentEffort, agent: SessionKit.AgentKind) -> Bool {
        FlotillaCore.effortSupports(level: FlotillaCore.AgentEffort(level), agent: FlotillaCore.AgentKind(agent))
    }

    public static func label(for level: SessionKit.AgentEffort, agent: SessionKit.AgentKind) -> String {
        FlotillaCore.effortLabel(level: FlotillaCore.AgentEffort(level), agent: FlotillaCore.AgentKind(agent))
    }

    public static func summary(for level: SessionKit.AgentEffort) -> String {
        FlotillaCore.effortSummary(level: FlotillaCore.AgentEffort(level))
    }

    public static func staticOptions(for agent: SessionKit.AgentKind) -> [CoreAgentEffortOption] {
        FlotillaCore.effortStaticOptions(agent: FlotillaCore.AgentKind(agent)).map(CoreAgentEffortOption.fromCore)
    }

    public static func options(
        for agent: SessionKit.AgentKind,
        model: String?,
        profiles: [CoreAgentModelProfile] = []
    ) -> [CoreAgentEffortOption] {
        FlotillaCore.effortOptions(
            agent: FlotillaCore.AgentKind(agent),
            model: model,
            profiles: profiles.map { $0.toCore() }
        ).map(CoreAgentEffortOption.fromCore)
    }

    public static func clamp(
        _ level: SessionKit.AgentEffort,
        to options: [CoreAgentEffortOption]
    ) -> SessionKit.AgentEffort? {
        FlotillaCore.clampEffort(
            level: FlotillaCore.AgentEffort(level),
            options: options.map { $0.toCore() }
        ).map(SessionKit.AgentEffort.init)
    }

    public static func invocationHint(
        for level: SessionKit.AgentEffort,
        agent: SessionKit.AgentKind
    ) -> String? {
        FlotillaCore.effortInvocationHint(
            level: FlotillaCore.AgentEffort(level),
            agent: FlotillaCore.AgentKind(agent)
        )
    }
}

public enum CoreModelCatalog {
    public static func staticFallback(for agent: SessionKit.AgentKind) -> [String] {
        FlotillaCore.staticFallbackModels(agent: FlotillaCore.AgentKind(agent))
    }

    public static func staticFallbackProfiles(for agent: SessionKit.AgentKind) -> [CoreAgentModelProfile] {
        FlotillaCore.staticFallbackProfiles(agent: FlotillaCore.AgentKind(agent)).map(CoreAgentModelProfile.fromCore)
    }

    public static func staticAntigravityGroups() -> [CoreModelFamily] {
        FlotillaCore.staticAntigravityGroups().map(CoreModelFamily.fromCore)
    }

    public static func staticCursorGroups() -> [CoreModelFamily] {
        FlotillaCore.staticCursorGroups().map(CoreModelFamily.fromCore)
    }

    public static func staticFamilies(for agent: SessionKit.AgentKind) -> [CoreModelFamily] {
        switch agent {
        case .antigravity: staticAntigravityGroups()
        case .cursorAgent: staticCursorGroups()
        case .claudeCode, .codexCLI, .openCode, .pi: []
        }
    }

    public static func parseClaudeInitializeModels(_ output: String) -> [CoreAgentModelProfile]? {
        FlotillaCore.parseClaudeInitializeModels(output: output)?.map(CoreAgentModelProfile.fromCore)
    }

    public static func parseCodexModelCatalog(_ output: String) -> [CoreAgentModelProfile]? {
        FlotillaCore.parseCodexModelCatalog(output: output)?.map(CoreAgentModelProfile.fromCore)
    }

    public static func parseOpenCodeModelList(_ output: String) -> [String] {
        FlotillaCore.parseOpencodeModelList(output: output)
    }

    public static func parseOpenCodeVerboseModelList(_ output: String) -> [CoreAgentModelProfile] {
        FlotillaCore.parseOpencodeVerboseModelList(output: output).map(CoreAgentModelProfile.fromCore)
    }

    public static func parseAntigravityModelEntries(_ output: String) -> [(slug: String, displayName: String?)] {
        FlotillaCore.parseAntigravityModelEntries(output: output).map { ($0.slug, $0.displayName) }
    }

    public static func parseAntigravityEffortLevels(_ output: String) -> [SessionKit.AgentEffort] {
        FlotillaCore.parseAntigravityEffortLevels(output: output).map(SessionKit.AgentEffort.init)
    }

    public static func parseCursorModelList(_ output: String) -> [(slug: String, displayName: String?)] {
        FlotillaCore.parseCursorModelList(output: output).map { ($0.slug, $0.displayName) }
    }

    public static func groupAntigravityModels(_ entries: [(slug: String, displayName: String?)]) -> [CoreModelFamily] {
        FlotillaCore.groupAntigravityModels(entries: entries.map {
            ModelSlugEntry(slug: $0.slug, displayName: $0.displayName)
        }).map(CoreModelFamily.fromCore)
    }

    public static func groupCursorModels(_ entries: [(slug: String, displayName: String?)]) -> [CoreModelFamily] {
        FlotillaCore.groupCursorModels(entries: entries.map {
            ModelSlugEntry(slug: $0.slug, displayName: $0.displayName)
        }).map(CoreModelFamily.fromCore)
    }

    public static func cursorFamilyDisplayName(from raw: String) -> String {
        FlotillaCore.cursorFamilyDisplayName(raw: raw)
    }

    public static func fetchProfiles(
        for agent: SessionKit.AgentKind,
        openCodeSubscription: CoreOpenCodeSubscription = .none,
        timeoutMilliseconds: UInt64 = 6_000
    ) -> [CoreAgentModelProfile] {
        FlotillaCore.fetchModelProfiles(
            agent: FlotillaCore.AgentKind(agent),
            openCodeSubscription: openCodeSubscription.toCore(),
            timeoutMs: timeoutMilliseconds
        ).map(CoreAgentModelProfile.fromCore)
    }

    public static func fetchFamilies(
        for agent: SessionKit.AgentKind,
        openCodeSubscription: CoreOpenCodeSubscription = .none,
        timeoutMilliseconds: UInt64 = 6_000
    ) -> [CoreModelFamily] {
        FlotillaCore.fetchModelFamilies(
            agent: FlotillaCore.AgentKind(agent),
            openCodeSubscription: openCodeSubscription.toCore(),
            timeoutMs: timeoutMilliseconds
        ).map(CoreModelFamily.fromCore)
    }

    public static func fetchProfiles(
        for agent: SessionKit.AgentKind,
        openCodeSubscription: CoreOpenCodeSubscription = .none,
        timeoutMilliseconds: UInt64 = 6_000,
        runner: CoreAgentCommandRunner
    ) -> [CoreAgentModelProfile] {
        FlotillaCore.fetchModelProfilesWithRunner(
            agent: FlotillaCore.AgentKind(agent),
            openCodeSubscription: openCodeSubscription.toCore(),
            timeoutMs: timeoutMilliseconds,
            runner: RunnerAdapter(runner: runner)
        ).map(CoreAgentModelProfile.fromCore)
    }

    public static func fetchFamilies(
        for agent: SessionKit.AgentKind,
        openCodeSubscription: CoreOpenCodeSubscription = .none,
        timeoutMilliseconds: UInt64 = 6_000,
        runner: CoreAgentCommandRunner
    ) -> [CoreModelFamily] {
        FlotillaCore.fetchModelFamiliesWithRunner(
            agent: FlotillaCore.AgentKind(agent),
            openCodeSubscription: openCodeSubscription.toCore(),
            timeoutMs: timeoutMilliseconds,
            runner: RunnerAdapter(runner: runner)
        ).map(CoreModelFamily.fromCore)
    }
}

public struct CoreAgentCommandResult: Sendable, Equatable {
    public let exitCode: Int32
    public let stdout: String
    public let stderr: String

    public init(exitCode: Int32, stdout: String, stderr: String) {
        self.exitCode = exitCode
        self.stdout = stdout
        self.stderr = stderr
    }
}

public protocol CoreAgentCommandRunner: AnyObject, Sendable {
    func locate(binary: String) -> String?
    func run(executable: String, arguments: [String], input: Data?, timeoutMilliseconds: UInt64) -> CoreAgentCommandResult?
}

private final class RunnerAdapter: FlotillaCore.AgentCommandRunner {
    private let runner: CoreAgentCommandRunner

    init(runner: CoreAgentCommandRunner) {
        self.runner = runner
    }

    func locate(binary: String) -> String? {
        runner.locate(binary: binary)
    }

    func run(executable: String, arguments: [String], input: Data?, timeoutMs: UInt64) -> FlotillaCore.AgentCommandResult? {
        guard let result = runner.run(
            executable: executable,
            arguments: arguments,
            input: input,
            timeoutMilliseconds: timeoutMs
        ) else {
            return nil
        }
        return FlotillaCore.AgentCommandResult(
            exitCode: result.exitCode,
            stdout: result.stdout,
            stderr: result.stderr
        )
    }
}

public enum CoreOpenCodeSubscription: String, Sendable, Equatable {
    case none
    case zen
    case go

    fileprivate func toCore() -> FlotillaCore.OpenCodeSubscription {
        switch self {
        case .none: .none
        case .zen: .zen
        case .go: .go
        }
    }
}

// MARK: - FFI Enum Conversions

extension SessionKit.AgentKind {
    init(_ ffi: FlotillaCore.AgentKind) {
        switch ffi {
        case .claudeCode: self = .claudeCode
        case .codexCli: self = .codexCLI
        case .openCode: self = .openCode
        case .antigravity: self = .antigravity
        case .cursorAgent: self = .cursorAgent
        case .pi: self = .pi
        }
    }
}

extension FlotillaCore.AgentKind {
    init(_ swift: SessionKit.AgentKind) {
        switch swift {
        case .claudeCode: self = .claudeCode
        case .codexCLI: self = .codexCli
        case .openCode: self = .openCode
        case .antigravity: self = .antigravity
        case .cursorAgent: self = .cursorAgent
        case .pi: self = .pi
        }
    }
}

extension SessionKit.AgentEffort {
    init(_ ffi: FlotillaCore.AgentEffort) {
        switch ffi {
        case .off: self = .off
        case .minimal: self = .minimal
        case .low: self = .low
        case .medium: self = .medium
        case .high: self = .high
        case .xhigh: self = .xhigh
        case .max: self = .max
        case .ultra: self = .ultra
        }
    }
}

extension FlotillaCore.AgentEffort {
    init(_ swift: SessionKit.AgentEffort) {
        switch swift {
        case .off: self = .off
        case .minimal: self = .minimal
        case .low: self = .low
        case .medium: self = .medium
        case .high: self = .high
        case .xhigh: self = .xhigh
        case .max: self = .max
        case .ultra: self = .ultra
        }
    }
}

extension SessionKit.SessionMode {
    init(_ ffi: FlotillaCore.SessionMode) {
        switch ffi {
        case .act: self = .act
        case .plan: self = .plan
        }
    }
}

extension FlotillaCore.SessionMode {
    init(_ swift: SessionKit.SessionMode) {
        switch swift {
        case .act: self = .act
        case .plan: self = .plan
        }
    }
}

extension SessionKit.SessionStatus {
    init(_ ffi: FlotillaCore.SessionStatus) {
        switch ffi {
        case .working: self = .working
        case .waitingForInput: self = .waitingForInput
        case .readyForReview: self = .readyForReview
        case .crashed: self = .crashed
        }
    }
}

extension FlotillaCore.SessionStatus {
    init(_ swift: SessionKit.SessionStatus) {
        switch swift {
        case .working: self = .working
        case .waitingForInput: self = .waitingForInput
        case .readyForReview: self = .readyForReview
        case .crashed: self = .crashed
        }
    }
}

extension SessionKit.SessionWaitingReason {
    init(_ ffi: FlotillaCore.SessionWaitingReason) {
        switch ffi {
        case .permission: self = .permission
        case .question: self = .question
        case .planApproval: self = .planApproval
        case .ci: self = .ci
        }
    }
}

extension FlotillaCore.SessionWaitingReason {
    init(_ swift: SessionKit.SessionWaitingReason) {
        switch swift {
        case .permission: self = .permission
        case .question: self = .question
        case .planApproval: self = .planApproval
        case .ci: self = .ci
        }
    }
}
