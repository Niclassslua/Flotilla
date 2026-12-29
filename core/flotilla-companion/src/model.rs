//! The wire types of `Packages/CompanionKit/Sources/CompanionKit/Models`.
//!
//! Swift encodes an enum case as `{"case": {"label": value}}`, with `_0`, `_1`
//! for unlabeled values — which is what serde's struct variants produce.

use flotilla_core::domain::{AgentEffort, AgentKind, SessionMode, SessionStatus, SessionWaitingReason};
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use serde_json::{Value, json};

pub const AGENT_EFFORTS: [(AgentEffort, &str); 8] = [
    (AgentEffort::Off, "off"),
    (AgentEffort::Minimal, "minimal"),
    (AgentEffort::Low, "low"),
    (AgentEffort::Medium, "medium"),
    (AgentEffort::High, "high"),
    (AgentEffort::Xhigh, "xhigh"),
    (AgentEffort::Max, "max"),
    (AgentEffort::Ultra, "ultra"),
];

pub fn effort_name(effort: AgentEffort) -> &'static str {
    AGENT_EFFORTS[effort.rank() as usize].1
}

pub fn status_name(status: SessionStatus) -> &'static str {
    match status {
        SessionStatus::Working => "working",
        SessionStatus::WaitingForInput => "waitingForInput",
        SessionStatus::ReadyForReview => "readyForReview",
        SessionStatus::Crashed => "crashed",
    }
}

pub fn reason_name(reason: SessionWaitingReason) -> &'static str {
    match reason {
        SessionWaitingReason::Permission => "permission",
        SessionWaitingReason::Question => "question",
        SessionWaitingReason::PlanApproval => "planApproval",
        SessionWaitingReason::Ci => "ci",
    }
}

fn agent<'de, D: Deserializer<'de>>(deserializer: D) -> Result<AgentKind, D::Error> {
    let name = String::deserialize(deserializer)?;
    AgentKind::ALL.into_iter().find(|a| a.case_name() == name).ok_or_else(|| D::Error::custom("unknown agent"))
}

fn effort<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<AgentEffort>, D::Error> {
    Option::<String>::deserialize(deserializer)?
        .map(|name| {
            AGENT_EFFORTS.iter().find(|e| e.1 == name).map(|e| e.0).ok_or_else(|| D::Error::custom("unknown effort"))
        })
        .transpose()
}

fn mode<'de, D: Deserializer<'de>>(deserializer: D) -> Result<SessionMode, D::Error> {
    match String::deserialize(deserializer)?.as_str() {
        "act" => Ok(SessionMode::Act),
        "plan" => Ok(SessionMode::Plan),
        _ => Err(D::Error::custom("unknown mode")),
    }
}

/// Drops absent optionals, which Swift omits instead of writing `null`.
pub fn object(mut value: Value) -> Value {
    if let Value::Object(map) = &mut value {
        map.retain(|_, value| !value.is_null());
    }
    value
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string().to_uppercase()
}

// MARK: - Phone → host

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClientMessage {
    Request {
        id: u64,
        #[serde(rename = "_1")]
        request: Request,
    },
    Subscribe {
        #[serde(rename = "sessionID")]
        session: String,
    },
    ResyncTranscript {
        #[serde(rename = "sessionID")]
        session: String,
    },
    ResyncFleet {},
    Unsubscribe {},
    SpeechCapabilities {},
    SpeechStart {
        #[serde(rename = "_0")]
        start: SpeechStart,
    },
    SpeechAudio {
        #[serde(rename = "requestID")]
        request: String,
        sequence: i64,
        #[serde(with = "crate::data")]
        pcm: Vec<u8>,
    },
    SpeechFinish {
        #[serde(rename = "requestID")]
        request: String,
    },
    SpeechCancel {
        #[serde(rename = "requestID")]
        request: String,
    },
    Ping {},
    Revoke {},
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechStart {
    #[serde(rename = "requestID")]
    pub request: String,
    pub mode: String,
    pub language_hints: Vec<String>,
    pub verbatim_terms: Vec<String>,
    /// `[{spoken, written}]`, passed through to Handy unchanged.
    pub spoken_corrections: Vec<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Request {
    SendPrompt {
        #[serde(rename = "sessionID")]
        session: String,
        text: String,
    },
    Stop {
        #[serde(rename = "sessionID")]
        session: String,
    },
    Answer {
        #[serde(rename = "sessionID")]
        session: String,
        #[serde(rename = "interactionID")]
        interaction: String,
        answer: Answer,
    },
    CreateSession {
        #[serde(rename = "_0")]
        request: NewSession,
    },
    Handoff {
        #[serde(rename = "sessionID")]
        session: String,
        #[serde(rename = "_1")]
        handoff: Handoff,
    },
    Restart {
        #[serde(rename = "sessionID")]
        session: String,
    },
    #[serde(rename_all = "camelCase")]
    Delete {
        #[serde(rename = "sessionID")]
        session: String,
        remove_worktree: bool,
    },
    #[serde(rename_all = "camelCase")]
    Diff {
        #[serde(rename = "sessionID")]
        session: String,
        commit_hash: Option<String>,
    },
    Commits {
        #[serde(rename = "sessionID")]
        session: String,
    },
    File {
        #[serde(rename = "sessionID")]
        session: String,
        path: String,
    },
    #[serde(rename_all = "camelCase")]
    FilePage {
        #[serde(rename = "sessionID")]
        session: String,
        path: String,
        offset: i64,
        max_bytes: i64,
    },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewSession {
    pub goal: String,
    #[serde(rename = "projectID")]
    pub project: Option<String>,
    #[serde(deserialize_with = "agent")]
    pub agent: AgentKind,
    pub model: String,
    #[serde(default, deserialize_with = "effort")]
    pub effort: Option<AgentEffort>,
    #[serde(deserialize_with = "mode")]
    pub initial_mode: SessionMode,
    pub create_worktree: bool,
}

#[derive(Debug, Deserialize)]
pub struct Handoff {
    #[serde(deserialize_with = "agent")]
    pub agent: AgentKind,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Answer {
    Allow {},
    Deny {},
    AlwaysAllow {},
    AllowWithNote {
        #[serde(rename = "_0")]
        note: String,
    },
    DenyWithNote {
        #[serde(rename = "_0")]
        note: String,
    },
    DenyAndStop {},
    QuestionAnswers {
        #[serde(rename = "_0")]
        answers: Vec<QuestionAnswer>,
    },
    ApprovePlan {
        #[serde(rename = "_0")]
        mode: Option<PlanMode>,
    },
    RevisePlan {
        #[serde(rename = "_0")]
        note: String,
    },
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct QuestionAnswer {
    #[serde(rename = "stepID")]
    pub step: String,
    pub selected: Vec<String>,
    pub other: Option<String>,
}

impl QuestionAnswer {
    /// Everything chosen or written in, without blank write-ins.
    pub fn values(&self) -> Vec<String> {
        let other = self.other.as_deref().map(str::trim).filter(|text| !text.is_empty());
        self.selected.iter().cloned().chain(other.map(String::from)).collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlanMode {
    AutoAccept {},
    AskForEdits {},
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Accepted,
    AlreadyAnswered,
}

impl Outcome {
    pub fn to_json(self) -> Value {
        match self {
            Self::Accepted => json!({"accepted": {}}),
            Self::AlreadyAnswered => json!({"alreadyAnswered": {}}),
        }
    }
}

// MARK: - Cards

/// Something a session is blocked on (`PendingInteraction`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub id: String,
    pub kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subagent: Option<String>,
    pub raised_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay_unavailable: Option<bool>,
}

impl Card {
    pub fn new(kind: Kind, subagent: Option<String>) -> Self {
        Self { id: new_id(), kind, subagent, raised_at: crate::now_ms(), relay_unavailable: None }
    }

    /// The one-line summary a fleet row shows.
    pub fn attention_summary(&self) -> String {
        match &self.kind {
            Kind::Permission { request } => format!("Allow {}?", request.summary),
            Kind::Question { steps } => steps.first().map_or("Question".into(), |step| step.prompt.clone()),
            Kind::Plan { plan } => plan.title.clone(),
            Kind::NeedsTerminal { dialog_title } => format!("Needs your computer · {dialog_title}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Permission {
        #[serde(rename = "_0")]
        request: Permission,
    },
    Question {
        #[serde(rename = "_0")]
        steps: Vec<Step>,
    },
    Plan {
        #[serde(rename = "_0")]
        plan: Plan,
    },
    #[serde(rename_all = "camelCase")]
    NeedsTerminal { dialog_title: String },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Permission {
    pub tool: String,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allows_always_allow: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allows_deny_and_stop: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub id: String,
    pub header: String,
    pub prompt: String,
    pub options: Vec<Choice>,
    pub allows_multiple: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allows_free_text: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Choice {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Plan {
    pub title: String,
    pub markdown: String,
}

pub fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

pub fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// Provider option lists: plain strings, or objects with a label.
pub fn choices(value: &Value) -> Vec<Choice> {
    list(value)
        .iter()
        .map(|option| Choice {
            label: option.as_str().or(option["label"].as_str()).or(option["text"].as_str()).unwrap_or_default().into(),
            description: option["description"].as_str().map(Into::into),
        })
        .collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// `tests/fixtures/companionkit.txt` was printed by CompanionKit's encoder.
    pub fn golden(kind: &str) -> Vec<Value> {
        include_str!("../tests/fixtures/companionkit.txt")
            .lines()
            .filter_map(|line| line.split_once(' '))
            .filter(|(name, _)| *name == kind)
            .map(|(_, json)| serde_json::from_str(json).unwrap())
            .collect()
    }

    #[test]
    fn every_message_the_phone_sends_decodes() {
        let messages = golden("client");
        assert_eq!(messages.len(), 32);
        for message in messages {
            serde_json::from_value::<ClientMessage>(message.clone()).unwrap_or_else(|e| panic!("{e}: {message}"));
        }
    }

    #[test]
    fn cards_encode_like_the_mac() {
        let kinds = [
            Kind::Question {
                steps: vec![Step {
                    id: "q0".into(),
                    header: "h".into(),
                    prompt: "p".into(),
                    options: vec![Choice { label: "l".into(), description: Some("d".into()) }],
                    allows_multiple: true,
                    allows_free_text: Some(false),
                }],
            },
            Kind::Plan { plan: Plan { title: "t".into(), markdown: "m".into() } },
            Kind::NeedsTerminal { dialog_title: "x".into() },
        ];
        for (kind, golden) in kinds.iter().zip(golden("kind")) {
            assert_eq!(serde_json::to_value(kind).unwrap(), golden);
        }
        let card = Card {
            id: "ABCDEF12-0000-4000-8000-00000000000F".into(),
            kind: Kind::Permission {
                request: Permission {
                    tool: "Bash".into(),
                    summary: "ls".into(),
                    detail: Some("x".into()),
                    allows_always_allow: Some(false),
                    ..Default::default()
                },
            },
            subagent: Some("S".into()),
            raised_at: 1767000000500,
            relay_unavailable: Some(true),
        };
        assert_eq!(serde_json::to_value(card).unwrap(), golden("fleet")[0]["fleet"]["_0"]["pending"][1][0]);
    }
}
