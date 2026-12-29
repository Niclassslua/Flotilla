//! Mac `ModelCatalogCache` + `ModelPickerView` / `EffortLevelPicker`: the launcher's Model and
//! Effort choices come from each agent's own CLI, fetched once per session off the UI thread.
//! The static tables show while loading and whenever the CLI is missing or fails.

use flotilla_core::{
    agents::{
        agent_descriptor, clamp_effort, effort_options, effort_static_options, fetch_model_families,
        fetch_model_profiles, model_family_resolved_slug, static_antigravity_groups, static_cursor_groups,
        static_fallback_profiles, AgentModelProfile, ModelFamily,
    },
    domain::{AgentEffort, AgentKind, OpenCodeSubscription},
};
use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

type Key = (AgentKind, OpenCodeSubscription);
type Entry = (Vec<AgentModelProfile>, Vec<ModelFamily>);

/// Same budget as the Mac bridge.
const FETCH_TIMEOUT_MS: u64 = 6_000;
/// Signing in or a slow start can fill an empty list, so it isn't cached for good.
const EMPTY_RETRY: Duration = Duration::from_secs(15);

#[derive(Default)]
pub(crate) struct ModelCatalog {
    loaded: HashMap<Key, Entry>,
    pending: HashMap<Key, Receiver<Entry>>,
    /// When a CLI without static models last listed none; asked again after a while.
    empty_since: HashMap<Key, Instant>,
}

impl ModelCatalog {
    /// Starts the fetch for `agent` unless it's cached or under way.
    pub(crate) fn request(&mut self, agent: AgentKind, subscription: OpenCodeSubscription) {
        let key = (agent, subscription);
        if self.loaded.contains_key(&key) || self.pending.contains_key(&key) {
            return;
        }
        if self.empty_since.get(&key).is_some_and(|at| at.elapsed() < EMPTY_RETRY) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let profiles = fetch_model_profiles(agent, subscription, FETCH_TIMEOUT_MS);
            let families = if agent.bakes_effort_into_model_slug() {
                fetch_model_families(agent, subscription, FETCH_TIMEOUT_MS)
            } else {
                Vec::new()
            };
            let _ = tx.send((profiles, families));
        });
        self.pending.insert(key, rx);
    }

    pub(crate) fn poll(&mut self) -> bool {
        let done: Vec<(Key, Entry)> = self
            .pending
            .iter()
            .filter_map(|(key, rx)| match rx.try_recv() {
                Ok(entry) => Some((*key, entry)),
                Err(mpsc::TryRecvError::Disconnected) => Some((*key, Default::default())),
                Err(mpsc::TryRecvError::Empty) => None,
            })
            .collect();
        for (key, entry) in &done {
            self.pending.remove(key);
            if entry.0.is_empty() && static_fallback_profiles(key.0).is_empty() {
                self.empty_since.insert(*key, Instant::now());
            } else {
                self.loaded.insert(*key, entry.clone());
            }
        }
        !done.is_empty()
    }

    pub(crate) fn profiles(&self, agent: AgentKind, subscription: OpenCodeSubscription) -> Vec<AgentModelProfile> {
        match self.loaded.get(&(agent, subscription)) {
            Some((profiles, _)) if !profiles.is_empty() => profiles.clone(),
            _ => static_fallback_profiles(agent),
        }
    }

    pub(crate) fn families(&self, agent: AgentKind, subscription: OpenCodeSubscription) -> Vec<ModelFamily> {
        match self.loaded.get(&(agent, subscription)) {
            Some((_, families)) if !families.is_empty() => families.clone(),
            _ if agent == AgentKind::Antigravity => static_antigravity_groups(),
            _ if agent == AgentKind::CursorAgent => static_cursor_groups(),
            _ => Vec::new(),
        }
    }
}

/// The family a baked slug belongs to (Mac `AntigravityModelEffortCoordinator.matches`).
pub(crate) fn family_for<'a>(families: &'a [ModelFamily], slug: &str) -> Option<&'a ModelFamily> {
    families.iter().find(|family| {
        family.variants.iter().any(|variant| variant.slug == slug)
            || family.sole_slug.as_deref() == Some(slug)
            || family.base_slug == slug
    })
}

/// Model picker rows: `(label, slug)`. Baked agents list one row per family, resolved for the
/// current effort.
pub(crate) fn model_choices(
    catalog: &ModelCatalog,
    agent: AgentKind,
    subscription: OpenCodeSubscription,
    effort: Option<AgentEffort>,
) -> Vec<(String, String)> {
    if agent.bakes_effort_into_model_slug() {
        catalog
            .families(agent, subscription)
            .into_iter()
            .filter_map(|family| {
                let name = family.display_name.clone();
                model_family_resolved_slug(family, effort).map(|slug| (name, slug))
            })
            .collect()
    } else {
        catalog
            .profiles(agent, subscription)
            .into_iter()
            .map(|profile| (profile.display_name.unwrap_or_else(|| profile.slug.clone()), profile.slug))
            .collect()
    }
}

pub(crate) fn model_label(
    catalog: &ModelCatalog,
    agent: AgentKind,
    subscription: OpenCodeSubscription,
    model: Option<&str>,
) -> String {
    let Some(slug) = model.map(str::trim).filter(|slug| !slug.is_empty()) else {
        return "Default".into();
    };
    if agent.bakes_effort_into_model_slug() {
        if let Some(family) = family_for(&catalog.families(agent, subscription), slug) {
            return family.display_name.clone();
        }
    } else if let Some(name) = catalog
        .profiles(agent, subscription)
        .into_iter()
        .find(|profile| profile.slug == slug)
        .and_then(|profile| profile.display_name)
    {
        return name;
    }
    slug.to_owned()
}

/// Effort levels for the selected model; empty hides the picker (a baked model without
/// variants, or an agent without effort).
pub(crate) fn effort_choices(
    catalog: &ModelCatalog,
    agent: AgentKind,
    subscription: OpenCodeSubscription,
    model: Option<&str>,
) -> Vec<(String, AgentEffort)> {
    let descriptor = agent_descriptor(agent);
    if !descriptor.supports_effort() {
        return Vec::new();
    }
    if agent.bakes_effort_into_model_slug() {
        return match model.map(str::trim).filter(|slug| !slug.is_empty()) {
            Some(slug) => family_for(&catalog.families(agent, subscription), slug)
                .map(|family| {
                    family
                        .variants
                        .iter()
                        .map(|variant| (descriptor.effort_label(variant.effort), variant.effort))
                        .collect()
                })
                .unwrap_or_default(),
            None => effort_static_options(agent).into_iter().map(|o| (o.label, o.level)).collect(),
        };
    }
    effort_options(agent, model.map(str::to_owned), catalog.profiles(agent, subscription))
        .into_iter()
        .map(|option| (option.label, option.level))
        .collect()
}

/// The effort shown: a baked slug carries its own.
pub(crate) fn current_effort(
    catalog: &ModelCatalog,
    agent: AgentKind,
    subscription: OpenCodeSubscription,
    model: Option<&str>,
    effort: Option<AgentEffort>,
) -> Option<AgentEffort> {
    if agent.bakes_effort_into_model_slug() {
        if let Some(slug) = model {
            if let Some(family) = family_for(&catalog.families(agent, subscription), slug) {
                if let Some(variant) = family.variants.iter().find(|variant| variant.slug == slug) {
                    return Some(variant.effort);
                }
            }
        }
    }
    effort
}

/// After the model changes, keep the effort only if the new model offers it (Mac `clamp`).
pub(crate) fn clamp(
    catalog: &ModelCatalog,
    agent: AgentKind,
    subscription: OpenCodeSubscription,
    model: Option<&str>,
    effort: Option<AgentEffort>,
) -> Option<AgentEffort> {
    if agent.bakes_effort_into_model_slug() {
        return effort;
    }
    let options = effort_options(agent, model.map(str::to_owned), catalog.profiles(agent, subscription));
    effort.and_then(|level| clamp_effort(level, options))
}

/// Choosing an effort for a baked agent rewrites the slug to that family's variant; with no
/// model yet, the first family that has variants (Mac `effortBinding`).
pub(crate) fn baked_model_for_effort(
    catalog: &ModelCatalog,
    agent: AgentKind,
    subscription: OpenCodeSubscription,
    model: Option<&str>,
    effort: Option<AgentEffort>,
) -> Option<Option<String>> {
    if !agent.bakes_effort_into_model_slug() {
        return None;
    }
    let families = catalog.families(agent, subscription);
    let family = match model {
        Some(slug) => family_for(&families, slug)?,
        None if effort.is_some() => families.iter().find(|family| !family.variants.is_empty())?,
        None => return None,
    };
    Some(model_family_resolved_slug(family.clone(), effort))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_static_tables_until_the_fetch_lands() {
        let mut catalog = ModelCatalog::default();
        let none = OpenCodeSubscription::None;
        assert_eq!(catalog.profiles(AgentKind::ClaudeCode, none), static_fallback_profiles(AgentKind::ClaudeCode));
        assert!(!catalog.families(AgentKind::CursorAgent, none).is_empty());

        let profile = AgentModelProfile {
            slug: "live-model".into(),
            display_name: Some("Live Model".into()),
            description: None,
            effort_options: Vec::new(),
        };
        catalog.loaded.insert((AgentKind::ClaudeCode, none), (vec![profile], Vec::new()));
        assert_eq!(
            model_choices(&catalog, AgentKind::ClaudeCode, none, None),
            [("Live Model".to_owned(), "live-model".to_owned())]
        );
        assert_eq!(model_label(&catalog, AgentKind::ClaudeCode, none, Some("live-model")), "Live Model");
        // An empty fetch (CLI missing or failed) keeps the static list.
        catalog.loaded.insert((AgentKind::CodexCli, none), Default::default());
        assert_eq!(catalog.profiles(AgentKind::CodexCli, none), static_fallback_profiles(AgentKind::CodexCli));
    }

    #[test]
    fn baked_agents_resolve_the_slug_from_family_and_effort() {
        let catalog = ModelCatalog::default();
        let none = OpenCodeSubscription::None;
        let agent = AgentKind::CursorAgent;
        let families = catalog.families(agent, none);
        let family = families.iter().find(|family| family.variants.len() > 1).expect("a family with variants");
        let low = family.variants[0].clone();
        let high = family.variants.last().unwrap().clone();
        assert_eq!(current_effort(&catalog, agent, none, Some(&low.slug), None), Some(low.effort));
        assert_eq!(
            baked_model_for_effort(&catalog, agent, none, Some(&low.slug), Some(high.effort)),
            Some(Some(high.slug.clone()))
        );
        assert_eq!(model_label(&catalog, agent, none, Some(&high.slug)), family.display_name);
        assert_eq!(effort_choices(&catalog, agent, none, Some(&high.slug)).len(), family.variants.len());
    }
}
