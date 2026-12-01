//! Single status funnel: arbiter, waiting-notification gate, and legality transitions.

use crate::domain::{can_transition, SessionStatus, SessionWaitingReason};
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum CoreObservationSource {
    Hook,
    AppServer,
    Screen,
}

impl CoreObservationSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Hook => "hook",
            Self::AppServer => "Codex app-server",
            Self::Screen => "screen",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreStatusObservation {
    pub status: SessionStatus,
    pub waiting_reason: Option<SessionWaitingReason>,
    pub cause: Option<String>,
    pub suggests_agent_exit: bool,
    pub ends_turn: bool,
}

impl CoreStatusObservation {
    pub fn normalized(mut self) -> Self {
        if self.status != SessionStatus::WaitingForInput {
            self.waiting_reason = None;
        }
        self
    }

    pub fn debug_summary(&self) -> String {
        let mut s = status_raw(self.status).to_string();
        if let Some(r) = self.waiting_reason {
            s.push('/');
            s.push_str(reason_raw(r));
        }
        if let Some(c) = &self.cause {
            s.push_str(" ← ");
            s.push_str(c);
        }
        s
    }
}

pub fn status_raw(s: SessionStatus) -> &'static str {
    match s {
        SessionStatus::Working => "working",
        SessionStatus::WaitingForInput => "waitingForInput",
        SessionStatus::ReadyForReview => "readyForReview",
        SessionStatus::Crashed => "crashed",
    }
}

pub fn reason_raw(r: SessionWaitingReason) -> &'static str {
    match r {
        SessionWaitingReason::Permission => "permission",
        SessionWaitingReason::Question => "question",
        SessionWaitingReason::PlanApproval => "planApproval",
        SessionWaitingReason::Ci => "ci",
    }
}

/// Structured events outrank ambiguous terminal screen scans, preventing transient redraws
/// from decaying working/waiting back into ReadyForReview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusArbiter {
    latest_structured: Option<CoreStatusObservation>,
    session_has_progressed: bool,
    pub last_rejection_cause: Option<String>,
}

impl StatusArbiter {
    pub fn new(session_has_progressed: bool) -> Self {
        Self { latest_structured: None, session_has_progressed, last_rejection_cause: None }
    }

    pub fn accept(&mut self, obs: CoreStatusObservation, source: CoreObservationSource) -> Option<CoreStatusObservation> {
        let obs = obs.normalized();
        self.last_rejection_cause = None;
        if obs.status != SessionStatus::ReadyForReview {
            self.session_has_progressed = true;
        }
        if source != CoreObservationSource::Screen {
            self.latest_structured = Some(obs.clone());
            return Some(obs);
        }
        if obs.status == SessionStatus::ReadyForReview
            && !self.session_has_progressed
            && self.latest_structured.as_ref().map(|s| s.status) != Some(SessionStatus::ReadyForReview)
        {
            self.last_rejection_cause = Some("screen readyForReview held back — session has shown no working or waiting signal yet".into());
            return None;
        }
        if obs.ends_turn {
            self.latest_structured = None;
            return Some(obs);
        }
        if let Some(structured) = &self.latest_structured {
            if matches!(structured.status, SessionStatus::Working | SessionStatus::WaitingForInput)
                && obs.status == SessionStatus::ReadyForReview
            {
                let suffix = structured.waiting_reason.map(|r| format!("/{}", reason_raw(r))).unwrap_or_default();
                self.last_rejection_cause = Some(format!(
                    "screen readyForReview outranked by pending structured status {}{}",
                    status_raw(structured.status),
                    suffix
                ));
                return None;
            }
            if structured.status == SessionStatus::WaitingForInput && obs.status == SessionStatus::WaitingForInput {
                if let Some(sr) = structured.waiting_reason {
                    if obs.waiting_reason != Some(sr) {
                        let got = obs.waiting_reason.map(reason_raw).unwrap_or("none");
                        self.last_rejection_cause = Some(format!(
                            "screen waiting reason {got} disagrees with pending structured reason {}",
                            reason_raw(sr)
                        ));
                        return None;
                    }
                }
            }
        }
        if (obs.status == SessionStatus::Working
            && self.latest_structured.as_ref().map(|s| s.status) != Some(SessionStatus::Working))
            || obs.status == SessionStatus::Crashed
        {
            self.latest_structured = None;
        }
        Some(obs)
    }
}

/// Fires `true` only on the rising edge into `WaitingForInput`.
#[derive(Debug, Clone, Default)]
pub struct WaitingNotificationGate {
    is_currently_waiting: bool,
}

impl WaitingNotificationGate {
    pub fn should_notify(&mut self, status: SessionStatus) -> bool {
        let was_waiting = self.is_currently_waiting;
        self.is_currently_waiting = status == SessionStatus::WaitingForInput;
        self.is_currently_waiting && !was_waiting
    }
}

#[derive(Debug, Clone)]
pub struct SessionStatusTracker {
    pub arbiter: StatusArbiter,
    pub gate: WaitingNotificationGate,
}

impl SessionStatusTracker {
    pub fn new(session_has_progressed: bool) -> Self {
        Self { arbiter: StatusArbiter::new(session_has_progressed), gate: WaitingNotificationGate::default() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreObservationOutcome {
    pub accepted: bool,
    pub rejection_reason: Option<String>,
    pub status_changed: bool,
    pub new_status: Option<SessionStatus>,
    pub new_waiting_reason: Option<SessionWaitingReason>,
    pub should_notify_waiting: bool,
    pub accepted_cause: Option<String>,
}

/// Applies arbiter + waiting gate + transition legality atomically for one observation.
pub fn evaluate_observation(
    tracker: &mut SessionStatusTracker,
    current_status: Option<SessionStatus>,
    current_waiting_reason: Option<SessionWaitingReason>,
    observation: CoreStatusObservation,
    source: CoreObservationSource,
) -> CoreObservationOutcome {
    let Some(accepted) = tracker.arbiter.accept(observation, source) else {
        return CoreObservationOutcome {
            accepted: false,
            rejection_reason: tracker.arbiter.last_rejection_cause.clone().or_else(|| Some("arbiter declined it".into())),
            status_changed: false,
            new_status: None,
            new_waiting_reason: None,
            should_notify_waiting: false,
            accepted_cause: None,
        };
    };

    let should_notify = tracker.gate.should_notify(accepted.status);
    let resolved_reason = if accepted.status == SessionStatus::WaitingForInput {
        accepted.waiting_reason.or(current_waiting_reason)
    } else {
        None
    };

    if current_status == Some(accepted.status) && current_waiting_reason == resolved_reason {
        return CoreObservationOutcome {
            accepted: true, rejection_reason: None, status_changed: false,
            new_status: None, new_waiting_reason: None,
            should_notify_waiting: should_notify, accepted_cause: accepted.cause,
        };
    }

    if current_status != Some(accepted.status) && !can_transition(current_status, accepted.status) {
        return CoreObservationOutcome {
            accepted: true,
            rejection_reason: Some("SessionStatusMachine refused the transition".into()),
            status_changed: false,
            new_status: None,
            new_waiting_reason: None,
            should_notify_waiting: false,
            accepted_cause: accepted.cause,
        };
    }

    CoreObservationOutcome {
        accepted: true,
        rejection_reason: None,
        status_changed: true,
        new_status: Some(accepted.status),
        new_waiting_reason: resolved_reason,
        should_notify_waiting: should_notify,
        accepted_cause: accepted.cause,
    }
}

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct CoreStatusCoordinator {
    trackers: Mutex<HashMap<String, SessionStatusTracker>>,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl CoreStatusCoordinator {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn new() -> Self {
        Self { trackers: Mutex::new(HashMap::new()) }
    }

    pub fn ensure_session(&self, session_id: String, has_progressed: bool) {
        let mut map = self.trackers.lock().unwrap_or_else(|e| e.into_inner());
        map.entry(session_id).or_insert_with(|| SessionStatusTracker::new(has_progressed));
    }

    pub fn reset_session(&self, session_id: String) {
        self.trackers.lock().unwrap_or_else(|e| e.into_inner()).remove(&session_id);
    }

    pub fn observe(
        &self,
        session_id: String,
        current_status: Option<SessionStatus>,
        current_waiting_reason: Option<SessionWaitingReason>,
        observation: CoreStatusObservation,
        source: CoreObservationSource,
    ) -> CoreObservationOutcome {
        let mut map = self.trackers.lock().unwrap_or_else(|e| e.into_inner());
        let tracker = map
            .entry(session_id)
            .or_insert_with(|| SessionStatusTracker::new(current_status.is_some()));
        evaluate_observation(tracker, current_status, current_waiting_reason, observation, source)
    }

    pub fn sync_waiting_gate(&self, session_id: String, status: SessionStatus) -> bool {
        let mut map = self.trackers.lock().unwrap_or_else(|e| e.into_inner());
        let tracker = map
            .entry(session_id)
            .or_insert_with(|| SessionStatusTracker::new(true));
        tracker.gate.should_notify(status)
    }
}

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct CoreArbiterBox(Mutex<StatusArbiter>);

#[cfg_attr(feature = "ffi", uniffi::export)]
impl CoreArbiterBox {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn new(session_has_progressed: bool) -> Self { Self(Mutex::new(StatusArbiter::new(session_has_progressed))) }
    pub fn accept(&self, observation: CoreStatusObservation, source: CoreObservationSource) -> Option<CoreStatusObservation> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).accept(observation, source)
    }
    pub fn last_rejection_cause(&self) -> Option<String> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).last_rejection_cause.clone()
    }
}

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct CoreWaitingGateBox(Mutex<WaitingNotificationGate>);

#[cfg_attr(feature = "ffi", uniffi::export)]
impl CoreWaitingGateBox {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn new() -> Self { Self(Mutex::new(WaitingNotificationGate::default())) }
    pub fn should_notify(&self, status: SessionStatus) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).should_notify(status)
    }
}
