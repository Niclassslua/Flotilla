use std::{collections::HashSet, fs, io, path::Path};

use crate::store::{CoreProjectRecord, CoreSessionRecord};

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
}
