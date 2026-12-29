//! Records written by Flotilla's Pi extension (`assets/flotilla-pi.ts`), and the
//! few Pi screens that matter before the extension is running.

use super::events::{HookLine, HookSessionIdentity, HookStatusObservation};
use super::screen::{tail_of, ScreenObservation};
use crate::domain::{AgentKind, SessionStatus, SessionWaitingReason};
use serde::Deserialize;
use serde_json::{Map, Value};

pub const PI_RECORD_VERSION: u32 = 1;

/// Pi went idle without finishing a turn: just started, a dialog closed, or the
/// user cancelled. The session is ready, but nothing finished worth announcing.
pub const PI_IDLE_CAUSE: &str = "hook: pi idle";

/// One line of the event file. `launch` names the process that wrote it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PiRecord {
    pub flotilla_pi: u32,
    pub launch: String,
    pub event: String,
    pub session: Option<String>,
    pub file: Option<String>,
    pub cwd: Option<String>,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub idle: Option<bool>,
    pub tool: Option<String>,
    pub kind: Option<String>,
    pub outcome: Option<String>,
    /// On Flotilla's own `launch` record: a goal is waiting to be sent.
    pub goal: bool,
}

impl PiRecord {
    pub fn parse(line: &str) -> Option<Self> {
        serde_json::from_str::<Self>(line).ok().filter(|r| r.flotilla_pi == PI_RECORD_VERSION)
    }

    pub fn status(&self) -> Option<HookStatusObservation> {
        use SessionStatus::*;
        let observation = |status, waiting_reason, cause: String| {
            Some(HookStatusObservation { status, waiting_reason, cause })
        };
        let resting = |busy_cause: &str| match self.idle {
            Some(true) => observation(ReadyForReview, None, format!("{PI_IDLE_CAUSE} ({})", self.event)),
            _ => observation(Working, None, format!("hook: {busy_cause}")),
        };
        match self.event.as_str() {
            "agent_start" | "compact_start" => observation(Working, None, format!("hook: {}", self.event)),
            "tool_start" | "tool_end" => observation(
                Working,
                None,
                format!("hook: {} tool={}", self.event, self.tool.as_deref().unwrap_or("unknown")),
            ),
            "ui_prompt_start" => observation(
                WaitingForInput,
                Some(SessionWaitingReason::Question),
                format!("hook: ui_prompt_start {}", self.kind.as_deref().unwrap_or("unknown")),
            ),
            "ready" | "ui_prompt_end" | "compact_end" => resting(&self.event),
            "agent_settled" => match self.outcome.as_deref() {
                Some("completed") => observation(ReadyForReview, None, "hook: agent_settled completed".into()),
                // A failed run (no login, rate limit, …) needs the user; it is not a finished one.
                Some("error") => observation(WaitingForInput, None, "hook: agent_settled error".into()),
                _ => observation(ReadyForReview, None, format!("{PI_IDLE_CAUSE} (agent_settled aborted)")),
            },
            _ => None,
        }
    }
}

pub(super) fn parse_pi(obj: &Map<String, Value>) -> HookLine {
    let Some(record) = serde_json::from_value::<PiRecord>(Value::Object(obj.clone()))
        .ok()
        .filter(|r| r.flotilla_pi == PI_RECORD_VERSION)
    else {
        return HookLine::default();
    };
    let identity = record.session.clone().filter(|id| record.event == "session_start" && !id.is_empty());
    HookLine {
        status: record.status(),
        permission: None,
        identity: identity.map(|native_session_id| HookSessionIdentity {
            agent: AgentKind::Pi,
            native_session_id,
            source: None,
        }),
    }
}

/// Pi asks about project trust before it loads any extension, so only the
/// screen can show it.
pub fn is_pi_trust_dialog(screen: &str) -> bool {
    let tail = tail_of(screen, 24);
    tail.contains("Trust project folder?") && tail.contains("enter select")
}

pub(super) fn observe_pi_screen(screen: &str) -> Option<ScreenObservation> {
    if is_pi_trust_dialog(screen) {
        return Some(ScreenObservation::new(
            SessionStatus::WaitingForInput,
            Some(SessionWaitingReason::Permission),
            "screen: Pi \"Trust project folder?\"".into(),
        ));
    }
    let tail = tail_of(screen, 8);
    if tail.lines().any(|l| l.starts_with("── ") && l.contains(" Working ─")) {
        return Some(ScreenObservation::new(SessionStatus::Working, None, "screen: Pi working rule".into()));
    }
    // The empty composer: two bare rules above the footer, with no dialog between them.
    let rules = tail.lines().filter(|l| l.chars().count() >= 20 && l.chars().all(|c| c == '─')).count();
    (rules >= 2 && !tail.contains("enter select"))
        .then(|| ScreenObservation::new(SessionStatus::ReadyForReview, None, "screen: Pi composer".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(line: &str) -> Option<(SessionStatus, String)> {
        PiRecord::parse(line).and_then(|r| r.status()).map(|s| (s.status, s.cause))
    }

    #[test]
    fn only_a_completed_run_counts_as_finished() {
        let settled = |outcome: &str| {
            status(&format!(r#"{{"flotilla_pi":1,"launch":"l","event":"agent_settled","outcome":"{outcome}"}}"#)).unwrap()
        };
        assert_eq!(settled("completed").0, SessionStatus::ReadyForReview);
        assert!(!settled("completed").1.starts_with(PI_IDLE_CAUSE));
        assert_eq!(settled("aborted").0, SessionStatus::ReadyForReview);
        assert!(settled("aborted").1.starts_with(PI_IDLE_CAUSE));
        assert_eq!(settled("error").0, SessionStatus::WaitingForInput);
    }

    #[test]
    fn a_dialog_returns_to_what_pi_was_doing() {
        let end = |idle: bool| {
            status(&format!(r#"{{"flotilla_pi":1,"launch":"l","event":"ui_prompt_end","idle":{idle}}}"#)).unwrap().0
        };
        assert_eq!(end(false), SessionStatus::Working);
        assert_eq!(end(true), SessionStatus::ReadyForReview);
    }

    #[test]
    fn malformed_and_foreign_versions_are_ignored() {
        for line in ["", "{", "[]", r#"{"event":"agent_start"}"#, r#"{"flotilla_pi":2,"launch":"l","event":"agent_start"}"#, r#"{"flotilla_pi":1,"launch":7}"#] {
            assert!(PiRecord::parse(line).is_none(), "{line}");
        }
    }
}
