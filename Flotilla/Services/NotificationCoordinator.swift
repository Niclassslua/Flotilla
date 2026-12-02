import Foundation
import Observation
import UserNotifications
import os
import SessionKit
import HooksKit

/// Routes `AppStore.onWaitingNotification` to macOS `UNUserNotificationCenter`
/// and tracks the most recently notified session title for UI testing.
@Observable
@MainActor
final class NotificationCoordinator {
    private let dispatcher: NotificationDispatching
    private let notificationsEnabled: @MainActor () -> Bool

    private(set) var lastNotifiedSessionTitle: String?

    init(
        store: AppStore,
        dispatcher: NotificationDispatching = SystemNotificationDispatcher(),
        requestsAuthorization: Bool = true,
        isConfiguredToNotify: (@MainActor () -> Bool)? = nil,
        notificationsEnabled: @escaping @MainActor () -> Bool = { true }
    ) {
        self.dispatcher = dispatcher
        self.notificationsEnabled = notificationsEnabled

        let shouldObserve = !ProcessInfo.processInfo.environment.keys.contains("UI_TESTING")
            || ProcessInfo.processInfo.environment["UI_TESTING_SIMULATE_WAITING_SESSION"] != nil
        if shouldObserve {
            store.onWaitingNotification = { [weak self] session in
                Task { @MainActor [weak self] in
                    guard let self, self.notificationsEnabled() else { return }
                    self.lastNotifiedSessionTitle = session.title
                    await self.dispatcher.notifyWaitingForInput(sessionTitle: session.title, sessionID: session.id)
                }
            }
        }

        let shouldRequestAuth = isConfiguredToNotify?() ?? notificationsEnabled()
        if requestsAuthorization, shouldRequestAuth, ProcessInfo.processInfo.environment["UI_TESTING"] != "1" {
            Task { await Self.requestAuthorizationIfUndetermined() }
        }
    }

    static func requestAuthorizationIfUndetermined() async {
        guard ProcessInfo.processInfo.environment["UI_TESTING"] != "1" else { return }
        let center = UNUserNotificationCenter.current()
        guard await center.notificationSettings().authorizationStatus == .notDetermined else { return }
        do {
            _ = try await center.requestAuthorization(options: [.alert, .sound])
        } catch {
            Logger(subsystem: "com.niclassslua.flotilla", category: "notifications")
                .error("Notification authorization failed: \(error.localizedDescription)")
        }
    }
}
