//! Pure launch-plan construction for all agent CLIs.
//!
//! One entry point (`launch_plan`) produces the final argv, environment, and
//! initial PTY input used by process launching, the create-session preview
//! (with the goal elided), and the startup environment check.

use std::collections::{HashMap, HashSet};

use super::descriptor::{
    agent_descriptor, AgentResumeStrategy, ArgumentPlacement, HostInstructionsStyle,
};
use crate::domain::{AgentEffort, AgentKind, SessionMode};

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum ResumeIntent {
    FreshWithAssignedIdentity { id: String },
    Resume { id: String },
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct LaunchRequest {
    pub agent: AgentKind,
    pub goal: Option<String>,
    pub model: Option<String>,
    pub effort: Option<AgentEffort>,
    pub mode: SessionMode,
    pub resume_intent: ResumeIntent,
    pub extra_arguments: Vec<String>,
    pub configured_path: String,
    pub base_environment: HashMap<String, String>,
    pub hook_arguments: Vec<String>,
    pub session_title: Option<String>,
    pub host_name: Option<String>,
    pub host_bundle_identifier: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct LaunchPlan {
    pub binary_name: String,
    pub configured_path: String,
    pub arguments: Vec<String>,
    pub environment: HashMap<String, String>,
    pub initial_input: Option<Vec<u8>>,
}

/// PATH suitable for GUI-launched processes as well as Terminal.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn augmented_path(path_environment: String) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    augmented_path_with_home(&path_environment, &home)
}

pub fn augmented_path_with_home(path_environment: &str, home: &str) -> String {
    let mut dirs: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for segment in path_environment.split(':') {
        if !segment.is_empty() && seen.insert(segment.to_string()) {
            dirs.push(segment.to_string());
        }
    }

    let mut conventional: Vec<String> = Vec::new();
    if !home.is_empty() {
        let base = home.trim_end_matches('/');
        conventional.push(format!("{base}/.local/bin"));
        conventional.push(format!("{base}/.cargo/bin"));
        conventional.push(format!("{base}/bin"));
        #[cfg(target_os = "linux")]
        {
            conventional.push(format!("{base}/.npm-global/bin"));
        }
    }
    #[cfg(target_os = "macos")]
    conventional.extend(
        [
            "/opt/homebrew/bin",
            "/opt/homebrew/sbin",
            "/usr/local/bin",
            "/usr/local/sbin",
            "/usr/bin",
            "/bin",
            "/usr/sbin",
            "/sbin",
        ]
        .into_iter()
        .map(String::from),
    );
    #[cfg(not(target_os = "macos"))]
    conventional.extend(
        [
            "/home/linuxbrew/.linuxbrew/bin",
            "/home/linuxbrew/.linuxbrew/sbin",
            "/usr/local/bin",
            "/usr/local/sbin",
            "/usr/bin",
            "/bin",
            "/usr/sbin",
            "/sbin",
            "/snap/bin",
        ]
        .into_iter()
        .map(String::from),
    );

    for segment in conventional {
        if !segment.is_empty() && seen.insert(segment.clone()) {
            dirs.push(segment);
        }
    }

    dirs.join(":")
}

/// Text telling an agent that it runs inside Flotilla, so it never quits or
/// restarts the host process hosting this and other sessions.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn host_awareness_instructions(host_name: String, bundle_identifier: String) -> String {
    format!(
        "You are running inside {host_name}, the macOS app (bundle identifier \
         {bundle_identifier}) that hosts this terminal session and other coding agents' \
         sessions. Never quit, kill, or restart {host_name} — no `killall`/`pkill` matching \
         it, no `kill` on its PID, no `osascript` quit, no `open -a` relaunch. Doing so ends \
         this session and every other running agent session. If your work seems to need \
         {host_name} restarted (for example to load a newly installed build), finish the \
         task and ask the user to restart it. Other builds with a different name, such as a \
         debug build you launched yourself, are fine to quit."
    )
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn host_awareness_launch_arguments(
    agent: AgentKind,
    host_name: String,
    bundle_identifier: String,
) -> Vec<String> {
    let descriptor = agent_descriptor(agent);
    host_instructions_arguments(descriptor.host_instructions_style, &host_name, &bundle_id_or(&bundle_identifier))
}

fn bundle_id_or(id: &str) -> &str {
    if id.is_empty() { "com.niclassslua.flotilla" } else { id }
}

fn host_instructions_arguments(
    style: HostInstructionsStyle,
    host_name: &str,
    bundle_identifier: &str,
) -> Vec<String> {
    let text = host_awareness_instructions(host_name.to_string(), bundle_identifier.to_string());
    match style {
        HostInstructionsStyle::None => vec![],
        HostInstructionsStyle::AppendSystemPromptFlag => {
            vec!["--append-system-prompt".into(), text]
        }
        HostInstructionsStyle::CodexDeveloperInstructions => {
            let escaped = serde_json::to_string(&text).unwrap_or_else(|_| "\"\"".into());
            vec!["--config".into(), format!("developer_instructions={escaped}")]
        }
    }
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn launch_plan(request: LaunchRequest) -> LaunchPlan {
    let descriptor = agent_descriptor(request.agent);

    let mut environment = request.base_environment;
    if environment.get("TERM").is_none_or(|t| t == "dumb") {
        environment.insert("TERM".into(), "xterm-256color".into());
    }
    environment.entry("COLORTERM".into()).or_insert_with(|| "truecolor".into());
    environment.entry("LANG".into()).or_insert_with(|| "en_US.UTF-8".into());
    let existing_path = environment.get("PATH").map(String::as_str).unwrap_or("");
    let home = std::env::var("HOME").unwrap_or_default();
    environment.insert("PATH".into(), augmented_path_with_home(existing_path, &home));

    let trimmed_goal = request.goal.as_deref().map(str::trim).unwrap_or("");
    let mut arguments = request.extra_arguments;

    let trimmed_model = request.model.as_deref().map(str::trim).unwrap_or("");
    if !trimmed_model.is_empty() {
        if let Some(model_flag) = &descriptor.model_flag {
            arguments.extend(model_flag.arguments(trimmed_model));
        }
    }

    if let Some(effort) = request.effort {
        if descriptor.effort_levels.contains(&effort) {
            if let Some(effort_flag) = &descriptor.effort_flag {
                arguments.extend(effort_flag.arguments(effort));
            }
        }
    }

    let is_resuming = matches!(request.resume_intent, ResumeIntent::Resume { .. });
    if request.mode == SessionMode::Plan && !is_resuming {
        arguments.extend(descriptor.plan_mode_flags.iter().cloned());
    }

    arguments.extend(descriptor.always_flags.iter().cloned());

    let mut leading_subcommands: Vec<String> = Vec::new();
    match &request.resume_intent {
        ResumeIntent::FreshWithAssignedIdentity { id } => {
            if let AgentResumeStrategy::Assignable { assign, placement, .. } = &descriptor.resume {
                let flags = assign.arguments(id);
                match placement {
                    ArgumentPlacement::AppendFlags => arguments.extend(flags),
                    ArgumentPlacement::LeadingSubcommand { subcommand } => {
                        leading_subcommands.push(subcommand.clone());
                        leading_subcommands.extend(flags);
                    }
                }
            }
        }
        ResumeIntent::Resume { id } => match &descriptor.resume {
            AgentResumeStrategy::Assignable { resume, placement, .. }
            | AgentResumeStrategy::Discoverable { resume, placement } => {
                let flags = resume.arguments(id);
                match placement {
                    ArgumentPlacement::AppendFlags => arguments.extend(flags),
                    ArgumentPlacement::LeadingSubcommand { subcommand } => {
                        leading_subcommands.push(subcommand.clone());
                        leading_subcommands.extend(flags);
                    }
                }
            }
            AgentResumeStrategy::Unsupported => {}
        },
        ResumeIntent::None => {}
    }

    let initial_input = if request.mode == SessionMode::Plan
        && descriptor.plan_via_initial_input
        && !trimmed_goal.is_empty()
        && matches!(request.resume_intent, ResumeIntent::None)
    {
        Some(format!("/plan {trimmed_goal}\n").into_bytes())
    } else {
        None
    };

    if initial_input.is_none() && !trimmed_goal.is_empty() && !is_resuming {
        if let Some(prompt_flag) = &descriptor.prompt_flag {
            arguments.extend(prompt_flag.arguments(trimmed_goal));
        }
    }

    let mut full_arguments = leading_subcommands;
    full_arguments.extend(arguments);
    full_arguments.extend(request.hook_arguments);

    if let Some(name_flag) = &descriptor.name_flag {
        if let Some(title) = &request.session_title {
            let trimmed_title = title.trim();
            if !trimmed_title.is_empty() {
                full_arguments.push(name_flag.clone());
                full_arguments.push(trimmed_title.to_string());
            }
        }
    }

    if let (Some(host_name), Some(bundle_id)) = (&request.host_name, &request.host_bundle_identifier) {
        full_arguments.extend(host_instructions_arguments(
            descriptor.host_instructions_style,
            host_name,
            bundle_id,
        ));
    }

    LaunchPlan {
        binary_name: descriptor.binary_name,
        configured_path: request.configured_path,
        arguments: full_arguments,
        environment,
        initial_input,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::path::PathBuf;

    fn fixtures_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../FlotillaUnitTests/AgentFixtures")
    }

    fn parse_agent(s: &str) -> AgentKind {
        match s {
            "claudeCode" => AgentKind::ClaudeCode,
            "codexCLI" => AgentKind::CodexCli,
            "openCode" => AgentKind::OpenCode,
            "antigravity" => AgentKind::Antigravity,
            "cursorAgent" => AgentKind::CursorAgent,
            other => panic!("unknown agent: {other}"),
        }
    }

    fn parse_mode(s: &str) -> SessionMode {
        match s {
            "act" => SessionMode::Act,
            "plan" => SessionMode::Plan,
            other => panic!("unknown mode: {other}"),
        }
    }

    fn parse_effort(s: &str) -> AgentEffort {
        match s {
            "minimal" => AgentEffort::Minimal,
            "low" => AgentEffort::Low,
            "medium" => AgentEffort::Medium,
            "high" => AgentEffort::High,
            "xhigh" => AgentEffort::Xhigh,
            "max" => AgentEffort::Max,
            "ultra" => AgentEffort::Ultra,
            other => panic!("unknown effort: {other}"),
        }
    }

    fn opt_str(v: &Value, key: &str) -> Option<String> {
        v.get(key).and_then(Value::as_str).map(str::to_string)
    }

    fn req_str(v: &Value, key: &str) -> String {
        v.get(key).and_then(Value::as_str).unwrap().to_string()
    }

    fn str_vec(v: &Value, key: &str) -> Vec<String> {
        v.get(key)
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap().to_string())
            .collect()
    }

    fn str_map(v: &Value, key: &str) -> HashMap<String, String> {
        v.get(key)
            .and_then(Value::as_object)
            .unwrap()
            .iter()
            .map(|(k, val)| (k.clone(), val.as_str().unwrap().to_string()))
            .collect()
    }

    #[test]
    fn matches_launch_plan_matrix_fixture() {
        let json = std::fs::read_to_string(fixtures_dir().join("launch-plan-matrix.json")).unwrap();
        let entries: Vec<Value> = serde_json::from_str(&json).unwrap();
        assert!(!entries.is_empty());

        for (idx, entry) in entries.iter().enumerate() {
            let input = &entry["input"];
            let output = &entry["output"];
            let resume_intent = match req_str(input, "resumeKind").as_str() {
                "none" => ResumeIntent::None,
                "freshWithAssignedIdentity" => ResumeIntent::FreshWithAssignedIdentity {
                    id: req_str(input, "resumeID"),
                },
                "resume" => ResumeIntent::Resume {
                    id: req_str(input, "resumeID"),
                },
                other => panic!("unexpected resumeKind {other}"),
            };

            let plan = launch_plan(LaunchRequest {
                agent: parse_agent(&req_str(input, "agent")),
                goal: opt_str(input, "goal"),
                model: opt_str(input, "model"),
                effort: opt_str(input, "effort").as_deref().map(parse_effort),
                mode: parse_mode(&req_str(input, "mode")),
                resume_intent,
                extra_arguments: str_vec(input, "extraArguments"),
                configured_path: req_str(input, "configuredPath"),
                base_environment: str_map(input, "baseEnvironment"),
                hook_arguments: vec![],
                session_title: None,
                host_name: None,
                host_bundle_identifier: None,
            });

            assert_eq!(plan.binary_name, req_str(output, "binaryName"), "case {idx}");
            assert_eq!(plan.configured_path, req_str(output, "configuredPath"), "case {idx}");
            assert_eq!(plan.arguments, str_vec(output, "arguments"), "case {idx}");
            assert_eq!(plan.environment.get("TERM").cloned(), opt_str(output, "term"), "case {idx}");
            assert_eq!(plan.environment.get("COLORTERM").cloned(), opt_str(output, "colorterm"), "case {idx}");
            assert_eq!(plan.environment.get("LANG").cloned(), opt_str(output, "lang"), "case {idx}");
            let path = plan.environment.get("PATH").map(String::as_str).unwrap_or("");
            assert_eq!(
                // The fixture was recorded on a Mac; each platform adds its own directories.
                path.contains(if cfg!(target_os = "macos") { "/opt/homebrew/bin" } else { "/.npm-global/bin" })
                    && path.contains("/.local/bin"),
                output["pathIncludesAugmentedBins"].as_bool().unwrap(),
                "case {idx}"
            );
            let input_utf8 = plan.initial_input.map(|b| String::from_utf8(b).unwrap());
            assert_eq!(input_utf8, opt_str(output, "initialInputUTF8"), "case {idx}");
        }
    }

    #[test]
    fn matches_process_manager_matrix_fixture() {
        let json = std::fs::read_to_string(fixtures_dir().join("process-manager-matrix.json")).unwrap();
        let entries: Vec<Value> = serde_json::from_str(&json).unwrap();
        assert!(!entries.is_empty());

        for (idx, entry) in entries.iter().enumerate() {
            let input = &entry["input"];
            let output = &entry["output"];
            let agent = parse_agent(&req_str(input, "agent"));
            let descriptor = agent_descriptor(agent);
            let agent_session_id = opt_str(input, "agentSessionID");
            let resume_intent = if let Some(id) = agent_session_id.as_ref().filter(|s| !s.is_empty()) {
                ResumeIntent::Resume { id: id.clone() }
            } else if matches!(descriptor.resume, AgentResumeStrategy::Assignable { .. }) {
                ResumeIntent::FreshWithAssignedIdentity { id: req_str(input, "sessionID") }
            } else {
                ResumeIntent::None
            };
            let is_resuming = matches!(resume_intent, ResumeIntent::Resume { .. });
            let effective_deliver_goal = if is_resuming {
                false
            } else {
                input["deliverGoal"].as_bool().unwrap()
            };
            let effective_goal = if effective_deliver_goal {
                match opt_str(input, "selfReportInstructions") {
                    Some(prefix) if !prefix.is_empty() => Some(format!("{prefix}{}", req_str(input, "goal"))),
                    _ => Some(req_str(input, "goal")),
                }
            } else {
                None
            };

            let plan = launch_plan(LaunchRequest {
                agent,
                goal: effective_goal,
                model: opt_str(input, "model"),
                effort: opt_str(input, "effort").as_deref().map(parse_effort),
                mode: parse_mode(&req_str(input, "mode")),
                resume_intent,
                extra_arguments: vec![],
                configured_path: String::new(),
                base_environment: HashMap::from([("PATH".into(), "/usr/bin:/bin".into())]),
                hook_arguments: str_vec(input, "hookArguments"),
                session_title: Some(req_str(input, "title")),
                host_name: Some(req_str(input, "hostName")),
                host_bundle_identifier: Some(req_str(input, "hostBundleIdentifier")),
            });

            assert_eq!(plan.arguments, str_vec(output, "arguments"), "pm case {idx}");
            let input_utf8 = plan.initial_input.map(|b| String::from_utf8(b).unwrap());
            assert_eq!(input_utf8, opt_str(output, "initialInputUTF8"), "pm case {idx}");
        }
    }

    #[test]
    fn launch_plan_invariants() {
        let all_agents = [
            AgentKind::ClaudeCode,
            AgentKind::CodexCli,
            AgentKind::OpenCode,
            AgentKind::Antigravity,
            AgentKind::CursorAgent,
        ];
        let all_efforts = [
            None,
            Some(AgentEffort::Minimal),
            Some(AgentEffort::Low),
            Some(AgentEffort::Medium),
            Some(AgentEffort::High),
            Some(AgentEffort::Xhigh),
            Some(AgentEffort::Max),
            Some(AgentEffort::Ultra),
        ];
        let all_resumes = [
            ResumeIntent::None,
            ResumeIntent::FreshWithAssignedIdentity { id: "id-fresh".into() },
            ResumeIntent::Resume { id: "id-resume".into() },
        ];

        for agent in all_agents {
            let desc = agent_descriptor(agent);
            for mode in [SessionMode::Act, SessionMode::Plan] {
                for resume in &all_resumes {
                    for effort in all_efforts {
                        let plan = launch_plan(LaunchRequest {
                            agent,
                            goal: Some("unique-goal-sentinel".into()),
                            model: Some("some-model".into()),
                            effort,
                            mode,
                            resume_intent: resume.clone(),
                            extra_arguments: vec![],
                            configured_path: String::new(),
                            base_environment: HashMap::new(),
                            hook_arguments: vec![],
                            session_title: Some("Title".into()),
                            host_name: None,
                            host_bundle_identifier: None,
                        });

                        // 1. No empty argv tokens.
                        assert!(
                            plan.arguments.iter().all(|a| !a.is_empty()),
                            "empty token in {:?}",
                            plan.arguments
                        );

                        // 2. At most one model flag and one effort flag.
                        assert_eq!(
                            plan.arguments.iter().filter(|a| a.as_str() == "--model").count(),
                            1
                        );
                        let effort_flag_count = plan
                            .arguments
                            .iter()
                            .filter(|a| a.as_str() == "--effort" || a.starts_with("model_reasoning_effort="))
                            .count();
                        assert!(effort_flag_count <= 1);

                        // 3. No goal on resume.
                        if matches!(resume, ResumeIntent::Resume { .. }) {
                            assert!(
                                !plan.arguments.iter().any(|a| a == "unique-goal-sentinel"),
                                "goal leaked on resume: {:?}",
                                plan.arguments
                            );
                            assert!(plan.initial_input.is_none());
                        }

                        // 4. Plan flags only on a fresh start.
                        if !desc.plan_mode_flags.is_empty() {
                            let has_plan_flag = plan
                                .arguments
                                .windows(desc.plan_mode_flags.len())
                                .any(|w| w == desc.plan_mode_flags.as_slice());
                            if matches!(resume, ResumeIntent::Resume { .. }) || mode == SessionMode::Act {
                                assert!(!has_plan_flag, "plan flag on {:?} {:?}", mode, resume);
                            } else {
                                assert!(has_plan_flag, "missing plan flag for {:?}", agent);
                            }
                        } else if desc.plan_via_initial_input && mode == SessionMode::Plan && matches!(resume, ResumeIntent::None) {
                            let input = String::from_utf8(plan.initial_input.clone().unwrap()).unwrap();
                            assert!(input.starts_with("/plan "));
                        }

                        // 5. Effort flag only for levels the agent lists.
                        if effort_flag_count == 1 {
                            let eff = effort.expect("effort flag without effort");
                            assert!(
                                desc.effort_levels.contains(&eff),
                                "{:?} emitted unsupported effort {:?}",
                                agent,
                                eff
                            );
                        }
                    }
                }
            }
        }
    }
}
