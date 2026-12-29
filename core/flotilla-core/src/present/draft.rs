use std::path::Path;

use crate::{
    agents::agent_supports_plan_mode,
    domain::{AgentEffort, AgentKind, SessionMode},
    session::lifecycle::CreateSessionInput,
    store::CoreProjectRecord,
};

pub struct SessionDraft {
    pub agent: AgentKind,
    pub model: Option<String>,
    pub effort: Option<AgentEffort>,
    pub project_id: Option<String>,
    pub new_worktree: bool,
    pub mode: SessionMode,
    pub requires_goal: bool,
}

impl Default for SessionDraft {
    fn default() -> Self {
        Self {
            agent: AgentKind::ClaudeCode,
            model: None,
            effort: None,
            project_id: None,
            new_worktree: false,
            mode: SessionMode::Act,
            requires_goal: true,
        }
    }
}

impl SessionDraft {
    pub fn modal() -> Self {
        Self {
            requires_goal: false,
            ..Self::default()
        }
    }

    pub fn select_agent(&mut self, agent: AgentKind) {
        if self.agent != agent {
            self.agent = agent;
            self.model = None;
            self.effort = None;
            if !agent_supports_plan_mode(agent) {
                self.mode = SessionMode::Act;
            }
        }
    }

    pub fn select_project(&mut self, project: Option<&CoreProjectRecord>) {
        self.project_id = project.map(|project| project.id.clone());
        self.new_worktree =
            project.is_some_and(|project| Path::new(&project.root_path).join(".git").exists());
    }

    pub fn supports_worktree(&self, directory: &str) -> bool {
        let directory = directory.trim();
        !directory.is_empty() && Path::new(directory).join(".git").exists()
    }

    pub fn clear_goal(&mut self) {
        self.mode = SessionMode::Act;
    }

    pub fn launch(&self, directory: &str, goal: &str) -> Result<CreateSessionInput, String> {
        let directory = directory.trim();
        let raw_goal = goal.trim();
        if directory.is_empty() || (self.requires_goal && raw_goal.is_empty()) {
            return Err(if self.requires_goal {
                "Enter an existing directory and a goal.".into()
            } else {
                "Enter an existing directory.".into()
            });
        }
        let (effective_goal, effective_mode) = if let Some(rest) = raw_goal.strip_prefix("/plan ")
        {
            (rest.trim(), SessionMode::Plan)
        } else if raw_goal == "/plan" {
            ("", SessionMode::Plan)
        } else {
            (raw_goal, self.mode)
        };
        if effective_mode == SessionMode::Plan && !agent_supports_plan_mode(self.agent) {
            return Err(format!("{} has no Plan mode.", self.agent.display_name()));
        }
        let title = if effective_goal.is_empty() {
            Path::new(directory)
                .file_name()
                .and_then(|name| name.to_str())
                .filter(|name| !name.is_empty())
                .unwrap_or("New session")
                .to_owned()
        } else {
            effective_goal
                .lines()
                .next()
                .unwrap_or(effective_goal)
                .to_owned()
        };
        Ok(CreateSessionInput {
            id: None,
            title,
            goal: effective_goal.into(),
            agent: self.agent,
            model: self.model.clone(),
            effort: self.effort,
            project_id: self.project_id.clone(),
            working_directory: directory.into(),
            use_new_worktree: self.new_worktree && self.supports_worktree(directory),
            branch_name: None,
            starting_mode: effective_mode,
            auto_start: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_agent_reverts_incompatible_launch_overrides() {
        let mut draft = SessionDraft {
            model: Some("codex-model".into()),
            effort: Some(AgentEffort::High),
            mode: SessionMode::Plan,
            ..SessionDraft::default()
        };
        draft.select_agent(AgentKind::OpenCode);
        let input = draft.launch("/tmp", "Inspect the repository").unwrap();
        assert_eq!(input.agent, AgentKind::OpenCode);
        assert_eq!(input.model, None);
        assert_eq!(input.effort, None);
        assert_eq!(input.starting_mode, SessionMode::Plan);
        assert!(draft.launch("/tmp", "  ").is_err());
        draft.select_agent(AgentKind::Pi);
        assert_eq!(draft.launch("/tmp", "Inspect").unwrap().starting_mode, SessionMode::Act);
        assert!(draft.launch("/tmp", "/plan Inspect").is_err());
    }

    #[test]
    fn modal_draft_allows_empty_goal_while_default_draft_requires_goal() {
        let home_draft = SessionDraft::default();
        assert_eq!(home_draft.agent, AgentKind::ClaudeCode);
        assert!(home_draft.launch("/tmp", "   ").is_err());

        let modal_draft = SessionDraft::modal();
        let input = modal_draft.launch("/tmp", "   ").unwrap();
        assert_eq!(input.goal, "");
        assert_eq!(input.title, "tmp");
        assert!(modal_draft.launch("   ", "").is_err());
    }

    #[test]
    fn clear_goal_preserves_workspace_and_agent_overrides() {
        let mut draft = SessionDraft::modal();
        draft.select_agent(AgentKind::CodexCli);
        draft.model = Some("gpt-5".into());
        draft.effort = Some(AgentEffort::High);
        draft.project_id = Some("proj-1".into());
        draft.new_worktree = true;
        draft.mode = SessionMode::Plan;

        draft.clear_goal();
        assert_eq!(draft.agent, AgentKind::CodexCli);
        assert_eq!(draft.model.as_deref(), Some("gpt-5"));
        assert_eq!(draft.effort, Some(AgentEffort::High));
        assert_eq!(draft.project_id.as_deref(), Some("proj-1"));
        assert!(draft.new_worktree);
        assert_eq!(draft.mode, SessionMode::Act);
    }
}
