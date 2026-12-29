use serde::Deserialize;

use crate::{
    domain::{AgentKind, SessionMode, SessionStatus, SessionWaitingReason},
    store::{CoreProjectRecord, CoreSessionRecord, CoreWorktreeRecord},
    transcript::parse_iso8601,
};

#[derive(Deserialize)]
struct Fleet {
    projects: Vec<Project>,
    sessions: Vec<Session>,
}

#[derive(Deserialize)]
struct Project {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct Session {
    id: String,
    project_id: Option<String>,
    title: String,
    goal: String,
    status: String,
    agent: Option<String>,
    status_changed_at: String,
    last_active_at: String,
    branch_name: Option<String>,
}

pub struct FixtureFleet {
    pub projects: Vec<CoreProjectRecord>,
    pub sessions: Vec<CoreSessionRecord>,
}

pub fn load(bytes: &[u8]) -> Result<FixtureFleet, String> {
    let fleet: Fleet = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    let timestamp = |value: &str| {
        parse_iso8601(value)
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis() as i64)
            .ok_or_else(|| format!("Invalid fixture timestamp {value}"))
    };
    let projects = fleet
        .projects
        .into_iter()
        .map(|project| CoreProjectRecord {
            is_collaborative: false,
            root_path: format!("/flotilla-fixtures/{}", project.id),
            id: project.id,
            name: project.name,
            icon: None,
            accent_color: None,
        })
        .collect();
    let sessions = fleet
        .sessions
        .into_iter()
        .map(|session| {
            use SessionStatus::*;
            use SessionWaitingReason::*;
            let (status, waiting_reason) = match session.status.as_str() {
                "working" => (Working, None),
                "review" => (ReadyForReview, None),
                "crashed" => (Crashed, None),
                "waiting_permission" => (WaitingForInput, Some(Permission)),
                "waiting_question" => (WaitingForInput, Some(Question)),
                "waiting_plan_approval" => (WaitingForInput, Some(PlanApproval)),
                "waiting_ci" => (WaitingForInput, Some(Ci)),
                other => return Err(format!("Unknown fixture status {other}")),
            };
            let working_directory = format!("/flotilla-fixtures/{}", session.id);
            let worktree = session.branch_name.map(|branch_name| CoreWorktreeRecord {
                branch_name,
                worktree_path: working_directory.clone(),
                base_checkout_path: format!(
                    "/flotilla-fixtures/{}",
                    session.project_id.as_deref().unwrap_or("general")
                ),
            });
            let agent = match session.agent.as_deref() {
                None | Some("codexCLI") => AgentKind::CodexCli,
                Some("claudeCode") => AgentKind::ClaudeCode,
                Some("openCode") => AgentKind::OpenCode,
                Some("antigravity") => AgentKind::Antigravity,
                Some(other) => return Err(format!("Unknown fixture agent {other}")),
            };
            let changed_at = timestamp(&session.status_changed_at)?;
            Ok(CoreSessionRecord {
                share: None,
                shared_from: None,
                share_prompt_dismissed_pr: None,
                id: session.id,
                title: session.title,
                goal: session.goal,
                agent,
                project_id: session.project_id,
                working_directory,
                worktree,
                status: Some(status),
                waiting_reason,
                status_changed_at_unix_ms: Some(changed_at),
                created_at_unix_ms: changed_at,
                last_active_at_unix_ms: timestamp(&session.last_active_at)?,
                model: None,
                effort: None,
                kanban_column_id: None,
                workflow_stage: None,
                starting_mode: SessionMode::Act,
                agent_session_id: None,
                native_transcript_path: None,
                pending_handoff: None,
                linked_issue: None,
                terminal_scrollback: Vec::new(),
                is_unreadable: false,
                unreadable_reason: None,
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(FixtureFleet { projects, sessions })
}
