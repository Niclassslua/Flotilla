import Foundation
import FlotillaCore

public struct AgentOverrides: Codable, Equatable, Sendable {
    public var paths: [String: String]
    public var arguments: [String: [String]]

    public init(paths: [String: String] = [:], arguments: [String: [String]] = [:]) {
        self.paths = paths
        self.arguments = arguments
    }
}

public enum AppearanceMode: String, Codable, CaseIterable, Sendable {
    case system, light, dark
}

public enum OpenCodeSubscription: String, Codable, CaseIterable, Sendable, Identifiable {
    case none, zen, go

    public var id: Self { self }

    public var displayName: String {
        switch self {
        case .none: "None"
        case .zen: "OpenCode Zen"
        case .go: "OpenCode Go"
        }
    }

    public var providerID: String? {
        switch self {
        case .none: nil
        case .zen: "opencode"
        case .go: "opencode-go"
        }
    }
}

public enum SessionNamingSource: String, Codable, CaseIterable, Sendable, Identifiable {
    case appleIntelligence, promptDerived, agentManaged

    public var id: Self { self }

    public var displayName: String {
        switch self {
        case .appleIntelligence: "Apple Intelligence"
        case .promptDerived: "Derived from prompt"
        case .agentManaged: "Chosen by the agent"
        }
    }
}

public enum CommitAttributionMode: String, Codable, CaseIterable, Sendable, Identifiable {
    case off, local, shared

    public var id: Self { self }

    public var displayName: String {
        switch self {
        case .off: "Off"
        case .local: "On this Mac"
        case .shared: "Shared in the repository"
        }
    }
}

public enum WorktreeOnSessionDelete: String, Codable, CaseIterable, Sendable, Identifiable {
    case keep, remove

    public var id: Self { self }

    public var displayName: String {
        switch self {
        case .keep: "Keep worktree"
        case .remove: "Remove worktree"
        }
    }

    public var deletesWorktree: Bool { self == .remove }
}

public struct SessionDefaults: Codable, Equatable, Sendable {
    public var createWorktreeByDefault: Bool
    public var defaultAgentRawValue: String
    public var namingSource: SessionNamingSource
    public var enabledAgentRawValues: [String]?

    public init(
        createWorktreeByDefault: Bool = true,
        defaultAgentRawValue: String = "claudeCode",
        namingSource: SessionNamingSource = .appleIntelligence,
        enabledAgentRawValues: [String]? = nil
    ) {
        self.createWorktreeByDefault = createWorktreeByDefault
        self.defaultAgentRawValue = defaultAgentRawValue
        self.namingSource = namingSource
        self.enabledAgentRawValues = enabledAgentRawValues
    }
}

public struct TerminalPreferences: Codable, Equatable, Sendable {
    public var fontSize: Double
    public var optionActsAsMeta: Bool
    public var scrollSpeed: Double
    public var gpuRendering: Bool
    public var editorFontSize: Double
    public var backgroundOpacity: Double

    public init(
        fontSize: Double = 14,
        optionActsAsMeta: Bool = true,
        scrollSpeed: Double = 1,
        gpuRendering: Bool = false,
        editorFontSize: Double = 13,
        backgroundOpacity: Double = 0.42
    ) {
        self.fontSize = fontSize
        self.optionActsAsMeta = optionActsAsMeta
        self.scrollSpeed = scrollSpeed
        self.gpuRendering = gpuRendering
        self.editorFontSize = editorFontSize
        self.backgroundOpacity = backgroundOpacity
    }
}

public enum NotificationDelivery: String, Codable, CaseIterable, Sendable, Identifiable {
    case never, onlyWhenNotActive, always

    public var id: Self { self }

    public var displayName: String {
        switch self {
        case .never: "Never"
        case .onlyWhenNotActive: "Only when not active"
        case .always: "Always"
        }
    }
}

public struct NotificationPreferences: Codable, Equatable, Sendable {
    public var delivery: NotificationDelivery
    public var waitingForInputEnabled: Bool
    public var finishedEnabled: Bool
    public var ciFailedEnabled: Bool
    public var dockBadgeEnabled: Bool
    public var menuBarExtraEnabled: Bool

    public init(
        delivery: NotificationDelivery = .always,
        waitingForInputEnabled: Bool = true,
        finishedEnabled: Bool = true,
        ciFailedEnabled: Bool = true,
        dockBadgeEnabled: Bool = true,
        menuBarExtraEnabled: Bool = true
    ) {
        self.delivery = delivery
        self.waitingForInputEnabled = waitingForInputEnabled
        self.finishedEnabled = finishedEnabled
        self.ciFailedEnabled = ciFailedEnabled
        self.dockBadgeEnabled = dockBadgeEnabled
        self.menuBarExtraEnabled = menuBarExtraEnabled
    }

    public func shouldDeliver(isActive: Bool) -> Bool {
        switch delivery {
        case .never: false
        case .onlyWhenNotActive: !isActive
        case .always: true
        }
    }

    public func shouldNotifyWaitingForInput(isActive: Bool) -> Bool {
        waitingForInputEnabled && shouldDeliver(isActive: isActive)
    }

    public func shouldNotifyCIFailed(isActive: Bool) -> Bool {
        ciFailedEnabled && shouldDeliver(isActive: isActive)
    }

    public func shouldNotifySessionFinished(isActive: Bool) -> Bool {
        finishedEnabled && shouldDeliver(isActive: isActive)
    }

    public var isConfiguredToNotify: Bool {
        delivery != .never && (waitingForInputEnabled || finishedEnabled || ciFailedEnabled)
    }
}

public struct GitPreferences: Codable, Equatable, Sendable {
    public var deleteBranchWithWorktree: Bool
    public var worktreeOnSessionDelete: WorktreeOnSessionDelete
    public var fetchBeforeCreatingWorktree: Bool
    public var highlightUnseenCommits: Bool
    public var defaultCommitAttribution: CommitAttributionMode
    public var projectCommitAttribution: [String: CommitAttributionMode]
    public var showCIBeforeSessionCommits: Bool

    public init(
        deleteBranchWithWorktree: Bool = true,
        worktreeOnSessionDelete: WorktreeOnSessionDelete = .keep,
        fetchBeforeCreatingWorktree: Bool = false,
        highlightUnseenCommits: Bool = true,
        defaultCommitAttribution: CommitAttributionMode = .local,
        projectCommitAttribution: [String: CommitAttributionMode] = [:],
        showCIBeforeSessionCommits: Bool = false
    ) {
        self.deleteBranchWithWorktree = deleteBranchWithWorktree
        self.worktreeOnSessionDelete = worktreeOnSessionDelete
        self.fetchBeforeCreatingWorktree = fetchBeforeCreatingWorktree
        self.highlightUnseenCommits = highlightUnseenCommits
        self.defaultCommitAttribution = defaultCommitAttribution
        self.projectCommitAttribution = projectCommitAttribution
        self.showCIBeforeSessionCommits = showCIBeforeSessionCommits
    }

    public func commitAttributionMode(forProject projectID: UUID?) -> CommitAttributionMode {
        guard let projectID, let chosen = projectCommitAttribution[projectID.uuidString] else {
            return defaultCommitAttribution
        }
        return chosen
    }

    public init(from decoder: any Decoder) throws {
        self = try AppSettings.decodeSection(from: decoder, key: "git", extract: \.git)
    }
}

public struct HomeWidgetEntry: Codable, Equatable, Hashable, Sendable, Identifiable {
    public static let currentVersion = 1

    public var id: UUID
    public var kind: String
    public var size: String
    public var config: HomeWidgetConfig

    public init(id: UUID = UUID(), kind: String, size: String, config: HomeWidgetConfig = HomeWidgetConfig()) {
        self.id = id
        self.kind = kind
        self.size = size
        self.config = config
    }
}

public struct HomeWidgetConfig: Codable, Equatable, Hashable, Sendable {
    public var projectID: String?
    public var timeWindowDays: Int?
    public var agent: String?

    public init(projectID: String? = nil, timeWindowDays: Int? = nil, agent: String? = nil) {
        self.projectID = projectID
        self.timeWindowDays = timeWindowDays
        self.agent = agent
    }

    public var isDefault: Bool { projectID == nil && timeWindowDays == nil && agent == nil }
}

public struct WorkspacePreferences: Codable, Equatable, Sendable {
    public var gridColumnCount: Int
    public var gridRowCount: Int
    public var gridSelectedSessionIDs: [String]
    public var gridDimEnabled: Bool
    public var gridDimIntensity: Double
    public var sidebarRailLabels: Bool
    public var sessionGroup: String
    public var homeWidgets: [HomeWidgetEntry]?

    public init(
        gridColumnCount: Int = 3,
        gridRowCount: Int = 2,
        gridSelectedSessionIDs: [String] = [],
        gridDimEnabled: Bool = false,
        gridDimIntensity: Double = 0.4,
        sidebarRailLabels: Bool = false,
        sessionGroup: String = "all",
        homeWidgets: [HomeWidgetEntry]? = nil
    ) {
        self.gridColumnCount = gridColumnCount
        self.gridRowCount = gridRowCount
        self.gridSelectedSessionIDs = gridSelectedSessionIDs
        self.gridDimEnabled = gridDimEnabled
        self.gridDimIntensity = gridDimIntensity
        self.sidebarRailLabels = sidebarRailLabels
        self.sessionGroup = sessionGroup
        self.homeWidgets = homeWidgets
    }
}

public struct AppSettings: Codable, Equatable, Sendable {
    public var agentOverrides: AgentOverrides
    public var openCodeSubscription: OpenCodeSubscription
    public var worktreeBaseDirectory: String
    public var appearance: AppearanceMode
    public var liquidGlassEnabled: Bool
    public var accentColor: String
    public var workspace: WorkspacePreferences
    public var sessionDefaults: SessionDefaults
    public var terminal: TerminalPreferences
    public var notifications: NotificationPreferences
    public var git: GitPreferences
    public var onboardingVersion: Int

    public init(
        agentOverrides: AgentOverrides = AgentOverrides(),
        openCodeSubscription: OpenCodeSubscription = .none,
        worktreeBaseDirectory: String = "",
        appearance: AppearanceMode = .system,
        liquidGlassEnabled: Bool = false,
        accentColor: String = "original",
        workspace: WorkspacePreferences = WorkspacePreferences(),
        sessionDefaults: SessionDefaults = SessionDefaults(),
        terminal: TerminalPreferences = TerminalPreferences(),
        notifications: NotificationPreferences = NotificationPreferences(),
        git: GitPreferences = GitPreferences(),
        onboardingVersion: Int = 0
    ) {
        self.agentOverrides = agentOverrides
        self.openCodeSubscription = openCodeSubscription
        self.worktreeBaseDirectory = worktreeBaseDirectory
        self.appearance = appearance
        self.liquidGlassEnabled = liquidGlassEnabled
        self.accentColor = accentColor
        self.workspace = workspace
        self.sessionDefaults = sessionDefaults
        self.terminal = terminal
        self.notifications = notifications
        self.git = git
        self.onboardingVersion = onboardingVersion
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.singleValueContainer()
        let rawValue = try container.decode(RawJSONValue.self)
        let data = try JSONSerialization.data(withJSONObject: rawValue.foundationObject)
        let decoded = decodeSettingsJson(raw: data, defaultWorktreeBaseDir: "")
        self.init(core: decoded.settings)
    }

    static func decodeSection<T>(from decoder: any Decoder, key: String, extract: (AppSettings) -> T) throws -> T {
        let container = try decoder.singleValueContainer()
        let rawValue = try container.decode(RawJSONValue.self)
        let data = try JSONSerialization.data(withJSONObject: [key: rawValue.foundationObject])
        let decoded = decodeSettingsJson(raw: data, defaultWorktreeBaseDir: "")
        return extract(AppSettings(core: decoded.settings))
    }

    public func encode(to encoder: any Encoder) throws {
        let data = try encodeSettingsJson(settings: toCore(), existingRaw: nil)
        let obj = try JSONSerialization.jsonObject(with: data)
        var container = encoder.singleValueContainer()
        try container.encode(RawJSONValue(foundationObject: obj))
    }

    init(core: CoreAppSettings) {
        self.agentOverrides = AgentOverrides(
            paths: core.agentOverrides.paths,
            arguments: core.agentOverrides.arguments
        )
        self.openCodeSubscription = Self.subscription(core.openCodeSubscription)
        self.worktreeBaseDirectory = core.worktreeBaseDirectory
        self.appearance = Self.appearanceMode(core.appearance)
        self.liquidGlassEnabled = core.liquidGlassEnabled
        self.accentColor = core.accentColor
        self.workspace = WorkspacePreferences(
            gridColumnCount: Int(core.workspace.gridColumnCount),
            gridRowCount: Int(core.workspace.gridRowCount),
            gridSelectedSessionIDs: core.workspace.gridSelectedSessionIds,
            gridDimEnabled: core.workspace.gridDimEnabled,
            gridDimIntensity: core.workspace.gridDimIntensity,
            sidebarRailLabels: core.workspace.sidebarRailLabels,
            sessionGroup: core.workspace.sessionGroup,
            homeWidgets: core.workspace.homeWidgets?.compactMap { entry in
                guard let id = UUID(uuidString: entry.id) else { return nil }
                return HomeWidgetEntry(
                    id: id,
                    kind: entry.kind,
                    size: entry.size,
                    config: HomeWidgetConfig(
                        projectID: entry.config.projectId,
                        timeWindowDays: entry.config.timeWindowDays.map(Int.init),
                        agent: entry.config.agent
                    )
                )
            }
        )
        self.sessionDefaults = SessionDefaults(
            createWorktreeByDefault: core.sessionDefaults.createWorktreeByDefault,
            defaultAgentRawValue: core.sessionDefaults.defaultAgentRawValue,
            namingSource: Self.namingSource(core.sessionDefaults.namingSource),
            enabledAgentRawValues: core.sessionDefaults.enabledAgentRawValues
        )
        self.terminal = TerminalPreferences(
            fontSize: core.terminal.fontSize,
            optionActsAsMeta: core.terminal.optionActsAsMeta,
            scrollSpeed: core.terminal.scrollSpeed,
            gpuRendering: core.terminal.gpuRendering,
            editorFontSize: core.terminal.editorFontSize,
            backgroundOpacity: core.terminal.backgroundOpacity
        )
        self.notifications = NotificationPreferences(
            delivery: Self.notificationDelivery(core.notifications.delivery),
            waitingForInputEnabled: core.notifications.waitingForInputEnabled,
            finishedEnabled: core.notifications.finishedEnabled,
            ciFailedEnabled: core.notifications.ciFailedEnabled,
            dockBadgeEnabled: core.notifications.dockBadgeEnabled,
            menuBarExtraEnabled: core.notifications.menuBarExtraEnabled
        )
        self.git = GitPreferences(
            deleteBranchWithWorktree: core.git.deleteBranchWithWorktree,
            worktreeOnSessionDelete: Self.worktreeDeleteMode(core.git.worktreeOnSessionDelete),
            fetchBeforeCreatingWorktree: core.git.fetchBeforeCreatingWorktree,
            highlightUnseenCommits: core.git.highlightUnseenCommits,
            defaultCommitAttribution: Self.attributionMode(core.git.defaultCommitAttribution),
            projectCommitAttribution: core.git.projectCommitAttribution.mapValues(Self.attributionMode),
            showCIBeforeSessionCommits: core.git.showCiBeforeSessionCommits
        )
        self.onboardingVersion = Int(core.onboardingVersion)
    }

    public func toCore() -> CoreAppSettings {
        CoreAppSettings(
            agentOverrides: CoreAgentOverrides(paths: agentOverrides.paths, arguments: agentOverrides.arguments),
            openCodeSubscription: Self.coreSubscription(openCodeSubscription),
            worktreeBaseDirectory: worktreeBaseDirectory,
            appearance: Self.coreAppearanceMode(appearance),
            liquidGlassEnabled: liquidGlassEnabled,
            accentColor: accentColor,
            workspace: CoreWorkspacePreferences(
                gridColumnCount: Int64(workspace.gridColumnCount),
                gridRowCount: Int64(workspace.gridRowCount),
                gridSelectedSessionIds: workspace.gridSelectedSessionIDs,
                gridDimEnabled: workspace.gridDimEnabled,
                gridDimIntensity: workspace.gridDimIntensity,
                sidebarRailLabels: workspace.sidebarRailLabels,
                sessionGroup: workspace.sessionGroup,
                homeWidgets: workspace.homeWidgets?.map {
                    CoreHomeWidgetEntry(
                        id: $0.id.uuidString,
                        kind: $0.kind,
                        size: $0.size,
                        config: CoreHomeWidgetConfig(
                            projectId: $0.config.projectID,
                            timeWindowDays: $0.config.timeWindowDays.map(Int64.init),
                            agent: $0.config.agent
                        )
                    )
                }
            ),
            sessionDefaults: CoreSessionDefaults(
                createWorktreeByDefault: sessionDefaults.createWorktreeByDefault,
                defaultAgentRawValue: sessionDefaults.defaultAgentRawValue,
                namingSource: Self.coreNamingSource(sessionDefaults.namingSource),
                enabledAgentRawValues: sessionDefaults.enabledAgentRawValues
            ),
            terminal: CoreTerminalPreferences(
                fontSize: terminal.fontSize,
                optionActsAsMeta: terminal.optionActsAsMeta,
                scrollSpeed: terminal.scrollSpeed,
                gpuRendering: terminal.gpuRendering,
                editorFontSize: terminal.editorFontSize,
                backgroundOpacity: terminal.backgroundOpacity
            ),
            notifications: CoreNotificationPreferences(
                delivery: Self.coreNotificationDelivery(notifications.delivery),
                waitingForInputEnabled: notifications.waitingForInputEnabled,
                finishedEnabled: notifications.finishedEnabled,
                ciFailedEnabled: notifications.ciFailedEnabled,
                dockBadgeEnabled: notifications.dockBadgeEnabled,
                menuBarExtraEnabled: notifications.menuBarExtraEnabled
            ),
            git: CoreGitPreferences(
                deleteBranchWithWorktree: git.deleteBranchWithWorktree,
                worktreeOnSessionDelete: Self.coreWorktreeDeleteMode(git.worktreeOnSessionDelete),
                fetchBeforeCreatingWorktree: git.fetchBeforeCreatingWorktree,
                highlightUnseenCommits: git.highlightUnseenCommits,
                defaultCommitAttribution: Self.coreAttributionMode(git.defaultCommitAttribution),
                projectCommitAttribution: git.projectCommitAttribution.mapValues(Self.coreAttributionMode),
                showCiBeforeSessionCommits: git.showCIBeforeSessionCommits
            ),
            onboardingVersion: Int64(onboardingVersion)
        )
    }

    private static func subscription(_ c: FlotillaCore.OpenCodeSubscription) -> SettingsKit.OpenCodeSubscription {
        switch c { case .none: .none case .zen: .zen case .go: .go }
    }
    private static func coreSubscription(_ s: SettingsKit.OpenCodeSubscription) -> FlotillaCore.OpenCodeSubscription {
        switch s { case .none: .none case .zen: .zen case .go: .go }
    }
    private static func appearanceMode(_ c: CoreAppearanceMode) -> AppearanceMode {
        switch c { case .system: .system case .light: .light case .dark: .dark }
    }
    private static func coreAppearanceMode(_ m: AppearanceMode) -> CoreAppearanceMode {
        switch m { case .system: .system case .light: .light case .dark: .dark }
    }
    private static func namingSource(_ c: CoreSessionNamingSource) -> SessionNamingSource {
        switch c { case .appleIntelligence: .appleIntelligence case .promptDerived: .promptDerived case .agentManaged: .agentManaged }
    }
    private static func coreNamingSource(_ s: SessionNamingSource) -> CoreSessionNamingSource {
        switch s { case .appleIntelligence: .appleIntelligence case .promptDerived: .promptDerived case .agentManaged: .agentManaged }
    }
    private static func notificationDelivery(_ c: CoreNotificationDelivery) -> NotificationDelivery {
        switch c { case .never: .never case .onlyWhenNotActive: .onlyWhenNotActive case .always: .always }
    }
    private static func coreNotificationDelivery(_ d: NotificationDelivery) -> CoreNotificationDelivery {
        switch d { case .never: .never case .onlyWhenNotActive: .onlyWhenNotActive case .always: .always }
    }
    private static func worktreeDeleteMode(_ c: CoreWorktreeOnSessionDelete) -> WorktreeOnSessionDelete {
        switch c { case .keep: .keep case .remove: .remove }
    }
    private static func coreWorktreeDeleteMode(_ m: WorktreeOnSessionDelete) -> CoreWorktreeOnSessionDelete {
        switch m { case .keep: .keep case .remove: .remove }
    }
    private static func attributionMode(_ c: CoreCommitAttributionMode) -> CommitAttributionMode {
        switch c { case .off: .off case .local: .local case .shared: .shared }
    }
    private static func coreAttributionMode(_ c: CommitAttributionMode) -> CoreCommitAttributionMode {
        switch c { case .off: .off case .local: .local case .shared: .shared }
    }
}

private enum RawJSONValue: Codable {
    case null
    case bool(Bool)
    case number(Double)
    case int(Int64)
    case string(String)
    case array([RawJSONValue])
    case object([String: RawJSONValue])

    init(from decoder: any Decoder) throws {
        let c = try decoder.singleValueContainer()
        if c.decodeNil() { self = .null }
        else if let b = try? c.decode(Bool.self) { self = .bool(b) }
        else if let i = try? c.decode(Int64.self) { self = .int(i) }
        else if let d = try? c.decode(Double.self) { self = .number(d) }
        else if let s = try? c.decode(String.self) { self = .string(s) }
        else if let a = try? c.decode([RawJSONValue].self) { self = .array(a) }
        else if let o = try? c.decode([String: RawJSONValue].self) { self = .object(o) }
        else { throw DecodingError.dataCorruptedError(in: c, debugDescription: "Unsupported JSON value") }
    }

    func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .null: try c.encodeNil()
        case .bool(let b): try c.encode(b)
        case .int(let i): try c.encode(i)
        case .number(let d): try c.encode(d)
        case .string(let s): try c.encode(s)
        case .array(let a): try c.encode(a)
        case .object(let o): try c.encode(o)
        }
    }

    init(foundationObject: Any) {
        if foundationObject is NSNull { self = .null }
        else if let num = foundationObject as? NSNumber {
            if CFGetTypeID(num) == CFBooleanGetTypeID() { self = .bool(num.boolValue) }
            else if CFNumberIsFloatType(num) { self = .number(num.doubleValue) }
            else { self = .int(num.int64Value) }
        } else if let s = foundationObject as? String { self = .string(s) }
        else if let a = foundationObject as? [Any] { self = .array(a.map(Self.init(foundationObject:))) }
        else if let d = foundationObject as? [String: Any] { self = .object(d.mapValues(Self.init(foundationObject:))) }
        else { self = .null }
    }

    var foundationObject: Any {
        switch self {
        case .null: NSNull()
        case .bool(let b): b
        case .int(let i): i
        case .number(let d): d
        case .string(let s): s
        case .array(let a): a.map(\.foundationObject)
        case .object(let o): o.mapValues(\.foundationObject)
        }
    }
}
