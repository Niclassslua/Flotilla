import Foundation
import FlotillaCore

public protocol SettingsStoring: Sendable {
    func load() -> AppSettings
    func save(_ settings: AppSettings)
}

/// A launch-scoped store that starts from known settings and deliberately
/// ignores saves.
public struct EphemeralSettingsStore: SettingsStoring {
    private let initialSettings: AppSettings

    public init(defaultWorktreeBaseDirectory: String) {
        initialSettings = AppSettings(worktreeBaseDirectory: defaultWorktreeBaseDirectory)
    }

    public init(initialSettings: AppSettings) {
        self.initialSettings = initialSettings
    }

    public func load() -> AppSettings {
        initialSettings
    }

    public func save(_: AppSettings) {}
}

private extension AppSettings {
    static let schemaVersion: UInt = 1
}

/// Real persistence via `UserDefaults` — serialized/migrated by Rust `settings.rs`
/// so partial corruption/unknown enums never wipe unrelated settings (B18).
public final class UserDefaultsSettingsStore: SettingsStoring, @unchecked Sendable {
    private let defaults: UserDefaults
    private let key = "com.flotilla.appSettings"
    private let defaultWorktreeBaseDirectory: String

    public init(defaults: UserDefaults = .standard, defaultWorktreeBaseDirectory: String) {
        self.defaults = defaults
        self.defaultWorktreeBaseDirectory = defaultWorktreeBaseDirectory
    }

    public func load() -> AppSettings {
        let versionKey = "\(key).schemaVersion"
        let hasVersion = defaults.object(forKey: versionKey) != nil
        let storedVersion = UInt(defaults.integer(forKey: versionKey))
        let currentVersion = AppSettings.schemaVersion

        let raw = defaults.data(forKey: key)
        let decoded = decodeSettingsJson(raw: raw, defaultWorktreeBaseDir: defaultWorktreeBaseDirectory)
        guard decoded.decodedOk else {
            return AppSettings(worktreeBaseDirectory: defaultWorktreeBaseDirectory)
        }
        if raw != nil, !hasVersion || storedVersion != currentVersion {
            defaults.set(currentVersion, forKey: versionKey)
        }
        return AppSettings(core: decoded.settings)
    }

    public func save(_ settings: AppSettings) {
        let existing = defaults.data(forKey: key)
        guard let encoded = try? encodeSettingsJson(settings: settings.toCore(), existingRaw: existing) else {
            // B18: Existing payload failed to decode — never overwrite it with defaults.
            return
        }
        defaults.set(encoded, forKey: key)
        defaults.set(AppSettings.schemaVersion, forKey: "\(key).schemaVersion")
    }
}
