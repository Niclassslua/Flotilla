import SwiftUI
import AppKit
import UserNotifications
import GitKit
import ProcessKit
import SessionKit
import SettingsKit
import DesignSystem
import HooksKit
import FlotillaCore
import os

@main
struct FlotillaApp: App {
    @NSApplicationDelegateAdaptor(TerminationDelegate.self) private var terminationDelegate
    @State private var store: AppStore
    @State private var terminalManager: TerminalManager
    @State private var notificationCoordinator: NotificationCoordinator
    @State private var settingsViewModel: SettingsViewModel
    @State private var startupCheck: StartupCheckViewModel
    @State private var navigator: WorkspaceNavigator
    @State private var notificationDelegate: FlotillaNotificationDelegate
    @State private var companionHost: CompanionHost
    @State private var dockBadge: DockBadgeController
    /// Shared by the shell's inspector and the screenshot window.
    @State private var screenshotMonitor = AgentScreenshotMonitor()

    /// Held so the review scene — which is not a descendant of the shell and
    /// therefore inherits nothing from it — can build its own view model.
    private let gitService: any GitServiceProtocol
    private let sessionRepository: any SessionRepository
    private let foregroundNotificationGate: OSAllocatedUnfairLock<Bool>
    /// UI tests query the app's own windows and menus; a status item would be
    /// extra system-wide chrome they neither need nor control.
    private let showsMenuBarExtra: Bool

    /// Named so surfaces outside the window — the menu bar extra — can reopen
    /// the workspace after it has been closed.
    static let mainWindowSceneID = "main"

    private static let isBoardDemo = FleetFixtureLoader.isDemo

    @_silgen_name("InstallViewBridgeCrashGuard")
    private static func installViewBridgeCrashGuard()

    init() {
#if FLOTILLA_EPHEMERAL
        // AppKit creates its split-view and window autosave keys before the
        // SwiftUI content is interactive. Clear this build's isolated domain
        // first so no stale geometry can influence the initial layout; the
        // EphemeralWindowStateDisabler then prevents those keys being saved
        // again once the native views exist.
        if let bundleID = Bundle.main.bundleIdentifier {
            UserDefaults.standard.removePersistentDomain(forName: bundleID)
        }
#endif

        // Before anything else can race a `make install` swap — the relaunch
        // banner compares this snapshot to the on-disk executable.
        InstalledBuildMonitor.recordLaunchIdentity()

        Self.installViewBridgeCrashGuard()

        // Flotilla is a single-window workspace app with its own navigation
        // model; suppress AppKit's automatic window tabbing so the View menu
        // never shows "Show Tab Bar" / "Show All Tabs".
        NSWindow.allowsAutomaticWindowTabbing = false

        let environment = AppEnvironment()
        let settingsStore: any SettingsStoring
#if FLOTILLA_EPHEMERAL
        settingsStore = EphemeralSettingsStore(
            defaultWorktreeBaseDirectory: environment.worktreeBaseDirectory.path
        )
#else
        if environment.isUITesting {
            // A unique suite prevents one UI-test launch from leaking layout,
            // paths, or appearance into another launch or the user's app.
            let testSuite = ProcessInfo.processInfo.environment["UI_TESTING_SETTINGS_SUITE"]
                .flatMap { $0.hasPrefix("FlotillaUITests-") ? $0 : nil }
                ?? "FlotillaUITests-\(ProcessInfo.processInfo.processIdentifier)"
            let defaults = UserDefaults(suiteName: testSuite)!
            settingsStore = UserDefaultsSettingsStore(
                defaults: defaults,
                defaultWorktreeBaseDirectory: environment.worktreeBaseDirectory.path
            )
        } else {
            settingsStore = UserDefaultsSettingsStore(
                defaultWorktreeBaseDirectory: environment.worktreeBaseDirectory.path
            )
        }
#endif
        let settingsViewModel = SettingsViewModel(store: settingsStore)
        if !environment.isUITesting && !environment.isBoardDemo {
            let configuredPath = settingsViewModel.settings.worktreeBaseDirectory
            if !configuredPath.isEmpty {
                GitService.sweepWorktreeTrash(in: URL(fileURLWithPath: configuredPath))
            }
        }
        _settingsViewModel = State(initialValue: settingsViewModel)
        let locator: any ExecutableLocating = environment.isUITesting
            ? UITestExecutableLocator()
            : PATHExecutableLocator()
        let corePilot: (any CorePilotDriving)?
        var coreStartupError: String?
        if let rustCoreConfig = environment.rustCoreConfig {
            do {
                let adapter = try CoreProjectionAdapter(config: rustCoreConfig)
                try adapter.send(.updateSettings(settings: settingsViewModel.settings.toCore()))
                settingsViewModel.onSettingsChanged = { [weak adapter] updated in
                    try? adapter?.send(.updateSettings(settings: updated.toCore()))
                }
                corePilot = CorePilotDriver(projection: adapter)
            } catch {
                corePilot = nil
                coreStartupError = "Rust Core pilot failed to start: \(error.localizedDescription)"
            }
        } else {
            corePilot = nil
        }

        let appStore = AppStore(
            repository: environment.sessionRepository,
            gitService: environment.gitService,
            ghService: environment.ghService,
            worktreeBaseDirectoryProvider: {
                let configuredPath = settingsViewModel.settings.worktreeBaseDirectory
                return configuredPath.isEmpty ? environment.worktreeBaseDirectory : URL(fileURLWithPath: configuredPath)
            },
            settingsProvider: { settingsViewModel.settings },
            nameGenerator: environment.isUITesting ? nil : AppleIntelligenceSessionNameGenerator(),
            corePilot: corePilot
        )
        OnboardingSheet.markExistingUser(
            settings: &settingsViewModel.settings,
            hasWorkspace: environment.isUITesting ? false : (!appStore.projects.isEmpty || !appStore.sessions.isEmpty)
        )
        appStore.lastOperationError = coreStartupError ?? environment.startupWarning
        settingsViewModel.deleteLocalAttributionRecords = { [appStore] in
            appStore.commitAttribution.deleteLocalRecords()
        }
        _store = State(initialValue: appStore)
        TerminationDelegate.shutdown = { await appStore.shutdown() }

        if Self.isBoardDemo && FleetFixtureLoader.fixtureName == nil {
            BoardDemoFixtures.seedPermissions(into: appStore.permissionLogStore)
            BoardDemoFixtures.seedCI(into: appStore.ciStatusStore)
        }
        _startupCheck = State(initialValue: StartupCheckViewModel(
            settings: settingsViewModel.settings,
            locator: locator
        ))
        let terminalManager = TerminalManager()
        _terminalManager = State(initialValue: terminalManager)
        let screenReader = SessionScreenReader(
            terminalManager: terminalManager,
            tmuxExecutable: locator.locate("tmux")
        )
        let notificationCoordinator = NotificationCoordinator(
            store: appStore,
            isConfiguredToNotify: {
                settingsViewModel.settings.notifications.isConfiguredToNotify
            },
            notificationsEnabled: {
                let isActive = NSApp?.isActive ?? true
                return settingsViewModel.settings.notifications.shouldNotifyWaitingForInput(isActive: isActive)
            }
        )
        _notificationCoordinator = State(initialValue: notificationCoordinator)

        let navigator = WorkspaceNavigator()
        _navigator = State(initialValue: navigator)

        let foregroundGate = OSAllocatedUnfairLock(initialState: settingsViewModel.settings.notifications.delivery == .always)
        foregroundNotificationGate = foregroundGate

        let notificationDelegate = FlotillaNotificationDelegate(
            navigator: navigator,
            onReply: { sessionID, text in
                appStore.process(for: sessionID)?.send(input: Data((text + "\n").utf8))
            },
            onFixCI: { sessionID in
                Task {
                    do {
                        try await appStore.ciStatusStore.sendFailuresToAgent(sessionID: sessionID)
                    } catch {
                        appStore.lastOperationError = "Couldn’t send the CI failure to the agent: \(error.localizedDescription)"
                    }
                }
            },
            shouldPresentInForeground: {
                foregroundGate.withLock { $0 }
            }
        )
        UNUserNotificationCenter.current().delegate = notificationDelegate
        _notificationDelegate = State(initialValue: notificationDelegate)

        gitService = environment.gitService
        sessionRepository = environment.sessionRepository
        _companionHost = State(initialValue: CompanionHost(
            store: appStore,
            gitService: environment.gitService,
            screenReader: environment.isUITesting ? nil : screenReader,
            defaults: environment.isUITesting ? UserDefaults(suiteName: "FlotillaUITests-companion-\(ProcessInfo.processInfo.processIdentifier)")! : .standard,
            openCodeSubscription: { settingsViewModel.settings.openCodeSubscription }
        ))

        appStore.onSessionFinished = { session in
            let isActive = NSApp?.isActive ?? true
            guard settingsViewModel.settings.notifications.shouldNotifySessionFinished(isActive: isActive) else { return }
            Task {
                await SystemNotificationDispatcher().notifySessionFinished(sessionTitle: session.title, sessionID: session.id)
            }
        }

        appStore.ciStatusStore.onFailure = { session, check in
            let isActive = NSApp?.isActive ?? true
            guard settingsViewModel.settings.notifications.shouldNotifyCIFailed(isActive: isActive) else { return }
            Task {
                await SystemNotificationDispatcher().notifyCIFailed(sessionTitle: session.title, checkName: check.name, sessionID: session.id)
            }
        }
        // Never from a test host: unit tests launch this app around them, and
        // polling would send real `gh` requests for the user's sessions.
        if !environment.isUITesting && !Self.isBoardDemo && NSClassFromString("XCTestCase") == nil {
            appStore.ciStatusStore.start()
        }

        let dockBadge = DockBadgeController(
            sessions: { appStore.sessions },
            ciFailing: { appStore.ciStatusStore.needsYouSessionIDs },
            isEnabled: { settingsViewModel.settings.notifications.dockBadgeEnabled }
        )
        dockBadge.start()
        _dockBadge = State(initialValue: dockBadge)
        showsMenuBarExtra = !environment.isUITesting

        // No-op unless FLOTILLA_PERF=1 — see PerfLog.
        MainThreadStallMonitor.shared.start()

        if environment.isUITesting,
           let sessionTitle = ProcessInfo.processInfo.environment["UI_TESTING_SIMULATE_WAITING_SESSION"] {
            appStore.simulateWaitingPromptForUITesting(sessionTitle: sessionTitle)
        }

        if environment.isUITesting,
           let sessionTitle = ProcessInfo.processInfo.environment["UI_TESTING_SIMULATE_CRASHED_SESSION"] {
            appStore.simulateCrashedSessionForUITesting(sessionTitle: sessionTitle)
        }

        if environment.isUITesting,
           let sessionTitle = ProcessInfo.processInfo.environment["UI_TESTING_SIMULATE_AGENT_EXIT"] {
            appStore.simulateAgentExitForUITesting(sessionTitle: sessionTitle)
            if let session = appStore.sessions.first(where: { $0.title == sessionTitle }) {
                navigator.selection = .session(session.id)
            }
        }

        // The review fixture has no live agent process, so its focused
        // surface is otherwise just a session bar over "Session Not
        // Running" — real, but easy to mistake for "there's nothing here"
        // when the Review action is a small icon in that bar. Land there
        // directly rather than making a manual run hunt through the sidebar.
        if environment.isUITesting,
           ProcessInfo.processInfo.environment["UI_TESTING_SIMULATE_REVIEW_SESSION"] == "1",
           let reviewSession = appStore.sessions.first(where: { $0.title == AppEnvironment.uiTestReviewSessionTitle }) {
            navigator.selection = .session(reviewSession.id)
        }
    }

    var body: some Scene {
        WindowGroup(id: Self.mainWindowSceneID) {
            FlotillaShell(
                store: store,
                terminalManager: terminalManager,
                navigator: navigator,
                notificationCoordinator: notificationCoordinator,
                startupCheck: startupCheck,
                settingsViewModel: settingsViewModel,
                // The demo fleet has no live PTYs, so the real screen
                // reader would report nothing and every card's output line
                // would render empty.
                screenReader: Self.isBoardDemo
                    ? BoardDemoScreenReader()
                    : SessionScreenReader(
                        terminalManager: terminalManager,
                        tmuxExecutable: PATHExecutableLocator().locate("tmux")
                    )
            )
            .environment(companionHost)
            .environment(screenshotMonitor)
            .preferredColorScheme(
                FleetFixtureLoader.fixtureName == nil
                    ? settingsViewModel.settings.appearance.colorScheme
                    : (FleetFixtureLoader.fixtureAppearance == "light" ? .light : .dark)
            )
            .environment(\.editorFontSize, settingsViewModel.settings.terminal.editorFontSize)
            .onChange(of: settingsViewModel.settings.notifications.delivery) { _, delivery in
                foregroundNotificationGate.withLock { $0 = (delivery == .always) }
                if delivery != .never { Task { await NotificationCoordinator.requestAuthorizationIfUndetermined() } }
            }
        }
        .windowToolbarStyle(.unified(showsTitle: false))
#if FLOTILLA_EPHEMERAL
        .restorationBehavior(.disabled)
#endif
        .commands {
            CommandGroup(replacing: .newItem) {
                Button("New Session…") {
                    navigator.presentedSheet = .createSession
                }
                .keyboardShortcut("n", modifiers: .command)
            }
            WorkspaceMenuCommands(store: store, navigator: navigator)
            CommandGroup(after: .help) {
                Button("Welcome to Flotilla (Beta)…") { navigator.presentedSheet = .onboarding }
            }
        }
        .defaultSize(width: 1_280, height: 820)
        .windowResizability(.contentMinSize)

        // A second window, not a panel in the shell: reviewing a diff is a
        // whole-screen activity, and a review outlives navigating the fleet.
        // Keyed by session ID so re-opening a session under review raises the
        // window it already has rather than making another.
        WindowGroup(id: SessionReviewWindow.sceneID, for: UUID.self) { $reviewedSessionID in
            if let reviewedSessionID {
                SessionReviewWindow(
                    sessionID: reviewedSessionID,
                    store: store,
                    gitService: gitService,
                    repository: sessionRepository,
                    onShowChecks: { navigator.requestChecks(for: $0) }
                )
                .preferredColorScheme(settingsViewModel.settings.appearance.colorScheme)
            }
        }
        .defaultSize(width: 1280, height: 860)
#if FLOTILLA_EPHEMERAL
        .restorationBehavior(.disabled)
#endif

        // Read-only view of a teammate's shared session, keyed by its ref and
        // snapshot so re-opening the same share raises its window.
        WindowGroup(id: SharedSessionViewer.sceneID, for: SharedSessionViewer.Target.self) { $target in
            if let target {
                SharedSessionViewer(target: target, store: store)
                    .preferredColorScheme(settingsViewModel.settings.appearance.colorScheme)
            }
        }
        .defaultSize(width: 860, height: 760)
#if FLOTILLA_EPHEMERAL
        .restorationBehavior(.disabled)
#endif

        // One non-modal viewer that follows whichever session the shell focuses.
        Window("Screenshots", id: AgentScreenshotWindow.sceneID) {
            AgentScreenshotWindow()
                .environment(screenshotMonitor)
                .preferredColorScheme(settingsViewModel.settings.appearance.colorScheme)
        }
        .defaultSize(width: 1100, height: 800)
#if FLOTILLA_EPHEMERAL
        .restorationBehavior(.disabled)
#endif

        MenuBarExtra(isInserted: menuBarExtraInserted) {
            FleetMenuBarMenu(store: store, navigator: navigator)
        } label: {
            FleetMenuBarLabel(store: store)
        }
        .menuBarExtraStyle(.menu)

        Settings {
            SettingsView(viewModel: settingsViewModel)
                .preferredColorScheme(settingsViewModel.settings.appearance.colorScheme)
                .environment(navigator)
                .environment(companionHost)
                .tint(FlotillaColors.accent)
        }
        .defaultSize(width: 800, height: 620)
#if FLOTILLA_EPHEMERAL
        .restorationBehavior(.disabled)
#endif
    }
}

extension FlotillaApp {
    /// Written back into the setting so that if the system removes the item,
    /// Settings shows it as off rather than disagreeing with the menu bar.
    private var menuBarExtraInserted: Binding<Bool> {
        Binding(
            get: { showsMenuBarExtra && settingsViewModel.settings.notifications.menuBarExtraEnabled },
            set: { newValue in
                // SwiftUI's status-item KVO echoes the current value back on
                // every scene update. An unchanged write still invalidates
                // `settings` (Observation notifies on any set), which re-runs
                // the App body, which re-applies the item and echoes again —
                // an unbounded loop that hangs or overflows the stack at launch.
                guard showsMenuBarExtra,
                      settingsViewModel.settings.notifications.menuBarExtraEnabled != newValue else { return }
                settingsViewModel.settings.notifications.menuBarExtraEnabled = newValue
            }
        )
    }
}

private struct UITestExecutableLocator: ExecutableLocating {
    func locate(_ name: String) -> URL? {
        name == "tmux" ? nil : URL(fileURLWithPath: "/usr/bin/env")
    }
}

extension AppearanceMode {
    var colorScheme: ColorScheme? {
        switch self {
        case .system: nil
        case .light: .light
        case .dark: .dark
        }
    }
}

@MainActor
final class TerminationDelegate: NSObject, NSApplicationDelegate {
    static var shutdown: (() async -> Void)?
    private var terminationPending = false

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard let shutdown = Self.shutdown else { return .terminateNow }
        guard !terminationPending else { return .terminateLater }
        terminationPending = true
        Task {
            await shutdown()
            sender.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }
}
