//! Status read off the screen an agent draws. Twin of HooksKit's
//! `TerminalScreenHeuristic` and `CursorDialog`;
//! see their doc comments for why each marker exists.

use crate::domain::{AgentKind, SessionStatus, SessionWaitingReason};

/// Twin of `SessionStatusObservation` (screen-produced fields only).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ScreenObservation {
    pub status: SessionStatus,
    pub waiting_reason: Option<SessionWaitingReason>,
    pub cause: String,
    pub suggests_agent_exit: bool,
    pub ends_turn: bool,
}

impl ScreenObservation {
    fn new(status: SessionStatus, reason: Option<SessionWaitingReason>, cause: String) -> Self {
        let waiting_reason = if status == SessionStatus::WaitingForInput { reason } else { None };
        Self { status, waiting_reason, cause, suggests_agent_exit: false, ends_turn: false }
    }
    fn exit(mut self) -> Self {
        self.suggests_agent_exit = true;
        self
    }
    fn ends_turn(mut self, ends: bool) -> Self {
        self.ends_turn = ends;
        self
    }
}

const INSPECTED_TAIL_LINES: usize = 8;
const INSPECTED_INTERACTIVE_TAIL_LINES: usize = 24;

const WORKING_MARKERS: &[&str] = &[
    "esc to interrupt", "escape to interrupt", "esc to cancel", "escape to cancel",
    "ctrl+c to interrupt", "ctrl-c to interrupt", "ctrl+c to stop",
];
const PERMISSION_MARKERS: &[&str] = &[
    "do you want to", "do you trust", "yes, i trust this folder", "permission required",
    "permission requested", "requires permission", "(y/n)", "[y/n]", "yes/no", "allow this", "approve?",
];
const PLAN_APPROVAL_MARKERS: &[&str] = &[
    "approval for the plan", "approve the plan", "approve this plan", "plan is ready",
    "plan ready for approval", "proposed plan", "<proposed_plan>",
];
const QUESTION_MARKERS: &[&str] = &[
    " unanswered)", "waiting for your answer", "answer the question", "provide your answer", "question for you",
];
const INTERRUPT_MARKERS: &[&str] = &[
    "interrupted · what should claude do instead?",
    "interrupted · what should antigravity cli do instead?",
];
const DEAD_PANE_BANNER_PREFIX: &str = "[agent exited";
const FINISHED_MARKERS: &[&str] = &["agent exited", "pane is dead", "process finished"];
const READY_MARKERS: &[&str] = &["❯", "> ", "› "];

/// Twin of `TerminalScreenHeuristic.observation(forScreen:)`. `None` means the
/// screen carries no status signal.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn observe_screen(screen: String, agent: Option<AgentKind>) -> Option<ScreenObservation> {
    use SessionStatus::*;
    use SessionWaitingReason::*;
    let tail = tail(&screen, INSPECTED_TAIL_LINES);
    let lowered = tail.to_lowercase();

    if tail_of(&screen, 1).to_lowercase().starts_with(DEAD_PANE_BANNER_PREFIX) {
        return Some(ScreenObservation::new(ReadyForReview, None, "screen: tmux dead-pane banner".into()).exit());
    }

    if agent == Some(AgentKind::CursorAgent) {
        if let Some(dialog) = parse_cursor_dialog(screen.clone()) {
            return match dialog {
                CursorDialog::Approval { question, .. } => Some(ScreenObservation::new(
                    WaitingForInput,
                    Some(Permission),
                    format!("screen: Cursor approval {}", quoted(&question)),
                )),
                CursorDialog::Plan { .. } => Some(ScreenObservation::new(
                    WaitingForInput,
                    Some(PlanApproval),
                    "screen: Cursor \"Ready to build?\"".into(),
                )),
                CursorDialog::Typing => None,
            };
        }
    }

    let interactive_tail = tail_of(&screen, INSPECTED_INTERACTIVE_TAIL_LINES);
    if interactive_tail.to_lowercase().contains("requesting permission for:") && shows_choice_list(&interactive_tail) {
        return Some(ScreenObservation::new(
            WaitingForInput,
            Some(Permission),
            "screen: Antigravity permission heading with live choice list".into(),
        ));
    }

    let first = |markers: &[&'static str]| markers.iter().copied().find(|m| lowered.contains(m));
    if let Some(m) = first(PLAN_APPROVAL_MARKERS) {
        return Some(ScreenObservation::new(WaitingForInput, Some(PlanApproval), format!("screen: plan-approval marker {}", quoted(m))));
    }
    if let Some(m) = first(PERMISSION_MARKERS) {
        return Some(ScreenObservation::new(WaitingForInput, Some(Permission), format!("screen: permission marker {}", quoted(m))));
    }
    if let Some(m) = first(QUESTION_MARKERS) {
        return Some(ScreenObservation::new(WaitingForInput, Some(Question), format!("screen: question marker {}", quoted(m))));
    }
    if shows_choice_list(&tail) {
        return Some(ScreenObservation::new(
            WaitingForInput,
            Some(Question),
            "screen: numbered choice list with a selection caret".into(),
        ));
    }
    // The Swift original next consults `SessionStatusHeuristic`, but each of its
    // patterns is also a PERMISSION_MARKER checked above, so that branch is unreachable.
    if let Some(m) = first(INTERRUPT_MARKERS) {
        return Some(ScreenObservation::new(ReadyForReview, None, format!("screen: interrupt marker {}", quoted(m))).ends_turn(true));
    }
    if let Some(m) = first(FINISHED_MARKERS) {
        return Some(ScreenObservation::new(ReadyForReview, None, format!("screen: finished marker {}", quoted(m))).exit());
    }
    if let Some(m) = first(WORKING_MARKERS) {
        return Some(ScreenObservation::new(Working, None, format!("screen: working marker {}", quoted(m))));
    }
    if shows_claude_thinking_spinner(&tail) {
        return Some(ScreenObservation::new(
            Working,
            None,
            "screen: working marker \"thought for\" (Claude thinking spinner)".into(),
        ));
    }
    if has_composer_with_transcript(&interactive_tail) {
        return Some(
            ScreenObservation::new(ReadyForReview, None, "screen: composer prompt above a non-empty transcript".into())
                .ends_turn(agent == Some(AgentKind::CursorAgent)),
        );
    }
    None
}

fn quoted(marker: &str) -> String {
    format!("\"{marker}\"")
}

/// Swift's `CharacterSet.whitespaces`: tab plus Unicode space separators (Zs).
fn is_swift_whitespace(c: char) -> bool {
    matches!(c, '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}')
}

fn trim_ws(s: &str) -> &str {
    s.trim_matches(is_swift_whitespace)
}

/// The bottom `max` non-empty (trimmed) lines.
fn tail_of(screen: &str, max: usize) -> String {
    let lines: Vec<&str> = screen.split('\n').map(trim_ws).filter(|l| !l.is_empty()).collect();
    lines[lines.len().saturating_sub(max)..].join("\n")
}

fn tail(screen: &str, max: usize) -> String {
    tail_of(screen, max)
}

fn shows_claude_thinking_spinner(tail: &str) -> bool {
    tail.split('\n').filter(|l| !l.is_empty()).any(|line| {
        let lowered = line.to_lowercase();
        lowered.contains("thought for") && (line.contains('✻') || line.contains('…') || lowered.contains("..."))
    })
}

fn has_composer_with_transcript(tail: &str) -> bool {
    let lines: Vec<&str> = tail.split('\n').filter(|l| !l.is_empty()).map(trim_ws).collect();
    if lines.len() < 2 {
        return false;
    }
    match lines.iter().rposition(|l| is_composer_line(l)) {
        Some(index) if index > 0 => lines[..index].iter().any(|l| is_transcript_line(l)),
        _ => false,
    }
}

fn is_composer_line(line: &str) -> bool {
    let mut content = trim_ws(line);
    while let Some(rest) = content.strip_prefix(['│', '┃', '║']) {
        content = trim_ws(rest);
    }
    READY_MARKERS.iter().any(|m| content.starts_with(m))
}

fn is_transcript_line(line: &str) -> bool {
    trim_ws(line).chars().any(|c| !"─━═-╭╮╰╯┌┐└┘│┃║ ".contains(c))
}

fn shows_choice_list(tail: &str) -> bool {
    let mut options = 0;
    let mut selected = false;
    for line in tail.split('\n').filter(|l| !l.is_empty()) {
        if let Some(is_selected) = numbered_option_is_selected(line) {
            options += 1;
            selected |= is_selected;
        }
    }
    options >= 2 && selected
}

/// `❯ 1. Yes` / `2. No` / `> 1)`: `Some(selected)` for a numbered option.
fn numbered_option_is_selected(line: &str) -> Option<bool> {
    let mut rest = line.trim_start_matches(' ');
    let mut selected = false;
    if let Some(after) = rest.strip_prefix(['❯', '>', '›']) {
        selected = true;
        rest = after.trim_start_matches(' ');
    }
    let digits = rest.chars().take_while(|c| c.is_numeric()).map(char::len_utf8).sum::<usize>();
    if digits == 0 {
        return None;
    }
    let rest = rest[digits..].strip_prefix(['.', ')'])?.trim_start_matches(' ');
    if rest.is_empty() { None } else { Some(selected) }
}

/// Twin of HooksKit's `CursorDialog`: what Cursor Agent's TUI is waiting on.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum CursorDialog {
    Approval { question: String, subject: String, can_always_allow: bool },
    Plan { path: Option<String> },
    Typing,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_cursor_dialog(screen: String) -> Option<CursorDialog> {
    let all: Vec<&str> = screen.split('\n').collect();
    let lines: Vec<&str> = all[all.len().saturating_sub(60)..]
        .iter()
        .map(|l| l.trim_matches(['│', '┃', ' ']))
        .collect();
    if lines.iter().any(|l| {
        l.starts_with("→ Tell the agent what to do instead") || l.starts_with("→ Describe how to revise the plan")
    }) {
        return Some(CursorDialog::Typing);
    }
    if let Some(ask) = lines.iter().rposition(|l| *l == "Ready to build?") {
        if lines[ask..].iter().any(|l| l.ends_with("(b)")) {
            return Some(CursorDialog::Plan { path: cursor_plan_path(&lines[..ask]) });
        }
    }
    let yes = lines.iter().rposition(|l| l.ends_with("(y)"))?;
    if !lines[yes..].iter().any(|l| l.ends_with("(esc or n)")) {
        return None;
    }
    let question = lines[..yes].iter().rposition(|l| l.ends_with('?'))?;
    let top = lines[..question].iter().rposition(|l| l.starts_with("──"));
    let start = match top {
        Some(top) => top + 1,
        None => question, // Swift: `question - 1`, then `top + 1` — an empty subject range.
    };
    let subject = lines[start..question].iter().map(|l| trim_ws(l)).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
    Some(CursorDialog::Approval {
        question: lines[question].to_string(),
        subject,
        can_always_allow: lines[yes..].iter().any(|l| l.ends_with("(tab)")),
    })
}

/// `Saved to Users/…/x.plan.md`, possibly wrapped, printed without its leading slash.
fn cursor_plan_path(lines: &[&str]) -> Option<String> {
    let start = lines.iter().rposition(|l| l.starts_with("Saved to "))?;
    let mut path = lines[start]["Saved to ".len()..].to_string();
    let mut next = start + 1;
    while !path.ends_with(".plan.md") && next < lines.len() && !lines[next].is_empty() {
        path.push_str(lines[next]);
        next += 1;
    }
    if !path.ends_with(".plan.md") {
        return None;
    }
    Some(if path.starts_with('/') { path } else { format!("/{path}") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixtures() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../FlotillaUnitTests/ProviderFixtures")
    }

    fn agent(name: &str) -> AgentKind {
        match name {
            "claudeCode" => AgentKind::ClaudeCode,
            "codexCLI" => AgentKind::CodexCli,
            "openCode" => AgentKind::OpenCode,
            "antigravity" => AgentKind::Antigravity,
            "cursorAgent" => AgentKind::CursorAgent,
            other => panic!("unknown agent {other}"),
        }
    }

    /// Every captured provider screen yields the status its manifest records.
    #[test]
    fn provider_screen_fixtures() {
        let mut checked = 0;
        for dir in std::fs::read_dir(fixtures()).unwrap() {
            let dir = dir.unwrap().path();
            let manifest: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(dir.join("manifest.json")).unwrap()).unwrap();
            let kind = agent(manifest["agent"].as_str().unwrap());
            for fixture in manifest["fixtures"].as_array().unwrap() {
                if fixture["source"] != "screen" {
                    continue;
                }
                let file = fixture["file"].as_str().unwrap();
                let screen = std::fs::read_to_string(dir.join(file)).unwrap();
                let got = observe_screen(screen, Some(kind));
                let expect = &fixture["expect"];
                let want_status = expect.get("status").and_then(|s| s.as_str());
                let got_status = got.as_ref().map(|o| match o.status {
                    SessionStatus::Working => "working",
                    SessionStatus::WaitingForInput => "waitingForInput",
                    SessionStatus::ReadyForReview => "readyForReview",
                    SessionStatus::Crashed => "crashed",
                });
                assert_eq!(got_status, want_status, "{file} ({kind:?}): {got:?}");
                let want_reason = expect.get("reason").and_then(|s| s.as_str());
                let got_reason = got.as_ref().and_then(|o| o.waiting_reason).map(|r| match r {
                    SessionWaitingReason::Permission => "permission",
                    SessionWaitingReason::Question => "question",
                    SessionWaitingReason::PlanApproval => "planApproval",
                });
                assert_eq!(got_reason, want_reason, "{file} ({kind:?})");
                checked += 1;
            }
        }
        assert_eq!(checked, 10, "screen fixture count changed — update this test deliberately");
    }

    #[test]
    fn choice_list_and_composer() {
        assert_eq!(numbered_option_is_selected("❯ 1. Yes"), Some(true));
        assert_eq!(numbered_option_is_selected("  2) No"), Some(false));
        assert_eq!(numbered_option_is_selected("3."), None);
        assert!(has_composer_with_transcript("did the thing\n│ ❯ "));
        assert!(!has_composer_with_transcript("────\n❯ "));
    }
}
