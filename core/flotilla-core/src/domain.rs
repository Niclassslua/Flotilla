//! Domain types and rules shared by every UI. Mirrors `SessionKit`; display
//! strings stay in each UI.

/// Mirrors `SessionKit.SessionStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum SessionStatus {
    Working,
    WaitingForInput,
    ReadyForReview,
    Crashed,
}

/// Mirrors `SessionKit.SessionWaitingReason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum SessionWaitingReason {
    Permission,
    Question,
    PlanApproval,
    Ci,
}

/// Mirrors `SessionKit.AgentKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum AgentKind {
    ClaudeCode,
    CodexCli,
    OpenCode,
    Antigravity,
    CursorAgent,
    Pi,
}

impl AgentKind {
    /// `AgentKind.allCases`, in catalogue order.
    pub const ALL: [AgentKind; 6] = [
        AgentKind::ClaudeCode,
        AgentKind::CodexCli,
        AgentKind::OpenCode,
        AgentKind::Antigravity,
        AgentKind::CursorAgent,
        AgentKind::Pi,
    ];

    /// `SessionKit.AgentKind.displayName`.
    pub fn display_name(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "Claude Code",
            AgentKind::CodexCli => "Codex CLI",
            AgentKind::OpenCode => "OpenCode",
            AgentKind::Antigravity => "Antigravity",
            AgentKind::CursorAgent => "Cursor Agent",
            AgentKind::Pi => "Pi",
        }
    }

    /// The Swift case name, which is what `"\(agent)"` prints.
    pub fn case_name(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "claudeCode",
            AgentKind::CodexCli => "codexCLI",
            AgentKind::OpenCode => "openCode",
            AgentKind::Antigravity => "antigravity",
            AgentKind::CursorAgent => "cursorAgent",
            AgentKind::Pi => "pi",
        }
    }

    /// Whether the CLI accepts a reasoning-effort setting at all, derived from the descriptor.
    pub fn supports_effort_selection(self) -> bool {
        crate::agents::agent_descriptor(self).supports_effort()
    }

    /// Effort is written into the model slug rather than passed as a flag.
    pub fn bakes_effort_into_model_slug(self) -> bool {
        matches!(self, AgentKind::Antigravity | AgentKind::CursorAgent)
    }
}

/// Mirrors `SessionKit.AgentEffort`, ordered cheapest to deepest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum AgentEffort {
    /// Reasoning explicitly switched off, which is not the same as no choice (`None`).
    Off,
    Minimal,
    Low,
    Medium,
    High,
    Xhigh,
    Max,
    Ultra,
}

impl AgentEffort {
    /// Rank along the cheap → deep ramp, stable across agents.
    pub fn rank(self) -> u8 {
        self as u8
    }
}

/// Mirrors `SessionKit.SessionMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum SessionMode {
    Act,
    Plan,
}

/// True when the goal is a bare `/plan` (offered as a quick action).
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn suggests_plan_command(goal: String) -> bool {
    goal.trim() == "/plan"
}

/// The objective after a leading `/plan ` prefix, or `None` without one.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn plan_command_goal(goal: String) -> Option<String> {
    goal.trim().strip_prefix("/plan ").map(str::to_string)
}

/// Mirrors `SettingsKit.OpenCodeSubscription`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum OpenCodeSubscription {
    None,
    Zen,
    Go,
}

impl OpenCodeSubscription {
    pub fn provider_id(self) -> Option<&'static str> {
        match self {
            OpenCodeSubscription::None => None,
            OpenCodeSubscription::Zen => Some("opencode"),
            OpenCodeSubscription::Go => Some("opencode-go"),
        }
    }
}

/// Mirrors `SessionKit.CheckoutMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum CheckoutMode {
    MainCheckout,
    NewWorktree,
}

/// The only place transition legality is decided — the Rust twin of
/// `SessionStatusMachine.canTransition(from:to:)`.
///
/// A session with no status yet accepts any first status. `Crashed` reopens
/// only through `Working` (an explicit restart). Self-transitions are refused.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn can_transition(from: Option<SessionStatus>, to: SessionStatus) -> bool {
    match from {
        None => true,
        Some(from) if from == to => false,
        Some(SessionStatus::Crashed) => to == SessionStatus::Working,
        Some(_) => true,
    }
}

const MAX_SLUG_LENGTH: usize = 30;

/// `flotilla/<slug>-<first 8 of uuid>`: a git-safe branch for a session title.
/// Twin of `BranchNaming.generate(from:uuid:)`; `uuid` is a UUID string.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn generate_branch_name(title: String, uuid: String) -> String {
    let mut slug = String::new();
    for c in title.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = truncate_slug(slug.trim_matches('-'));
    let base = if slug.is_empty() { "session" } else { slug };
    let short_id: String = uuid.chars().take(8).collect::<String>().to_lowercase();
    format!("flotilla/{base}-{short_id}")
}

/// Cuts to `MAX_SLUG_LENGTH`, preferring a `-` boundary. The slug is ASCII.
fn truncate_slug(slug: &str) -> &str {
    if slug.len() <= MAX_SLUG_LENGTH {
        return slug;
    }
    let truncated = &slug[..MAX_SLUG_LENGTH];
    match truncated.rfind('-') {
        Some(dash) if dash > 0 => &truncated[..dash],
        _ => truncated.trim_matches('-'),
    }
}

/// A Flotilla branch without its `flotilla/` namespace and `-<8 hex>` suffix,
/// for display. Twin of `BranchNaming.displayName(for:)`.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn branch_display_name(branch: String) -> String {
    let Some(name) = branch.strip_prefix("flotilla/") else {
        return branch;
    };
    let Some(separator) = name.rfind('-') else {
        return name.to_string();
    };
    let suffix = &name[separator + 1..];
    // Swift's Character.isHexDigit also accepts the fullwidth forms.
    let is_hex = |c: char| c.is_ascii_hexdigit() || matches!(c, '０'..='９' | 'Ａ'..='Ｆ' | 'ａ'..='ｆ');
    if suffix.chars().count() != 8 || !suffix.chars().all(is_hex) {
        return name.to_string();
    }
    if separator == 0 { branch.clone() } else { name[..separator].to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SessionStatus::*;

    #[test]
    fn transitions() {
        assert!(can_transition(None, Crashed));
        assert!(!can_transition(Some(Working), Working));
        assert!(can_transition(Some(Working), ReadyForReview));
        assert!(can_transition(Some(Crashed), Working));
        assert!(!can_transition(Some(Crashed), WaitingForInput));
    }

    #[test]
    fn branch_names() {
        let uuid = "ABCDEF12-0000-0000-0000-000000000000".to_string();
        let gen_name = |t: &str| generate_branch_name(t.into(), uuid.clone());
        assert_eq!(gen_name("Fix the Login Bug!"), "flotilla/fix-the-login-bug-abcdef12");
        assert_eq!(gen_name("  ¿¿  "), "flotilla/session-abcdef12");
        assert_eq!(gen_name("refactor the session process manager into pieces"), "flotilla/refactor-the-session-process-abcdef12");
        assert_eq!(branch_display_name("flotilla/fix-login-abcdef12".into()), "fix-login");
        assert_eq!(branch_display_name("flotilla/fix-login-xyz".into()), "fix-login-xyz");
        assert_eq!(branch_display_name("main".into()), "main");
        assert_eq!(branch_display_name("flotilla/-abcdef12".into()), "flotilla/-abcdef12");
    }

    #[test]
    fn plan_command() {
        assert!(suggests_plan_command(" /plan\n".into()));
        assert_eq!(plan_command_goal("/plan add tests ".into()), Some("add tests".into()));
        assert_eq!(plan_command_goal("add tests".into()), None);
    }
}
