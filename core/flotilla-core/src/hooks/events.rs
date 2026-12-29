//! Single-pass hook JSONL parsing and an identity/truncation-aware file tailer.

use crate::domain::{AgentKind, SessionStatus, SessionWaitingReason};
use serde_json::{Map, Value};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct HookStatusObservation {
    pub status: SessionStatus,
    pub waiting_reason: Option<SessionWaitingReason>,
    pub cause: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct HookPermissionRequest {
    pub agent: AgentKind,
    pub tool_name: String,
    pub primary_argument: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct HookSessionIdentity {
    pub agent: AgentKind,
    pub native_session_id: String,
    pub source: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct HookLine {
    pub status: Option<HookStatusObservation>,
    pub permission: Option<HookPermissionRequest>,
    pub identity: Option<HookSessionIdentity>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct HookTailStart {
    pub offset: u64,
    pub file_identity: Option<u64>,
}

#[cfg_attr(feature = "ffi", uniffi::export(with_foreign))]
pub trait HookEventSink: Send + Sync {
    fn on_line(&self, line: HookLine);
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_hook_line(line: String, agent: AgentKind) -> HookLine {
    parse_hook_line_ref(&line, agent)
}

pub fn parse_hook_line_ref(line: &str, agent: AgentKind) -> HookLine {
    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(line) else {
        return HookLine::default();
    };
    let summary = payload_summary(&obj, agent, 200);
    let make_obs = |status: SessionStatus, reason: Option<SessionWaitingReason>, base: String| {
        let waiting_reason = if status == SessionStatus::WaitingForInput { reason } else { None };
        let cause = match &summary {
            Some(s) => format!("{base} | {s}"),
            None => base,
        };
        HookStatusObservation { status, waiting_reason, cause }
    };

    match agent {
        AgentKind::ClaudeCode => parse_claude(&obj, &make_obs),
        AgentKind::Antigravity => parse_antigravity(&obj, &make_obs),
        AgentKind::CodexCli => parse_codex(&obj, &make_obs),
        AgentKind::OpenCode => parse_opencode(&obj, &make_obs),
        AgentKind::CursorAgent => parse_cursor(&obj, &make_obs),
        AgentKind::Pi => super::pi::parse_pi(&obj),
    }
}

fn str_field<'a>(obj: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    obj.get(key).and_then(Value::as_str)
}

fn obj_field<'a>(obj: &'a Map<String, Value>, key: &str) -> Option<&'a Map<String, Value>> {
    obj.get(key).and_then(Value::as_object)
}

fn tool_label(tool: Option<&str>) -> String {
    match tool {
        Some(t) => format!("tool={t}"),
        None => "tool=unknown".into(),
    }
}

fn obs(
    make_obs: &dyn Fn(SessionStatus, Option<SessionWaitingReason>, String) -> HookStatusObservation,
    status: SessionStatus,
    reason: Option<SessionWaitingReason>,
    base: String,
) -> Option<HookStatusObservation> {
    Some(make_obs(status, reason, base))
}

fn parse_claude(
    obj: &Map<String, Value>,
    make_obs: &dyn Fn(SessionStatus, Option<SessionWaitingReason>, String) -> HookStatusObservation,
) -> HookLine {
    use SessionStatus::*;
    use SessionWaitingReason::*;
    let Some(event) = str_field(obj, "hook_event_name") else {
        return HookLine::default();
    };
    let mut out = HookLine::default();
    if event == "SessionStart" {
        if let Some(id) = str_field(obj, "session_id").filter(|s| !s.is_empty()) {
            out.identity = Some(HookSessionIdentity {
                agent: AgentKind::ClaudeCode,
                native_session_id: id.into(),
                source: str_field(obj, "source").map(str::to_string),
            });
        }
        return out;
    }
    if event == "PermissionRequest" {
        if let Some(tool) = str_field(obj, "tool_name") {
            let input = obj_field(obj, "tool_input");
            out.permission = Some(HookPermissionRequest {
                agent: AgentKind::ClaudeCode,
                tool_name: tool.into(),
                primary_argument: primary_argument(tool, input),
            });
        }
    }
    // Claude's background helpers carry `agent_id` with no `agent_type`.
    if str_field(obj, "agent_id").is_some() && str_field(obj, "agent_type").unwrap_or("").is_empty() {
        return out;
    }

    out.status = match event {
        "Notification" => {
            let kind = str_field(obj, "notification_type").unwrap_or("").to_lowercase();
            match kind.as_str() {
                "idle_prompt" => obs(make_obs, ReadyForReview, None, "hook: Notification/idle_prompt".into()),
                "permission_prompt" => {
                    let msg = str_field(obj, "message").unwrap_or("").to_lowercase();
                    let r = if msg.contains("plan") { PlanApproval } else { Permission };
                    obs(make_obs, WaitingForInput, Some(r), "hook: Notification/permission_prompt".into())
                }
                "elicitation_dialog" | "elicitation_url_dialog" | "agent_needs_input" => {
                    obs(make_obs, WaitingForInput, Some(Question), format!("hook: Notification/{kind}"))
                }
                "elicitation_complete" | "elicitation_response" | "quota_auto_resume_fired" => {
                    obs(make_obs, Working, None, format!("hook: Notification/{kind}"))
                }
                _ => None,
            }
        }
        "UserPromptSubmit" => obs(make_obs, Working, None, "hook: UserPromptSubmit".into()),
        "StopFailure" => {
            let kind = str_field(obj, "error").unwrap_or("unknown");
            obs(make_obs, ReadyForReview, None, format!("hook: StopFailure {kind}"))
        }
        "PostToolUseFailure" => {
            let label = tool_label(str_field(obj, "tool_name"));
            if obj.get("is_interrupt").and_then(Value::as_bool) == Some(true) {
                obs(make_obs, ReadyForReview, None, format!("hook: PostToolUseFailure interrupted {label}"))
            } else {
                obs(make_obs, Working, None, format!("hook: PostToolUseFailure {label}"))
            }
        }
        "PermissionDenied" => {
            obs(make_obs, Working, None, format!("hook: PermissionDenied {}", tool_label(str_field(obj, "tool_name"))))
        }
        "PreCompact" | "SubagentStart" => obs(make_obs, Working, None, format!("hook: {event}")),
        "PostCompact" => {
            let manual = str_field(obj, "trigger") == Some("manual");
            obs(make_obs, if manual { ReadyForReview } else { Working }, None, format!("hook: PostCompact {}", if manual { "manual" } else { "auto" }))
        }
        "PreToolUse" => {
            let tool = str_field(obj, "tool_name");
            claude_interactive(tool, "PreToolUse", make_obs)
                .or_else(|| obs(make_obs, Working, None, format!("hook: PreToolUse {}", tool_label(tool))))
        }
        "PermissionRequest" => {
            let tool = str_field(obj, "tool_name");
            claude_interactive(tool, "PermissionRequest", make_obs)
                .or_else(|| obs(make_obs, WaitingForInput, Some(Permission), format!("hook: PermissionRequest {}", tool_label(tool))))
        }
        "Stop" => obs(make_obs, ReadyForReview, None, "hook: Stop".into()),
        "PostToolUse" => obs(make_obs, Working, None, format!("hook: PostToolUse {}", tool_label(str_field(obj, "tool_name")))),
        _ => None,
    };
    out
}

fn claude_interactive(
    tool: Option<&str>,
    event: &str,
    make_obs: &dyn Fn(SessionStatus, Option<SessionWaitingReason>, String) -> HookStatusObservation,
) -> Option<HookStatusObservation> {
    match tool.map(str::to_lowercase).as_deref() {
        Some("exitplanmode") => obs(make_obs, SessionStatus::WaitingForInput, Some(SessionWaitingReason::PlanApproval), format!("hook: {event} ExitPlanMode")),
        Some("askuserquestion") => obs(make_obs, SessionStatus::WaitingForInput, Some(SessionWaitingReason::Question), format!("hook: {event} AskUserQuestion")),
        _ => None,
    }
}

fn parse_antigravity(
    obj: &Map<String, Value>,
    make_obs: &dyn Fn(SessionStatus, Option<SessionWaitingReason>, String) -> HookStatusObservation,
) -> HookLine {
    use SessionStatus::*;
    use SessionWaitingReason::*;
    let (Some(event), Some(payload)) = (str_field(obj, "event"), obj_field(obj, "payload")) else {
        return HookLine::default();
    };
    let tool_call = obj_field(payload, "toolCall");
    let tool_name = tool_call.and_then(|tc| str_field(tc, "name"));
    let status = match event {
        "PreToolUse" => {
            if tool_name == Some("ask_question") {
                obs(make_obs, WaitingForInput, Some(Question), "hook: PreToolUse ask_question".into())
            } else {
                obs(make_obs, Working, None, format!("hook: PreToolUse {}", tool_label(tool_name)))
            }
        }
        "PostToolUse" => {
            let plan_feedback = tool_name == Some("write_to_file")
                && tool_call.and_then(|tc| obj_field(tc, "args")).or_else(|| obj_field(payload, "args"))
                    .and_then(|args| obj_field(args, "ArtifactMetadata"))
                    .and_then(|meta| meta.get("RequestFeedback"))
                    .and_then(Value::as_bool) == Some(true);
            if plan_feedback {
                obs(make_obs, WaitingForInput, Some(PlanApproval), "hook: PostToolUse write_to_file with RequestFeedback".into())
            } else {
                obs(make_obs, Working, None, format!("hook: PostToolUse {}", tool_label(tool_name)))
            }
        }
        "PreInvocation" => {
            let num = payload.get("invocationNum").and_then(Value::as_i64).map(|n| n.to_string()).unwrap_or_else(|| "?".into());
            obs(make_obs, Working, None, format!("hook: PreInvocation {num}"))
        }
        "Stop" if payload.get("fullyIdle").and_then(Value::as_bool) == Some(true) => {
            let reason = str_field(payload, "terminationReason").filter(|s| !s.is_empty()).unwrap_or("unknown");
            obs(make_obs, ReadyForReview, None, format!("hook: Stop fullyIdle=true {reason}"))
        }
        _ => None,
    };
    HookLine { status, ..Default::default() }
}

fn parse_codex(
    obj: &Map<String, Value>,
    make_obs: &dyn Fn(SessionStatus, Option<SessionWaitingReason>, String) -> HookStatusObservation,
) -> HookLine {
    use SessionStatus::*;
    use SessionWaitingReason::*;
    let Some(event) = str_field(obj, "hook_event_name") else {
        return HookLine::default();
    };
    let mut out = HookLine::default();
    if event == "PermissionRequest" {
        if let Some(tool) = str_field(obj, "tool_name") {
            out.permission = Some(HookPermissionRequest {
                agent: AgentKind::CodexCli,
                tool_name: tool.into(),
                primary_argument: primary_argument(tool, obj_field(obj, "tool_input")),
            });
        }
    }
    out.status = match event {
        "UserPromptSubmit" => obs(make_obs, Working, None, "hook: UserPromptSubmit".into()),
        "Interrupt" => obs(make_obs, ReadyForReview, None, "hook: Interrupt".into()),
        "PreToolUse" => {
            let lowered = str_field(obj, "tool_name").map(str::to_lowercase);
            let label = tool_label(lowered.as_deref());
            if matches!(lowered.as_deref(), Some("request_user_input" | "askuserquestion")) {
                obs(make_obs, WaitingForInput, Some(Question), format!("hook: PreToolUse {label}"))
            } else {
                obs(make_obs, Working, None, format!("hook: PreToolUse {label}"))
            }
        }
        "PostToolUse" => obs(make_obs, Working, None, format!("hook: PostToolUse {}", tool_label(str_field(obj, "tool_name")))),
        "Stop" => {
            if matches!(obj.get("last_assistant_message"), Some(Value::Null)) {
                obs(make_obs, WaitingForInput, Some(PlanApproval), "hook: Stop with last_assistant_message=null (plan mode)".into())
            } else {
                obs(make_obs, ReadyForReview, None, "hook: Stop".into())
            }
        }
        "PermissionRequest" => obs(make_obs, WaitingForInput, Some(Permission), "hook: PermissionRequest".into()),
        _ => None,
    };
    out
}

fn parse_opencode(
    obj: &Map<String, Value>,
    make_obs: &dyn Fn(SessionStatus, Option<SessionWaitingReason>, String) -> HookStatusObservation,
) -> HookLine {
    use SessionStatus::*;
    use SessionWaitingReason::*;
    let Some(event) = str_field(obj, "event") else {
        return HookLine::default();
    };
    let mut out = HookLine::default();
    if event == "session.created" {
        if let Some(id) = str_field(obj, "sessionID").filter(|s| !s.is_empty()) {
            out.identity = Some(HookSessionIdentity {
                agent: AgentKind::OpenCode,
                native_session_id: id.into(),
                source: Some("created".into()),
            });
        }
        return out;
    }
    out.status = match event {
        "tool.execute.before" | "tool.execute.after" => {
            obs(make_obs, Working, None, format!("hook: {event} {}", tool_label(str_field(obj, "tool"))))
        }
        "session.status" => match str_field(obj, "status") {
            Some("busy") => obs(make_obs, Working, None, "hook: session.status busy".into()),
            Some("retry") => {
                let attempt = obj.get("attempt").and_then(Value::as_i64).map(|a| format!(" attempt={a}")).unwrap_or_default();
                obs(make_obs, Working, None, format!("hook: session.status retry{attempt}"))
            }
            Some("idle") => obs(make_obs, ReadyForReview, None, "hook: session.status idle".into()),
            _ => None,
        },
        "session.idle" | "session.error" => obs(make_obs, ReadyForReview, None, format!("hook: {event}")),
        "permission.asked" | "permission.v2.asked" => obs(make_obs, WaitingForInput, Some(Permission), format!("hook: {event}")),
        "question.asked" | "question.v2.asked" => obs(make_obs, WaitingForInput, Some(Question), format!("hook: {event}")),
        "permission.replied" | "permission.v2.replied" | "question.replied" | "question.v2.replied"
        | "question.rejected" | "question.v2.rejected" | "session.compacted" => {
            obs(make_obs, Working, None, format!("hook: {event}"))
        }
        _ => None,
    };
    out
}

fn parse_cursor(
    obj: &Map<String, Value>,
    make_obs: &dyn Fn(SessionStatus, Option<SessionWaitingReason>, String) -> HookStatusObservation,
) -> HookLine {
    use SessionStatus::*;
    use SessionWaitingReason::*;
    let Some(event) = str_field(obj, "hook_event_name") else {
        return HookLine::default();
    };
    let payload = obj_field(obj, "payload").unwrap_or(obj);
    let status = match event {
        "beforeSubmitPrompt" => obs(make_obs, Working, None, format!("hook: {event}")),
        "preToolUse" | "beforeShellExecution" | "beforeMCPExecution" => {
            let tool = str_field(payload, "tool_name").or_else(|| str_field(payload, "toolName"));
            let lowered = tool.map(str::to_lowercase);
            let reason = matches!(lowered.as_deref(), Some("askquestion" | "ask_question" | "request_user_input")).then_some(Question);
            obs(make_obs, if reason.is_some() { WaitingForInput } else { Working }, reason, format!("hook: {event} {}", tool_label(tool)))
        }
        "postToolUse" | "afterShellExecution" | "afterFileEdit" | "subagentStart" | "preCompact" => {
            obs(make_obs, Working, None, format!("hook: {event}"))
        }
        "afterAgentThought" => obs(make_obs, Working, None, "hook: afterAgentThought".into()),
        "postToolUseFailure" => {
            if payload.get("is_interrupt").and_then(Value::as_bool) == Some(true) {
                obs(make_obs, ReadyForReview, None, "hook: postToolUseFailure interrupted".into())
            } else {
                obs(make_obs, Working, None, "hook: postToolUseFailure".into())
            }
        }
        "afterAgentResponse" | "sessionEnd" | "stop" => obs(make_obs, ReadyForReview, None, format!("hook: {event}")),
        _ => None,
    };
    HookLine { status, ..Default::default() }
}

fn primary_argument(tool: &str, input: Option<&Map<String, Value>>) -> Option<String> {
    let input = input?;
    match tool.to_lowercase().as_str() {
        "bash" | "shell" | "exec" | "local_shell" => str_field(input, "command").map(str::to_string),
        "edit" | "write" | "multiedit" | "notebookedit" => {
            str_field(input, "file_path").or_else(|| str_field(input, "path")).map(str::to_string)
        }
        "webfetch" => str_field(input, "url").map(str::to_string),
        _ => None,
    }
}

fn payload_summary(obj: &Map<String, Value>, agent: AgentKind, max_len: usize) -> Option<String> {
    let raw = match agent {
        AgentKind::ClaudeCode => {
            if let Some(kind) = str_field(obj, "notification_type") {
                Some(str_field(obj, "message").map(|m| format!("{kind}: {m}")).unwrap_or_else(|| kind.into()))
            } else if let Some(details) = str_field(obj, "error_details") {
                Some(str_field(obj, "error").map(|t| format!("{t}: {details}")).unwrap_or_else(|| details.into()))
            } else {
                obj_field(obj, "tool_input").filter(|m| !m.is_empty()).map(compact_json)
            }
        }
        AgentKind::Antigravity => obj_field(obj, "payload").and_then(|p| {
            if let Some(idle) = p.get("fullyIdle").and_then(Value::as_bool) {
                let err = str_field(p, "error").filter(|s| !s.is_empty());
                Some(format!("fullyIdle={idle}{}", err.map(|e| format!(", error={e}")).unwrap_or_default()))
            } else if let Some(tc) = obj_field(p, "toolCall") {
                let name = str_field(tc, "name");
                if let Some(args) = obj_field(tc, "args").filter(|m| !m.is_empty()) {
                    let s = compact_json(args);
                    Some(name.map(|n| format!("{n}({s})")).unwrap_or(s))
                } else {
                    name.map(str::to_string)
                }
            } else {
                None
            }
        }),
        AgentKind::CodexCli => {
            if let Some(ti) = obj_field(obj, "tool_input").filter(|m| !m.is_empty()) {
                Some(compact_json(ti))
            } else {
                str_field(obj, "last_assistant_message").filter(|s| !s.is_empty()).map(|m| format!("last_message: {m}"))
            }
        }
        AgentKind::OpenCode => {
            if let Some(msg) = str_field(obj, "message") {
                Some(format!("error: {msg}"))
            } else if let Some(perm) = str_field(obj, "permission") {
                let pats = obj.get("patterns").and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>());
                // Match Swift: only when `patterns` is `[String]` (all elements strings).
                let all_strings = obj.get("patterns").and_then(Value::as_array)
                    .is_some_and(|a| a.iter().all(Value::is_string));
                if all_strings {
                    Some(format!("{perm}: {}", pats.unwrap_or_default().join(", ")))
                } else {
                    Some(perm.into())
                }
            } else {
                str_field(obj, "tool").map(|t| format!("tool={t}"))
            }
        }
        AgentKind::Pi => None,
        AgentKind::CursorAgent => {
            let p = obj_field(obj, "payload").or_else(|| obj_field(obj, "request")).unwrap_or(obj);
            if let Some(ti) = obj_field(p, "tool_input").filter(|m| !m.is_empty()) {
                Some(compact_json(ti))
            } else if let Some(cmd) = str_field(p, "command").filter(|s| !s.is_empty()) {
                Some(format!("command={cmd}"))
            } else if let Some(t) = str_field(p, "tool_name") {
                Some(format!("tool={t}"))
            } else if let Some(s) = str_field(p, "status").filter(|s| !s.is_empty()) {
                Some(format!("status={s}"))
            } else {
                str_field(p, "text").filter(|s| !s.is_empty()).map(|t| format!("text={t}"))
            }
        }
    }?;
    if raw.is_empty() {
        return None;
    }
    let count = raw.graphemes(true).count();
    if count <= max_len {
        Some(raw)
    } else {
        Some(format!("{}…", raw.graphemes(true).take(max_len).collect::<String>()))
    }
}

fn compact_json(map: &Map<String, Value>) -> String {
    let mut entries: Vec<(&String, &Value)> = map.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    entries.into_iter().map(|(k, v)| {
        let rendered = match v {
            Value::String(s) => s.clone(),
            Value::Bool(b) => if *b { "true" } else { "false" }.into(),
            Value::Number(n) => n.to_string(),
            Value::Null => "null".into(),
            Value::Array(a) => format!("[{} items]", a.len()),
            Value::Object(o) => format!("{{{} keys}}", o.len()),
        };
        format!("{k}={rendered}")
    }).collect::<Vec<_>>().join(", ")
}

pub fn file_identity_of(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).ok().map(|m| m.ino())
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// Stateful incremental reader for one hook JSONL file.
pub struct HookTailerState {
    path: PathBuf,
    agent: AgentKind,
    read_offset: u64,
    file_identity: Option<u64>,
    pending: Vec<u8>,
}

impl HookTailerState {
    pub fn new(path: PathBuf, agent: AgentKind, start: HookTailStart) -> Self {
        Self { path, agent, read_offset: start.offset, file_identity: start.file_identity, pending: Vec::new() }
    }

    pub fn poll_once(&mut self) -> Vec<HookLine> {
        self.poll_lines()
            .iter()
            .map(|line| parse_hook_line_ref(line, self.agent))
            .filter(|parsed| parsed.status.is_some() || parsed.permission.is_some() || parsed.identity.is_some())
            .collect()
    }

    /// The complete lines appended since the last call; a partial last line waits.
    pub fn poll_lines(&mut self) -> Vec<String> {
        let Ok(mut file) = File::open(&self.path) else {
            return Vec::new();
        };
        let Ok(meta) = file.metadata() else {
            return Vec::new();
        };
        #[cfg(unix)]
        let current_identity = {
            use std::os::unix::fs::MetadataExt;
            Some(meta.ino())
        };
        #[cfg(not(unix))]
        let current_identity = None;
        let end_offset = meta.len();
        if self.file_identity != current_identity || end_offset < self.read_offset {
            self.file_identity = current_identity;
            self.read_offset = 0;
            self.pending.clear();
        }
        if end_offset <= self.read_offset || file.seek(SeekFrom::Start(self.read_offset)).is_err() {
            return Vec::new();
        }
        let mut chunk = Vec::new();
        if file.read_to_end(&mut chunk).is_err() || chunk.is_empty() {
            return Vec::new();
        }
        self.read_offset += chunk.len() as u64;
        self.pending.extend_from_slice(&chunk);

        let mut out = Vec::new();
        while let Some(pos) = self.pending.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = self.pending.drain(..=pos).collect();
            let raw = &line_bytes[..line_bytes.len() - 1];
            if raw.is_empty() {
                continue;
            }
            if let Ok(text) = std::str::from_utf8(raw) {
                out.push(text.to_string());
            }
        }
        out
    }
}

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct CoreHookTailer {
    stop_signal: Arc<(Mutex<bool>, Condvar)>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl CoreHookTailer {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn start(
        file_path: String,
        agent: AgentKind,
        start: HookTailStart,
        poll_interval_ms: u64,
        sink: Arc<dyn HookEventSink>,
    ) -> Arc<Self> {
        let stop_signal = Arc::new((Mutex::new(false), Condvar::new()));
        let signal = stop_signal.clone();
        let interval = Duration::from_millis(poll_interval_ms.max(10));
        let worker = std::thread::Builder::new()
            .name("flotilla-hook-tailer".into())
            .spawn(move || {
                let mut state = HookTailerState::new(PathBuf::from(file_path), agent, start);
                loop {
                    for line in state.poll_once() {
                        sink.on_line(line);
                    }
                    let (lock, cvar) = &*signal;
                    let mut stopped = lock.lock().unwrap();
                    if *stopped {
                        break;
                    }
                    let (guard, _) = cvar.wait_timeout(stopped, interval).unwrap();
                    stopped = guard;
                    if *stopped {
                        break;
                    }
                }
            })
            .expect("spawn hook tailer");
        Arc::new(Self { stop_signal, worker: Mutex::new(Some(worker)) })
    }

    pub fn stop(&self) {
        let (lock, cvar) = &*self.stop_signal;
        *lock.lock().unwrap() = true;
        cvar.notify_all();
        if let Some(worker) = self.worker.lock().unwrap().take() {
            if worker.thread().id() != std::thread::current().id() {
                let _ = worker.join();
            }
        }
    }
}

impl Drop for CoreHookTailer {
    fn drop(&mut self) {
        self.stop();
    }
}
