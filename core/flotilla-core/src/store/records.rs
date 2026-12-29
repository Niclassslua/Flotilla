//! Typed domain records and SQL read/write operations for `CoreSessionStore`.

use super::{unix_ms_to_sqlite, row_opt_ms, row_req_ms, StoreError};
use crate::domain::{AgentEffort, AgentKind, SessionMode, SessionStatus, SessionWaitingReason};
use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use serde_json::{Map, Value};
use uuid::Uuid;

// MARK: - Enum string codecs (matching SessionKit rawValues 1:1)

pub(crate) fn parse_agent(s: &str) -> Option<AgentKind> {
    match s {
        "claudeCode" => Some(AgentKind::ClaudeCode),
        "codexCLI" => Some(AgentKind::CodexCli),
        "openCode" => Some(AgentKind::OpenCode),
        "antigravity" => Some(AgentKind::Antigravity),
        "cursorAgent" => Some(AgentKind::CursorAgent),
        "pi" => Some(AgentKind::Pi),
        _ => None,
    }
}

fn agent_str(a: AgentKind) -> &'static str { a.case_name() }

pub fn parse_status_legacy(s: &str) -> Option<SessionStatus> {
    match s {
        "working" => Some(SessionStatus::Working),
        "waitingForInput" => Some(SessionStatus::WaitingForInput),
        "readyForReview" | "idle" | "finished" | "ready" => Some(SessionStatus::ReadyForReview),
        "crashed" => Some(SessionStatus::Crashed),
        _ => None,
    }
}

fn status_str(s: SessionStatus) -> &'static str {
    match s {
        SessionStatus::Working => "working",
        SessionStatus::WaitingForInput => "waitingForInput",
        SessionStatus::ReadyForReview => "readyForReview",
        SessionStatus::Crashed => "crashed",
    }
}

fn parse_waiting_reason(s: &str) -> Option<SessionWaitingReason> {
    match s {
        "permission" => Some(SessionWaitingReason::Permission),
        "question" => Some(SessionWaitingReason::Question),
        "planApproval" => Some(SessionWaitingReason::PlanApproval),
        "ci" => Some(SessionWaitingReason::Ci),
        _ => None,
    }
}

fn waiting_reason_str(r: SessionWaitingReason) -> &'static str {
    match r {
        SessionWaitingReason::Permission => "permission",
        SessionWaitingReason::Question => "question",
        SessionWaitingReason::PlanApproval => "planApproval",
        SessionWaitingReason::Ci => "ci",
    }
}

fn parse_effort(s: &str) -> Option<AgentEffort> {
    match s {
        "off" => Some(AgentEffort::Off),
        "minimal" => Some(AgentEffort::Minimal),
        "low" => Some(AgentEffort::Low),
        "medium" => Some(AgentEffort::Medium),
        "high" => Some(AgentEffort::High),
        "xhigh" => Some(AgentEffort::Xhigh),
        "max" => Some(AgentEffort::Max),
        "ultra" => Some(AgentEffort::Ultra),
        _ => None,
    }
}

fn effort_str(e: AgentEffort) -> &'static str {
    match e {
        AgentEffort::Off => "off",
        AgentEffort::Minimal => "minimal",
        AgentEffort::Low => "low",
        AgentEffort::Medium => "medium",
        AgentEffort::High => "high",
        AgentEffort::Xhigh => "xhigh",
        AgentEffort::Max => "max",
        AgentEffort::Ultra => "ultra",
    }
}

fn parse_mode(s: &str) -> Option<SessionMode> {
    match s {
        "act" => Some(SessionMode::Act),
        "plan" => Some(SessionMode::Plan),
        _ => None,
    }
}

fn is_valid_uuid(s: &str) -> bool { Uuid::parse_str(s).is_ok() }

// MARK: - FFI records

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum CoreProjectIcon {
    Symbol { name: String },
    Emoji { value: String },
    Custom { data: Vec<u8> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreProjectRecord {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub icon: Option<CoreProjectIcon>,
    pub accent_color: Option<String>,
    pub is_collaborative: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreWorktreeRecord {
    pub branch_name: String,
    pub worktree_path: String,
    pub base_checkout_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CorePendingHandoffRecord {
    pub source_agent: AgentKind,
    pub source_session_id: String,
    pub source_transcript_path: String,
    pub source_model: Option<String>,
    pub source_effort: Option<AgentEffort>,
    pub started_at_unix_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreIssueLinkRecord {
    pub number: i64,
    pub title: String,
    pub url: String,
}

/// A session the user shared (`SessionKit.SessionShare`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreSessionShareRecord {
    pub share_id: String,
    pub ref_name: String,
    pub last_snapshot_sha: String,
    pub shared_at_unix_ms: i64,
    pub pull_request: Option<i64>,
    pub comment_id: Option<i64>,
}

/// Where a taken-over session came from (`SessionKit.ShareOrigin`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreShareOriginRecord {
    pub sender_login: String,
    pub ref_name: String,
    pub snapshot_sha: String,
    pub shared_at_unix_ms: i64,
    pub source_agent: AgentKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreSessionRecord {
    pub id: String,
    pub title: String,
    pub goal: String,
    pub agent: AgentKind,
    pub model: Option<String>,
    pub effort: Option<AgentEffort>,
    pub project_id: Option<String>,
    pub working_directory: String,
    pub worktree: Option<CoreWorktreeRecord>,
    pub status: Option<SessionStatus>,
    pub waiting_reason: Option<SessionWaitingReason>,
    pub status_changed_at_unix_ms: Option<i64>,
    pub kanban_column_id: Option<String>,
    pub workflow_stage: Option<String>,
    pub starting_mode: SessionMode,
    pub agent_session_id: Option<String>,
    pub native_transcript_path: Option<String>,
    pub pending_handoff: Option<CorePendingHandoffRecord>,
    pub linked_issue: Option<CoreIssueLinkRecord>,
    pub share: Option<CoreSessionShareRecord>,
    pub shared_from: Option<CoreShareOriginRecord>,
    pub share_prompt_dismissed_pr: Option<i64>,
    pub terminal_scrollback: Vec<u8>,
    pub created_at_unix_ms: i64,
    pub last_active_at_unix_ms: i64,
    /// B16: row from a newer schema / unknown enum kept visible so orphan reap spares its tmux pane.
    pub is_unreadable: bool,
    pub unreadable_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct StoreLoadAllResult {
    pub projects: Vec<CoreProjectRecord>,
    pub sessions: Vec<CoreSessionRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreKanbanColumnRecord {
    pub id: String,
    pub title: String,
    pub order: i64,
    pub status_filter: Option<SessionStatus>,
    pub agent_filter: Option<AgentKind>,
    pub workflow_stage_filter: Option<String>,
    pub color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreKanbanBoardRecord {
    pub id: String,
    pub project_id: Option<String>,
    pub name: String,
    pub column_mode: String,
    pub custom_columns: Vec<CoreKanbanColumnRecord>,
    pub card_order: std::collections::HashMap<String, i64>,
    pub updated_at_unix_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreReviewCommentRecord {
    pub id: String,
    pub session_id: String,
    pub file_path: String,
    pub anchor_side: Option<String>,
    pub anchor_line: Option<i64>,
    pub body: String,
    pub created_at_unix_ms: i64,
    pub updated_at_unix_ms: i64,
    pub sent_at_unix_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreReviewedFileRecord {
    pub session_id: String,
    pub scope: String,
    pub file_path: String,
    pub diff_fingerprint: String,
    pub viewed_at_unix_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreAttributionSessionRecord {
    pub session_id: String,
    pub project_id: Option<String>,
    pub repository_key: String,
    pub agent: AgentKind,
    pub model: Option<String>,
    pub title: String,
    pub prompt: String,
    pub combined_patch_id: Option<String>,
    pub created_at_unix_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreAttributedCommitRecord {
    pub id: String,
    pub session_id: String,
    pub repository_key: String,
    pub author_email: String,
    pub author_time: i64,
    pub patch_id: Option<String>,
    pub original_sha: String,
    pub agent: AgentKind,
    pub model: Option<String>,
    pub recorded_at_unix_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreAttributedCommitLinkRecord {
    pub commit_id: String,
    pub sha: String,
    pub source: String,
    pub verified_at_unix_ms: i64,
}

// MARK: - Project & Session SQL

fn project_from_row(r: &Row<'_>) -> Result<CoreProjectRecord, StoreError> {
    let id: String = r.get(0)?;
    if !is_valid_uuid(&id) {
        return Err(StoreError::InvalidData { message: format!("Invalid project ID: {id}") });
    }
    let name: String = r.get(1)?;
    let root_path: String = r.get(2)?;
    let icon_type: Option<String> = r.get(3)?;
    let icon_value: Option<String> = r.get(4)?;
    let icon_data: Option<Vec<u8>> = r.get(5)?;
    let accent_color: Option<String> = r.get(6)?;
    let is_collaborative: bool = r.get::<_, Option<bool>>(7)?.unwrap_or(false);
    let icon = match icon_type.as_deref() {
        Some("symbol") => icon_value.map(|name| CoreProjectIcon::Symbol { name }),
        Some("emoji") => icon_value.map(|value| CoreProjectIcon::Emoji { value }),
        Some("custom") => icon_data.map(|data| CoreProjectIcon::Custom { data }),
        _ => None,
    };
    Ok(CoreProjectRecord { id, name, root_path, icon, accent_color, is_collaborative })
}

const SESSION_COLUMNS: &str = "id, title, goal, agent, projectID, workingDirectory, \
    worktreeBranchName, worktreePath, worktreeBaseCheckoutPath, status, createdAt, lastActiveAt, \
    terminalScrollback, model, effort, kanbanColumnID, workflowStage, agentSessionID, waitingReason, \
    nativeTranscriptPath, handoffSourceAgent, handoffSourceTranscriptPath, handoffStartedAt, \
    handoffSourceSessionID, handoffSourceModel, handoffSourceEffort, startingMode, statusChangedAt, \
    linkedIssueNumber, linkedIssueTitle, linkedIssueURL, shareJSON, sharedFromJSON, sharePromptDismissedPR";

fn decode_session_row(r: &Row<'_>) -> Result<Option<CoreSessionRecord>, StoreError> {
    let id: String = r.get(0)?;
    if !is_valid_uuid(&id) {
        return Ok(None);
    }
    let title: String = r.get(1)?;
    let goal: String = r.get(2)?;
    let agent_raw: String = r.get(3)?;
    let project_id: Option<String> = r.get(4)?;
    let working_directory: String = r.get(5)?;
    let wt_branch: Option<String> = r.get(6)?;
    let wt_path: Option<String> = r.get(7)?;
    let wt_base: Option<String> = r.get(8)?;
    let status_raw: String = r.get(9)?;
    let created_ms = row_req_ms(r, 10)?;
    let last_active_ms = row_req_ms(r, 11)?;
    let scrollback: Vec<u8> = r.get(12)?;
    let model: Option<String> = r.get(13)?;
    let effort_raw: Option<String> = r.get(14)?;
    let kanban_col_raw: Option<String> = r.get(15)?;
    let workflow_stage: Option<String> = r.get(16)?;
    let agent_session_id: Option<String> = r.get(17)?;
    let waiting_raw: Option<String> = r.get(18)?;
    let native_transcript: Option<String> = r.get(19)?;
    let ho_agent_raw: Option<String> = r.get(20)?;
    let ho_transcript: Option<String> = r.get(21)?;
    let ho_started_ms = row_opt_ms(r, 22)?;
    let ho_session_id: Option<String> = r.get(23)?;
    let ho_model: Option<String> = r.get(24)?;
    let ho_effort_raw: Option<String> = r.get(25)?;
    let starting_mode_raw: Option<String> = r.get(26)?;
    let status_changed_ms = row_opt_ms(r, 27)?;
    let issue_num: Option<i64> = r.get(28)?;
    let issue_title: Option<String> = r.get(29)?;
    let issue_url: Option<String> = r.get(30)?;
    // Unreadable JSON decodes as "not shared" rather than failing the session.
    let share = r.get::<_, Option<String>>(31)?.as_deref().and_then(decode_share);
    let shared_from = r.get::<_, Option<String>>(32)?.as_deref().and_then(decode_share_origin);
    let share_prompt_dismissed_pr: Option<i64> = r.get(33)?;

    let placeholder = |reason: String| -> CoreSessionRecord {
        CoreSessionRecord {
            id: id.clone(),
            title: if title.is_empty() { "Unreadable session".into() } else { title.clone() },
            goal: goal.clone(),
            agent: parse_agent(&agent_raw).unwrap_or(AgentKind::ClaudeCode),
            model: model.clone(),
            effort: effort_raw.as_deref().and_then(parse_effort),
            project_id: project_id.as_deref().filter(|p| is_valid_uuid(p)).map(str::to_string),
            working_directory: working_directory.clone(),
            worktree: match (wt_branch.clone(), wt_path.clone(), wt_base.clone()) {
                (Some(b), Some(p), Some(base)) => Some(CoreWorktreeRecord {
                    branch_name: b, worktree_path: p, base_checkout_path: base,
                }),
                _ => None,
            },
            status: Some(SessionStatus::Crashed),
            waiting_reason: None,
            status_changed_at_unix_ms: status_changed_ms,
            kanban_column_id: None,
            workflow_stage: None,
            starting_mode: SessionMode::Act,
            agent_session_id: None,
            native_transcript_path: None,
            pending_handoff: None,
            linked_issue: None,
            share: share.clone(),
            shared_from: shared_from.clone(),
            share_prompt_dismissed_pr,
            terminal_scrollback: Vec::new(),
            created_at_unix_ms: created_ms,
            last_active_at_unix_ms: last_active_ms,
            is_unreadable: true,
            unreadable_reason: Some(reason),
        }
    };

    let Some(agent) = parse_agent(&agent_raw) else {
        return Ok(Some(placeholder(format!("Unsupported agent '{agent_raw}'"))));
    };
    let status = if status_raw.is_empty() {
        None
    } else if let Some(s) = parse_status_legacy(&status_raw) {
        Some(s)
    } else {
        return Ok(Some(placeholder(format!("Unsupported status '{status_raw}'"))));
    };
    let waiting_reason = match waiting_raw.as_deref() {
        None => None,
        Some(w) => match parse_waiting_reason(w) {
            Some(parsed) => Some(parsed),
            None => return Ok(Some(placeholder(format!("Unsupported waitingReason '{w}'")))),
        },
    };
    let effort = match effort_raw.as_deref() {
        None => None,
        Some(e) => match parse_effort(e) {
            Some(parsed) => Some(parsed),
            None => return Ok(Some(placeholder(format!("Unsupported effort '{e}'")))),
        },
    };
    if let Some(pid) = project_id.as_deref() {
        if !is_valid_uuid(pid) {
            return Ok(Some(placeholder(format!("Invalid projectID '{pid}'"))));
        }
    }

    let pending_handoff = match (ho_agent_raw.as_deref().and_then(parse_agent), ho_session_id, ho_transcript, ho_started_ms) {
        (Some(sa), Some(sid), Some(tp), Some(started)) => Some(CorePendingHandoffRecord {
            source_agent: sa,
            source_session_id: sid,
            source_transcript_path: tp,
            source_model: ho_model,
            source_effort: ho_effort_raw.as_deref().and_then(parse_effort),
            started_at_unix_ms: started,
        }),
        _ => None,
    };
    let linked_issue = match (issue_num, issue_title, issue_url) {
        (Some(n), Some(t), Some(u)) if !u.is_empty() => Some(CoreIssueLinkRecord { number: n, title: t, url: u }),
        _ => None,
    };

    Ok(Some(CoreSessionRecord {
        id,
        title,
        goal,
        agent,
        model,
        effort,
        project_id,
        working_directory,
        worktree: match (wt_branch, wt_path, wt_base) {
            (Some(b), Some(p), Some(base)) => Some(CoreWorktreeRecord {
                branch_name: b, worktree_path: p, base_checkout_path: base,
            }),
            _ => None,
        },
        status,
        waiting_reason,
        status_changed_at_unix_ms: status_changed_ms,
        kanban_column_id: kanban_col_raw.filter(|c| is_valid_uuid(c)),
        workflow_stage,
        starting_mode: starting_mode_raw.as_deref().and_then(parse_mode).unwrap_or(SessionMode::Act),
        agent_session_id,
        native_transcript_path: native_transcript,
        pending_handoff,
        linked_issue,
        share,
        shared_from,
        share_prompt_dismissed_pr,
        terminal_scrollback: scrollback,
        created_at_unix_ms: created_ms,
        last_active_at_unix_ms: last_active_ms,
        is_unreadable: false,
        unreadable_reason: None,
    }))
}

pub fn load_all_rows(conn: &Connection) -> Result<StoreLoadAllResult, StoreError> {
    let mut p_stmt = conn.prepare("SELECT id, name, rootPath, iconType, iconValue, iconData, accentColor, isCollaborative FROM project")?;
    let mut projects = Vec::new();
    let mut p_rows = p_stmt.query([])?;
    while let Some(r) = p_rows.next()? {
        projects.push(project_from_row(r)?);
    }

    let mut s_stmt = conn.prepare(&format!("SELECT {SESSION_COLUMNS} FROM session"))?;
    let mut sessions = Vec::new();
    let mut s_rows = s_stmt.query([])?;
    while let Some(r) = s_rows.next()? {
        if let Some(sess) = decode_session_row(r)? {
            sessions.push(sess);
        }
    }
    Ok(StoreLoadAllResult { projects, sessions })
}

pub fn upsert_project(conn: &mut Connection, project: &CoreProjectRecord) -> Result<(), StoreError> {
    let (icon_type, icon_value, icon_data): (Option<&str>, Option<&str>, Option<&[u8]>) = match &project.icon {
        Some(CoreProjectIcon::Symbol { name }) => (Some("symbol"), Some(name.as_str()), None),
        Some(CoreProjectIcon::Emoji { value }) => (Some("emoji"), Some(value.as_str()), None),
        Some(CoreProjectIcon::Custom { data }) => (Some("custom"), None, Some(data.as_slice())),
        None => (None, None, None),
    };
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "INSERT INTO project (id, name, rootPath, iconType, iconValue, iconData, accentColor, isCollaborative)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(id) DO UPDATE SET
            name=excluded.name, rootPath=excluded.rootPath, iconType=excluded.iconType,
            iconValue=excluded.iconValue, iconData=excluded.iconData, accentColor=excluded.accentColor,
            isCollaborative=excluded.isCollaborative",
        params![project.id, project.name, project.root_path, icon_type, icon_value, icon_data, project.accent_color, project.is_collaborative],
    )?;
    tx.commit()?;
    Ok(())
}

/// Saves sessions without touching `terminalScrollback` on update (B13).
pub fn upsert_sessions(conn: &mut Connection, sessions: &[CoreSessionRecord]) -> Result<(), StoreError> {
    let writable: Vec<&CoreSessionRecord> = sessions.iter().filter(|s| !s.is_unreadable).collect();
    if writable.is_empty() {
        return Ok(());
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut stmt = tx.prepare(&format!(
        "INSERT INTO session ({SESSION_COLUMNS}) VALUES (
            ?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32,?33,?34
         )
         ON CONFLICT(id) DO UPDATE SET
            title=excluded.title, goal=excluded.goal, agent=excluded.agent, projectID=excluded.projectID,
            workingDirectory=excluded.workingDirectory, worktreeBranchName=excluded.worktreeBranchName,
            worktreePath=excluded.worktreePath, worktreeBaseCheckoutPath=excluded.worktreeBaseCheckoutPath,
            status=excluded.status, createdAt=excluded.createdAt, lastActiveAt=excluded.lastActiveAt,
            model=excluded.model, effort=excluded.effort, kanbanColumnID=excluded.kanbanColumnID,
            workflowStage=excluded.workflowStage, agentSessionID=excluded.agentSessionID,
            waitingReason=excluded.waitingReason, nativeTranscriptPath=excluded.nativeTranscriptPath,
            handoffSourceAgent=excluded.handoffSourceAgent, handoffSourceTranscriptPath=excluded.handoffSourceTranscriptPath,
            handoffStartedAt=excluded.handoffStartedAt, handoffSourceSessionID=excluded.handoffSourceSessionID,
            handoffSourceModel=excluded.handoffSourceModel, handoffSourceEffort=excluded.handoffSourceEffort,
            startingMode=excluded.startingMode, statusChangedAt=excluded.statusChangedAt,
            linkedIssueNumber=excluded.linkedIssueNumber, linkedIssueTitle=excluded.linkedIssueTitle,
            linkedIssueURL=excluded.linkedIssueURL, shareJSON=excluded.shareJSON,
            sharedFromJSON=excluded.sharedFromJSON, sharePromptDismissedPR=excluded.sharePromptDismissedPR"
    ))?;
    for s in writable {
        let status_s = s.status.map(status_str).unwrap_or("");
        let mode_s = if s.starting_mode == SessionMode::Act { None } else { Some("plan") };
        let (ho_agent, ho_tp, ho_started, ho_sid, ho_model, ho_effort) = match &s.pending_handoff {
            Some(h) => (
                Some(agent_str(h.source_agent)),
                Some(h.source_transcript_path.as_str()),
                Some(unix_ms_to_sqlite(h.started_at_unix_ms)),
                Some(h.source_session_id.as_str()),
                h.source_model.as_deref(),
                h.source_effort.map(effort_str),
            ),
            None => (None, None, None, None, None, None),
        };
        let (in_num, in_title, in_url) = match &s.linked_issue {
            Some(i) => (Some(i.number), Some(i.title.as_str()), Some(i.url.as_str())),
            None => (None, None, None),
        };
        stmt.execute(params![
            s.id, s.title, s.goal, agent_str(s.agent), s.project_id, s.working_directory,
            s.worktree.as_ref().map(|w| w.branch_name.as_str()),
            s.worktree.as_ref().map(|w| w.worktree_path.as_str()),
            s.worktree.as_ref().map(|w| w.base_checkout_path.as_str()),
            status_s, unix_ms_to_sqlite(s.created_at_unix_ms), unix_ms_to_sqlite(s.last_active_at_unix_ms),
            s.terminal_scrollback, s.model, s.effort.map(effort_str), s.kanban_column_id,
            s.workflow_stage, s.agent_session_id, s.waiting_reason.map(waiting_reason_str),
            s.native_transcript_path, ho_agent, ho_tp, ho_started, ho_sid, ho_model, ho_effort,
            mode_s, s.status_changed_at_unix_ms.map(unix_ms_to_sqlite), in_num, in_title, in_url,
            s.share.as_ref().map(encode_share), s.shared_from.as_ref().map(encode_share_origin),
            s.share_prompt_dismissed_pr
        ])?;
    }
    drop(stmt);
    tx.commit()?;
    Ok(())
}

// MARK: - Kanban JSON soft parser & SQL

pub fn decode_kanban_custom_columns(json: &str) -> Vec<CoreKanbanColumnRecord> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(json) else { return Vec::new() };
    items.into_iter().filter_map(|v| {
        let m = v.as_object()?;
        let id = m.get("id")?.as_str().filter(|s| is_valid_uuid(s))?.to_string();
        let title = m.get("title")?.as_str()?.to_string();
        let order = m.get("order").and_then(|o| o.as_i64().or_else(|| o.as_f64().map(|f| f as i64)))?;
        Some(CoreKanbanColumnRecord {
            id,
            title,
            order,
            status_filter: m.get("statusFilter").and_then(Value::as_str).and_then(parse_status_legacy),
            agent_filter: m.get("agentFilter").and_then(Value::as_str).and_then(parse_agent),
            workflow_stage_filter: m.get("workflowStageFilter").and_then(Value::as_str).map(str::to_string),
            color: m.get("color").and_then(Value::as_str).map(str::to_string),
        })
    }).collect()
}

fn kanban_board_from_row(r: &Row<'_>) -> Result<CoreKanbanBoardRecord, StoreError> {
    let id: String = r.get(0)?;
    if !is_valid_uuid(&id) {
        return Err(StoreError::InvalidData { message: format!("Invalid board ID: {id}") });
    }
    let project_id: Option<String> = r.get(1)?;
    if let Some(pid) = project_id.as_deref() {
        if !is_valid_uuid(pid) {
            return Err(StoreError::InvalidData { message: format!("Invalid board projectID: {pid}") });
        }
    }
    let name: String = r.get(2)?;
    let column_mode: String = r.get(3)?;
    if !matches!(column_mode.as_str(), "status" | "agents" | "workflow" | "custom") {
        return Err(StoreError::InvalidData { message: format!("Invalid columnMode: {column_mode}") });
    }
    let cols_json: String = r.get(4)?;
    let order_json: String = r.get(5)?;
    let updated_ms = row_req_ms(r, 6)?;
    let card_order = serde_json::from_str::<std::collections::HashMap<String, i64>>(&order_json).unwrap_or_default();
    Ok(CoreKanbanBoardRecord {
        id, project_id, name, column_mode,
        custom_columns: decode_kanban_custom_columns(&cols_json),
        card_order,
        updated_at_unix_ms: updated_ms,
    })
}

pub fn load_kanban_boards(conn: &Connection) -> Result<Vec<CoreKanbanBoardRecord>, StoreError> {
    let mut stmt = conn.prepare("SELECT id, projectID, name, columnMode, customColumnsJSON, cardOrderJSON, updatedAt FROM kanban_board")?;
    let mut out = Vec::new();
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? { out.push(kanban_board_from_row(r)?); }
    Ok(out)
}

pub fn load_kanban_board(conn: &Connection, id: &str) -> Result<Option<CoreKanbanBoardRecord>, StoreError> {
    conn.query_row(
        "SELECT id, projectID, name, columnMode, customColumnsJSON, cardOrderJSON, updatedAt FROM kanban_board WHERE id = ?1",
        [id],
        |r| Ok(kanban_board_from_row(r)),
    ).optional()?.transpose()
}

pub fn load_kanban_board_for_project(conn: &Connection, project_id: Option<&str>) -> Result<Option<CoreKanbanBoardRecord>, StoreError> {
    match project_id {
        Some(pid) => conn.query_row(
            "SELECT id, projectID, name, columnMode, customColumnsJSON, cardOrderJSON, updatedAt FROM kanban_board WHERE projectID = ?1",
            [pid],
            |r| Ok(kanban_board_from_row(r)),
        ).optional()?.transpose(),
        None => conn.query_row(
            "SELECT id, projectID, name, columnMode, customColumnsJSON, cardOrderJSON, updatedAt FROM kanban_board WHERE projectID IS NULL",
            [],
            |r| Ok(kanban_board_from_row(r)),
        ).optional()?.transpose(),
    }
}

pub fn save_kanban_board(conn: &mut Connection, board: &CoreKanbanBoardRecord) -> Result<(), StoreError> {
    let cols_json = serde_json::to_string(&board.custom_columns.iter().map(|c| {
        let mut m = Map::new();
        m.insert("id".into(), Value::String(c.id.clone()));
        m.insert("title".into(), Value::String(c.title.clone()));
        m.insert("order".into(), Value::Number(c.order.into()));
        if let Some(s) = c.status_filter { m.insert("statusFilter".into(), Value::String(status_str(s).into())); }
        if let Some(a) = c.agent_filter { m.insert("agentFilter".into(), Value::String(agent_str(a).into())); }
        if let Some(w) = &c.workflow_stage_filter { m.insert("workflowStageFilter".into(), Value::String(w.clone())); }
        if let Some(col) = &c.color { m.insert("color".into(), Value::String(col.clone())); }
        Value::Object(m)
    }).collect::<Vec<_>>()).map_err(|e| StoreError::InvalidData { message: e.to_string() })?;
    let order_json = serde_json::to_string(&board.card_order).map_err(|e| StoreError::InvalidData { message: e.to_string() })?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "INSERT INTO kanban_board (id, projectID, name, columnMode, customColumnsJSON, cardOrderJSON, updatedAt)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(id) DO UPDATE SET
            projectID=excluded.projectID, name=excluded.name, columnMode=excluded.columnMode,
            customColumnsJSON=excluded.customColumnsJSON, cardOrderJSON=excluded.cardOrderJSON,
            updatedAt=excluded.updatedAt",
        params![board.id, board.project_id, board.name, board.column_mode, cols_json, order_json, unix_ms_to_sqlite(board.updated_at_unix_ms)],
    )?;
    if board.column_mode == "custom" {
        tx.execute("DELETE FROM kanban_column WHERE boardID = ?1", [&board.id])?;
        for c in &board.custom_columns {
            tx.execute(
                "INSERT INTO kanban_column (id, boardID, title, \"order\", statusFilter, agentFilter, workflowStageFilter, color)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![c.id, board.id, c.title, c.order, c.status_filter.map(status_str), c.agent_filter.map(agent_str), c.workflow_stage_filter, c.color],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

// MARK: - Review & Commit Attribution

pub fn load_review_comments(conn: &Connection, session_id: &str) -> Result<Vec<CoreReviewCommentRecord>, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT id, sessionID, filePath, anchorSide, anchorLine, body, createdAt, updatedAt, sentAt
         FROM review_comment WHERE sessionID = ?1 ORDER BY createdAt",
    )?;
    let mut out = Vec::new();
    let mut rows = stmt.query([session_id])?;
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        let sid: String = r.get(1)?;
        let side: Option<String> = r.get(3)?;
        let line: Option<i64> = r.get(4)?;
        if !is_valid_uuid(&id) || !is_valid_uuid(&sid) || side.is_some() != line.is_some() {
            return Err(StoreError::InvalidData { message: format!("Invalid review comment row {id}") });
        }
        if let Some(ref sd) = side {
            if !matches!(sd.as_str(), "old" | "new") {
                return Err(StoreError::InvalidData { message: format!("Invalid anchorSide {sd}") });
            }
        }
        out.push(CoreReviewCommentRecord {
            id, session_id: sid, file_path: r.get(2)?, anchor_side: side, anchor_line: line,
            body: r.get(5)?, created_at_unix_ms: row_req_ms(r, 6)?,
            updated_at_unix_ms: row_req_ms(r, 7)?, sent_at_unix_ms: row_opt_ms(r, 8)?,
        });
    }
    Ok(out)
}

pub fn load_reviewed_files(conn: &Connection, session_id: &str) -> Result<Vec<CoreReviewedFileRecord>, StoreError> {
    let mut stmt = conn.prepare("SELECT sessionID, scope, filePath, diffFingerprint, viewedAt FROM review_viewed_file WHERE sessionID = ?1")?;
    let mut out = Vec::new();
    let mut rows = stmt.query([session_id])?;
    while let Some(r) = rows.next()? {
        let sid: String = r.get(0)?;
        let scope: String = r.get(1)?;
        if !is_valid_uuid(&sid) || !matches!(scope.as_str(), "branch" | "uncommitted") {
            continue;
        }
        out.push(CoreReviewedFileRecord {
            session_id: sid, scope, file_path: r.get(2)?,
            diff_fingerprint: r.get(3)?, viewed_at_unix_ms: row_req_ms(r, 4)?,
        });
    }
    Ok(out)
}

pub fn load_attribution_sessions(conn: &Connection, repo_key: &str) -> Result<Vec<CoreAttributionSessionRecord>, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT sessionID, projectID, repositoryKey, agent, model, title, prompt, combinedPatchID, createdAt
         FROM attribution_session WHERE repositoryKey = ?1",
    )?;
    let mut out = Vec::new();
    let mut rows = stmt.query([repo_key])?;
    while let Some(r) = rows.next()? {
        let sid: String = r.get(0)?;
        let agent_s: String = r.get(3)?;
        let (Some(agent), true) = (parse_agent(&agent_s), is_valid_uuid(&sid)) else { continue };
        let pid: Option<String> = r.get(1)?;
        out.push(CoreAttributionSessionRecord {
            session_id: sid, project_id: pid.filter(|p| is_valid_uuid(p)),
            repository_key: r.get(2)?, agent, model: r.get(4)?,
            title: r.get(5)?, prompt: r.get(6)?, combined_patch_id: r.get(7)?,
            created_at_unix_ms: row_req_ms(r, 8)?,
        });
    }
    Ok(out)
}

pub fn load_attributed_commits(conn: &Connection, repo_key: &str) -> Result<Vec<CoreAttributedCommitRecord>, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT id, sessionID, repositoryKey, authorEmail, authorTime, patchID, originalSHA, agent, model, recordedAt
         FROM attributed_commit WHERE repositoryKey = ?1 ORDER BY authorTime",
    )?;
    let mut out = Vec::new();
    let mut rows = stmt.query([repo_key])?;
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        let sid: String = r.get(1)?;
        let agent_s: String = r.get(7)?;
        let (Some(agent), true, true) = (parse_agent(&agent_s), is_valid_uuid(&id), is_valid_uuid(&sid)) else { continue };
        out.push(CoreAttributedCommitRecord {
            id, session_id: sid, repository_key: r.get(2)?,
            author_email: r.get(3)?, author_time: r.get(4)?, patch_id: r.get(5)?,
            original_sha: r.get(6)?, agent, model: r.get(8)?,
            recorded_at_unix_ms: row_req_ms(r, 9)?,
        });
    }
    Ok(out)
}

pub fn load_attributed_commit_links(conn: &Connection, repo_key: &str) -> Result<Vec<CoreAttributedCommitLinkRecord>, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT l.commitID, l.sha, l.source, l.verifiedAt
         FROM attributed_commit_link l
         JOIN attributed_commit c ON c.id = l.commitID
         WHERE c.repositoryKey = ?1",
    )?;
    let mut out = Vec::new();
    let mut rows = stmt.query([repo_key])?;
    while let Some(r) = rows.next()? {
        let cid: String = r.get(0)?;
        let source: String = r.get(2)?;
        if !is_valid_uuid(&cid) || !matches!(source.as_str(), "recorded" | "rewrite" | "authorTime" | "squash") {
            continue;
        }
        out.push(CoreAttributedCommitLinkRecord {
            commit_id: cid, sha: r.get(1)?, source, verified_at_unix_ms: row_req_ms(r, 3)?,
        });
    }
    Ok(out)
}

// MARK: - Share JSON (Swift `JSONEncoder` defaults: `Date` as seconds since 2001)

const APPLE_EPOCH_UNIX_MS: i64 = 978_307_200_000;

fn apple_date(unix_ms: i64) -> f64 {
    (unix_ms - APPLE_EPOCH_UNIX_MS) as f64 / 1000.0
}

fn unix_ms(apple: Option<f64>) -> Option<i64> {
    Some((apple? * 1000.0).round() as i64 + APPLE_EPOCH_UNIX_MS)
}

pub(crate) fn encode_share(s: &CoreSessionShareRecord) -> String {
    let mut v = serde_json::json!({
        "shareID": s.share_id, "refName": s.ref_name, "lastSnapshotSHA": s.last_snapshot_sha,
        "sharedAt": apple_date(s.shared_at_unix_ms),
    });
    if let Some(p) = s.pull_request { v["pullRequest"] = p.into(); }
    if let Some(c) = s.comment_id { v["commentID"] = c.into(); }
    v.to_string()
}

pub(crate) fn decode_share(json: &str) -> Option<CoreSessionShareRecord> {
    let v: Value = serde_json::from_str(json).ok()?;
    Some(CoreSessionShareRecord {
        share_id: v.get("shareID")?.as_str()?.into(),
        ref_name: v.get("refName")?.as_str()?.into(),
        last_snapshot_sha: v.get("lastSnapshotSHA")?.as_str()?.into(),
        shared_at_unix_ms: unix_ms(v.get("sharedAt")?.as_f64())?,
        pull_request: v.get("pullRequest").and_then(Value::as_i64),
        comment_id: v.get("commentID").and_then(Value::as_i64),
    })
}

pub(crate) fn encode_share_origin(o: &CoreShareOriginRecord) -> String {
    serde_json::json!({
        "senderLogin": o.sender_login, "refName": o.ref_name, "snapshotSHA": o.snapshot_sha,
        "sharedAt": apple_date(o.shared_at_unix_ms), "sourceAgent": agent_str(o.source_agent),
    })
    .to_string()
}

pub(crate) fn decode_share_origin(json: &str) -> Option<CoreShareOriginRecord> {
    let v: Value = serde_json::from_str(json).ok()?;
    Some(CoreShareOriginRecord {
        sender_login: v.get("senderLogin")?.as_str()?.into(),
        ref_name: v.get("refName")?.as_str()?.into(),
        snapshot_sha: v.get("snapshotSHA")?.as_str()?.into(),
        shared_at_unix_ms: unix_ms(v.get("sharedAt")?.as_f64())?,
        source_agent: parse_agent(v.get("sourceAgent")?.as_str()?)?,
    })
}

#[cfg(test)]
mod share_json_tests {
    use super::*;

    #[test]
    fn decodes_what_swift_wrote() {
        // `JSONEncoder().encode(SessionShare(...))` from a Multiplayer build.
        let swift = r#"{"shareID":"ab12cd34","refName":"refs\/flotilla\/shares\/alice\/x-ab12cd34","lastSnapshotSHA":"f00","sharedAt":784200000.5,"pullRequest":7}"#;
        let share = decode_share(swift).unwrap();
        assert_eq!(share.ref_name, "refs/flotilla/shares/alice/x-ab12cd34");
        assert_eq!(share.shared_at_unix_ms, 978_307_200_000 + 784_200_000_500);
        assert_eq!((share.pull_request, share.comment_id), (Some(7), None));
        assert_eq!(decode_share(&encode_share(&share)), Some(share));
        let origin = CoreShareOriginRecord {
            sender_login: "bob".into(), ref_name: "r".into(), snapshot_sha: "s".into(),
            shared_at_unix_ms: 1_700_000_000_000, source_agent: AgentKind::CodexCli,
        };
        assert_eq!(decode_share_origin(&encode_share_origin(&origin)), Some(origin));
        assert_eq!(decode_share("{garbage"), None);
    }
}
