use std::path::Path;

use crate::{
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
}

impl Default for SessionDraft {
    fn default() -> Self {
        Self {
            agent: AgentKind::CodexCli,
            model: None,
            effort: None,
            project_id: None,
            new_worktree: false,
            mode: SessionMode::Act,
        }
    }
}

impl SessionDraft {
    pub fn select_agent(&mut self, agent: AgentKind) {
        if self.agent != agent {
            self.agent = agent;
            self.model = None;
            self.effort = None;
        }
    }

    pub fn select_project(&mut self, project: Option<&CoreProjectRecord>) {
        self.project_id = project.map(|project| project.id.clone());
        self.new_worktree =
            project.is_some_and(|project| Path::new(&project.root_path).join(".git").exists());
    }

    pub fn launch(&self, directory: &str, goal: &str) -> Result<CreateSessionInput, String> {
        let directory = directory.trim();
        let goal = goal.trim();
        if directory.is_empty() || goal.is_empty() {
            return Err("Enter an existing directory and a goal.".into());
        }
        Ok(CreateSessionInput {
            id: None,
            title: goal.lines().next().unwrap_or(goal).into(),
            goal: goal.into(),
            agent: self.agent,
            model: self.model.clone(),
            effort: self.effort,
            project_id: self.project_id.clone(),
            working_directory: directory.into(),
            use_new_worktree: self.new_worktree,
            branch_name: None,
            starting_mode: self.mode,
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
    }
}
