import Foundation
import SessionKit
import SettingsKit

/// Per-agent in-memory cache so repeatedly opening a session-creation
/// surface doesn't re-shell-out on every appearance. Lives for the process
/// lifetime; a newly installed CLI version is picked up on next launch.
actor ModelCatalogCache {
    static let shared = ModelCatalogCache()

    private struct ProfileKey: Hashable {
        let agent: AgentKind
        let subscription: OpenCodeSubscription
    }

    private var cache: [ProfileKey: [RustAgentModelProfile]] = [:]
    /// When a CLI without static models last listed none. Signing in or a slow
    /// start can fill the list, so it's asked again after a while.
    private var emptySince: [ProfileKey: ContinuousClock.Instant] = [:]
    private var familiesCache: [AgentKind: [RustModelFamily]] = [:]

    func models(for agent: AgentKind, openCodeSubscription: OpenCodeSubscription = .none) async -> [String] {
        await profiles(for: agent, openCodeSubscription: openCodeSubscription).map(\.slug)
    }

    func profiles(for agent: AgentKind, openCodeSubscription: OpenCodeSubscription = .none) async -> [RustAgentModelProfile] {
        let key = ProfileKey(agent: agent, subscription: openCodeSubscription)
        if let cached = cache[key] {
            return cached
        }
        if let since = emptySince[key], since.duration(to: .now) < .seconds(15) {
            return []
        }
        let sub = RustOpenCodeSubscription(openCodeSubscription)
        let profiles = await Task.detached(priority: .userInitiated) {
            RustCoreModelCatalog.fetchProfiles(for: agent, openCodeSubscription: sub)
        }.value
        if profiles.isEmpty, RustCoreModelCatalog.staticFallback(for: agent).isEmpty {
            emptySince[key] = .now
        } else {
            cache[key] = profiles
        }
        return profiles
    }

    func families(for agent: AgentKind) async -> [RustModelFamily] {
        if let cached = familiesCache[agent] {
            return cached
        }
        let families = await Task.detached(priority: .userInitiated) {
            RustCoreModelCatalog.fetchFamilies(for: agent)
        }.value
        familiesCache[agent] = families
        return families
    }
}
