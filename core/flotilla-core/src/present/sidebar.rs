use std::{collections::HashSet, fs, io, path::Path};

use crate::{
    domain::SessionStatus,
    store::{CoreProjectRecord, CoreSessionRecord},
};

#[derive(Default)]
pub struct SidebarState {
    collapsed: HashSet<String>,
}

pub struct SessionGroup<'a> {
    pub project: Option<&'a CoreProjectRecord>,
    pub sessions: Vec<&'a CoreSessionRecord>,
    pub collapsed: bool,
}

impl SidebarState {
    pub fn load(directory: &Path) -> Self {
        let collapsed = fs::read(directory.join("sidebar.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self { collapsed }
    }

    pub fn save(&self, directory: &Path) -> io::Result<()> {
        let path = directory.join("sidebar.json");
        let temporary = directory.join(format!(".sidebar-{}.tmp", uuid::Uuid::new_v4()));
        let mut entries: Vec<_> = self.collapsed.iter().collect();
        entries.sort();
        let data = serde_json::to_vec(&entries)?;
        let result = fs::write(&temporary, data).and_then(|()| fs::rename(&temporary, path));
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }

    pub fn toggle_project(&mut self, id: &str) {
        if !self.collapsed.remove(id) {
            self.collapsed.insert(id.into());
        }
    }

    pub fn set_projects_collapsed(&mut self, projects: &[CoreProjectRecord], collapsed: bool) {
        self.collapsed.clear();
        if collapsed {
            self.collapsed
                .extend(projects.iter().map(|project| project.id.clone()));
        }
    }

    pub fn groups<'a>(
        &self,
        projects: &'a [CoreProjectRecord],
        sessions: &'a [CoreSessionRecord],
        query: &str,
    ) -> Vec<SessionGroup<'a>> {
        let query = query.trim().to_lowercase();
        let matches = |session: &&CoreSessionRecord| {
            [&session.title, &session.goal, &session.working_directory]
                .into_iter()
                .chain(session.worktree.iter().map(|tree| &tree.branch_name))
                .any(|value| value.to_lowercase().contains(&query))
        };
        let mut groups = Vec::new();
        for project in projects {
            let name_matches = project.name.to_lowercase().contains(&query);
            let mut rows: Vec<_> = sessions
                .iter()
                .filter(|session| session.project_id.as_ref() == Some(&project.id))
                .filter(|session| name_matches || matches(session))
                .collect();
            if name_matches || !rows.is_empty() {
                rows.sort_by_key(|session| {
                    (
                        std::cmp::Reverse(session.last_active_at_unix_ms),
                        session.id.clone(),
                    )
                });
                groups.push(SessionGroup {
                    project: Some(project),
                    sessions: rows,
                    collapsed: name_matches && self.collapsed.contains(&project.id),
                });
            }
        }
        groups.sort_by_cached_key(|group| group.project.unwrap().name.to_lowercase());
        let mut general: Vec<_> = sessions
            .iter()
            .filter(|session| {
                !projects
                    .iter()
                    .any(|project| Some(&project.id) == session.project_id.as_ref())
            })
            .filter(matches)
            .collect();
        if !general.is_empty() {
            general.sort_by_key(|session| {
                (
                    std::cmp::Reverse(session.last_active_at_unix_ms),
                    session.id.clone(),
                )
            });
            groups.push(SessionGroup {
                project: None,
                sessions: general,
                collapsed: false,
            });
        }
        groups
    }
}

pub fn relative_activity(last_active_ms: i64, now_ms: i64) -> String {
    let seconds = now_ms.saturating_sub(last_active_ms).max(0) / 1000;
    match seconds {
        0..=89 => "now".into(),
        90..=3599 => format!("{}m", seconds / 60),
        3600..=86399 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86400),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum FleetSmartList {
    NeedsYou,
    Working,
    Ready,
}

impl FleetSmartList {
    pub const ALL: [Self; 3] = [Self::NeedsYou, Self::Working, Self::Ready];

    pub fn title(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs You",
            Self::Working => "Working",
            Self::Ready => "Ready",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::NeedsYou => "needs-you",
            Self::Working => "working",
            Self::Ready => "ready",
        }
    }

    pub fn matches(self, session: &CoreSessionRecord, ci_needs_you: &HashSet<String>) -> bool {
        match self {
            Self::NeedsYou => {
                session.status == Some(SessionStatus::WaitingForInput)
                    || session.status == Some(SessionStatus::Crashed)
                    || ci_needs_you.contains(&session.id)
            }
            Self::Working => session.status == Some(SessionStatus::Working),
            Self::Ready => session.status == Some(SessionStatus::ReadyForReview),
        }
    }

    pub fn filter<'a>(
        self,
        sessions: &'a [CoreSessionRecord],
        ci_needs_you: &HashSet<String>,
    ) -> Vec<&'a CoreSessionRecord> {
        sessions
            .iter()
            .filter(|session| self.matches(session, ci_needs_you))
            .collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum FleetGroup {
    #[default]
    All,
    Project(String),
    General,
}

impl FleetGroup {
    pub fn raw_value(&self) -> &str {
        match self {
            Self::All => "all",
            Self::General => "general",
            Self::Project(id) => id.as_str(),
        }
    }

    pub fn from_raw(raw: &str) -> Self {
        match raw.trim() {
            "" | "all" => Self::All,
            "general" => Self::General,
            id => Self::Project(id.to_owned()),
        }
    }

    pub fn project_id(&self) -> Option<&str> {
        match self {
            Self::Project(id) => Some(id.as_str()),
            Self::All | Self::General => None,
        }
    }

    pub fn prune(&mut self, valid_project_ids: &HashSet<String>) {
        if let Self::Project(id) = self {
            if !valid_project_ids.contains(id) {
                *self = Self::All;
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionScope {
    pub group: FleetGroup,
    pub smart_list: Option<FleetSmartList>,
}

impl SessionScope {
    pub fn is_everything(&self) -> bool {
        self.group == FleetGroup::All && self.smart_list.is_none()
    }

    pub fn apply<'a>(
        &self,
        sessions: &'a [CoreSessionRecord],
        projects: &[CoreProjectRecord],
        ci_needs_you: &HashSet<String>,
    ) -> Vec<&'a CoreSessionRecord> {
        sessions
            .iter()
            .filter(|session| match &self.group {
                FleetGroup::All => true,
                FleetGroup::Project(id) => session.project_id.as_ref() == Some(id),
                FleetGroup::General => !projects
                    .iter()
                    .any(|project| Some(&project.id) == session.project_id.as_ref()),
            })
            .filter(|session| {
                self.smart_list
                    .is_none_or(|list| list.matches(session, ci_needs_you))
            })
            .collect()
    }

    pub fn empty_description(&self) -> String {
        match (&self.group, self.smart_list) {
            (FleetGroup::All, None) => "Launch a session to get started.".into(),
            (FleetGroup::All, Some(list)) => {
                format!("No sessions are {} right now.", list.title().to_lowercase())
            }
            (FleetGroup::Project(_), None) => "This project has no sessions yet.".into(),
            (FleetGroup::Project(_), Some(list)) => format!(
                "No sessions in this project are {}.",
                list.title().to_lowercase()
            ),
            (FleetGroup::General, None) => "No sessions are running outside a project.".into(),
            (FleetGroup::General, Some(list)) => format!(
                "No sessions outside a project are {}.",
                list.title().to_lowercase()
            ),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionGroupChip {
    pub group: FleetGroup,
    pub title: String,
    pub count: usize,
    pub key_slug: String,
}

pub fn session_group_chips(
    projects: &[CoreProjectRecord],
    sessions: &[CoreSessionRecord],
) -> Vec<SessionGroupChip> {
    let mut chips = vec![SessionGroupChip {
        group: FleetGroup::All,
        title: "All".into(),
        count: sessions.len(),
        key_slug: "all".into(),
    }];

    let mut project_chips: Vec<SessionGroupChip> = projects
        .iter()
        .filter_map(|project| {
            let count = sessions
                .iter()
                .filter(|session| session.project_id.as_ref() == Some(&project.id))
                .count();
            (count > 0).then(|| SessionGroupChip {
                group: FleetGroup::Project(project.id.clone()),
                title: project.name.clone(),
                count,
                key_slug: format!("project-{}", project.id),
            })
        })
        .collect();
    project_chips.sort_by_cached_key(|chip| chip.title.to_lowercase());
    chips.extend(project_chips);

    let general_count = sessions
        .iter()
        .filter(|session| {
            !projects
                .iter()
                .any(|project| Some(&project.id) == session.project_id.as_ref())
        })
        .count();
    if general_count > 0 {
        chips.push(SessionGroupChip {
            group: FleetGroup::General,
            title: "General".into(),
            count: general_count,
            key_slug: "general".into(),
        });
    }

    chips
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::present::fixture;

    #[test]
    fn search_reveals_matching_sessions_inside_a_collapsed_project() {
        let fleet = fixture::load(include_bytes!(
            "../../../../fixtures/fleet/mixed-statuses.json"
        ))
        .unwrap();
        let mut sidebar = SidebarState::default();
        sidebar.toggle_project(&fleet.projects[0].id);

        let normal = sidebar.groups(&fleet.projects, &fleet.sessions, "");
        assert!(normal[0].collapsed);

        let filtered = sidebar.groups(&fleet.projects, &fleet.sessions, "  notification SYSTEM  ");
        assert!(!filtered[0].collapsed);
        assert_eq!(filtered[0].sessions.len(), 1);
        assert!(filtered[0].sessions[0]
            .title
            .contains("Notification system"));

        let normal = sidebar.groups(&fleet.projects, &fleet.sessions, "");
        assert!(
            normal[0].collapsed,
            "clearing search must restore collapse state"
        );
    }

    #[test]
    fn scope_filters_all_project_general_and_smart_lists() {
        let fleet = fixture::load(include_bytes!(
            "../../../../fixtures/fleet/mixed-statuses.json"
        ))
        .unwrap();
        let ci = HashSet::new();

        let all_scope = SessionScope::default();
        assert!(all_scope.is_everything());
        assert_eq!(
            all_scope.apply(&fleet.sessions, &fleet.projects, &ci).len(),
            fleet.sessions.len()
        );

        let project_id = fleet.projects[0].id.clone();
        let project_scope = SessionScope {
            group: FleetGroup::Project(project_id.clone()),
            smart_list: None,
        };
        let project_sessions = project_scope.apply(&fleet.sessions, &fleet.projects, &ci);
        assert!(!project_sessions.is_empty());
        assert!(project_sessions
            .iter()
            .all(|s| s.project_id.as_ref() == Some(&project_id)));

        let general_scope = SessionScope {
            group: FleetGroup::General,
            smart_list: None,
        };
        let general_sessions = general_scope.apply(&fleet.sessions, &fleet.projects, &ci);
        assert!(general_sessions
            .iter()
            .all(|s| !fleet.projects.iter().any(|p| Some(&p.id) == s.project_id.as_ref())));

        let needs_you_scope = SessionScope {
            group: FleetGroup::All,
            smart_list: Some(FleetSmartList::NeedsYou),
        };
        let needs_you = needs_you_scope.apply(&fleet.sessions, &fleet.projects, &ci);
        assert!(needs_you.iter().all(|s| matches!(
            s.status,
            Some(SessionStatus::WaitingForInput | SessionStatus::Crashed)
        )));

        let working_session_id = fleet
            .sessions
            .iter()
            .find(|s| s.status == Some(SessionStatus::Working))
            .map(|s| s.id.clone());
        if let Some(id) = working_session_id {
            let mut ci_with_working = HashSet::new();
            ci_with_working.insert(id.clone());
            let needs_you_with_ci =
                needs_you_scope.apply(&fleet.sessions, &fleet.projects, &ci_with_working);
            assert!(needs_you_with_ci.iter().any(|s| s.id == id));
        }
    }

    #[test]
    fn group_chips_omit_empty_projects_and_prune_deleted_project() {
        let mut fleet = fixture::load(include_bytes!(
            "../../../../fixtures/fleet/mixed-statuses.json"
        ))
        .unwrap();
        let empty_project = CoreProjectRecord {
            id: "empty-project".into(),
            name: "Empty".into(),
            root_path: "/tmp/empty".into(),
            ..fleet.projects[0].clone()
        };
        fleet.projects.push(empty_project);

        let chips = session_group_chips(&fleet.projects, &fleet.sessions);
        assert_eq!(chips[0].group, FleetGroup::All);
        assert_eq!(chips[0].count, fleet.sessions.len());
        assert!(!chips
            .iter()
            .any(|chip| chip.group == FleetGroup::Project("empty-project".into())));

        let mut group = FleetGroup::Project("deleted-project".into());
        let valid: HashSet<String> = fleet.projects.iter().map(|p| p.id.clone()).collect();
        group.prune(&valid);
        assert_eq!(group, FleetGroup::All);
    }
}
