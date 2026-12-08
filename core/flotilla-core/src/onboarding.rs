//! First-run onboarding rules shared by every shell: when the welcome sheet shows, the
//! agent choice it writes, and the install command it offers for a missing tool.
//! Mirrors the Mac `OnboardingSheet` / `EnabledAgents.swift` / `OnboardingTool`.

use crate::{
    domain::AgentKind,
    settings::{CoreAppSettings, CoreSessionDefaults},
};

/// Bump to show a redesigned onboarding to everyone once more (Mac `currentVersion`).
pub const CURRENT_VERSION: i64 = 1;

/// Existing users — anyone with a project or session — never see a first-run sheet.
pub fn mark_existing_user(settings: &mut CoreAppSettings, has_workspace: bool) {
    if settings.onboarding_version == 0 && has_workspace {
        settings.onboarding_version = CURRENT_VERSION;
    }
}

/// `forced` is the test switch (`FLOTILLA_RUNE_SHOW_ONBOARDING=1`); `testing` keeps the
/// sheet away from automated runs that didn't ask for it, as the Mac's `UI_TESTING`.
pub fn should_present(settings: &CoreAppSettings, testing: bool, forced: bool) -> bool {
    settings.onboarding_version < CURRENT_VERSION && (!testing || forced)
}

/// The agents the user works with, in catalogue order; every agent when they never chose.
pub fn enabled_agents(defaults: &CoreSessionDefaults) -> Vec<AgentKind> {
    let Some(raw) = &defaults.enabled_agent_raw_values else {
        return AgentKind::ALL.to_vec();
    };
    let chosen: Vec<_> = AgentKind::ALL
        .into_iter()
        .filter(|agent| raw.iter().any(|r| r == agent.case_name()))
        .collect();
    if chosen.is_empty() {
        AgentKind::ALL.to_vec()
    } else {
        chosen
    }
}

/// Saves the choice and keeps the default agent inside it; an empty choice is ignored.
pub fn set_enabled_agents(defaults: &mut CoreSessionDefaults, agents: &[AgentKind]) {
    if agents.is_empty() {
        return;
    }
    defaults.enabled_agent_raw_values = Some(
        AgentKind::ALL
            .into_iter()
            .filter(|agent| agents.contains(agent))
            .map(|agent| agent.case_name().to_owned())
            .collect(),
    );
    if !agents
        .iter()
        .any(|agent| agent.case_name() == defaults.default_agent_raw_value)
    {
        defaults.default_agent_raw_value = enabled_agents(defaults)[0].case_name().to_owned();
    }
}

/// The command (or, for an unknown distro, the page) that installs `tool`, from the text
/// of `/etc/os-release`. Without one (macOS) it is the Mac's own command.
pub fn install_command(tool: &str, os_release: Option<&str>) -> String {
    let Some(release) = os_release else {
        return match tool {
            "git" => "xcode-select --install".into(),
            other => format!("brew install {other}"),
        };
    };
    let ids: Vec<String> = release
        .lines()
        .filter_map(|line| line.strip_prefix("ID=").or_else(|| line.strip_prefix("ID_LIKE=")))
        .flat_map(|value| {
            value
                .trim_matches('"')
                .split_whitespace()
                .map(str::to_lowercase)
                .collect::<Vec<_>>()
        })
        .collect();
    let has = |names: &[&str]| ids.iter().any(|id| names.contains(&id.as_str()));
    let manager = if has(&["debian", "ubuntu"]) {
        "sudo apt install"
    } else if has(&["fedora", "rhel", "centos"]) {
        "sudo dnf install"
    } else if has(&["arch"]) {
        "sudo pacman -S"
    } else if has(&["suse", "opensuse", "opensuse-leap", "opensuse-tumbleweed"]) {
        "sudo zypper install"
    } else {
        return match tool {
            "git" => "https://git-scm.com/downloads/linux".into(),
            "gh" => "https://github.com/cli/cli#installation".into(),
            _ => "https://github.com/tmux/tmux/wiki/Installing".into(),
        };
    };
    // Arch packages the GitHub CLI as `github-cli`.
    let package = if tool == "gh" && manager == "sudo pacman -S" {
        "github-cli"
    } else {
        tool
    };
    format!("{manager} {package}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> CoreSessionDefaults {
        CoreAppSettings::default_with_worktree_dir("/tmp").session_defaults
    }

    #[test]
    fn version_gate_marks_existing_users_and_respects_test_runs() {
        let mut settings = CoreAppSettings::default_with_worktree_dir("/tmp");
        assert!(should_present(&settings, false, false));
        assert!(!should_present(&settings, true, false));
        assert!(should_present(&settings, true, true));
        mark_existing_user(&mut settings, false);
        assert!(should_present(&settings, false, false));
        mark_existing_user(&mut settings, true);
        assert!(!should_present(&settings, false, false));
    }

    #[test]
    fn enabled_agents_keep_catalogue_order_and_the_default_inside() {
        let mut d = defaults();
        assert_eq!(enabled_agents(&d), AgentKind::ALL.to_vec());
        set_enabled_agents(&mut d, &[AgentKind::CursorAgent, AgentKind::CodexCli]);
        assert_eq!(enabled_agents(&d), vec![AgentKind::CodexCli, AgentKind::CursorAgent]);
        assert_eq!(d.default_agent_raw_value, "codexCLI");
        set_enabled_agents(&mut d, &[]);
        assert_eq!(enabled_agents(&d), vec![AgentKind::CodexCli, AgentKind::CursorAgent]);
        set_enabled_agents(&mut d, &[AgentKind::CursorAgent, AgentKind::CodexCli, AgentKind::ClaudeCode]);
        assert_eq!(d.default_agent_raw_value, "codexCLI");
    }

    #[test]
    fn install_commands_follow_the_distro() {
        let ubuntu = "NAME=\"Ubuntu\"\nID=ubuntu\nID_LIKE=debian\n";
        let pop = "ID=pop\nID_LIKE=\"ubuntu debian\"\n";
        let tumbleweed = "ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n";
        assert_eq!(install_command("tmux", Some(ubuntu)), "sudo apt install tmux");
        assert_eq!(install_command("gh", Some(pop)), "sudo apt install gh");
        assert_eq!(install_command("git", Some("ID=fedora\n")), "sudo dnf install git");
        assert_eq!(install_command("gh", Some("ID=arch\n")), "sudo pacman -S github-cli");
        assert_eq!(install_command("tmux", Some(tumbleweed)), "sudo zypper install tmux");
        assert_eq!(
            install_command("gh", Some("ID=nixos\n")),
            "https://github.com/cli/cli#installation"
        );
        assert_eq!(install_command("git", None), "xcode-select --install");
        assert_eq!(install_command("tmux", None), "brew install tmux");
    }
}
