//! Tmux control, session wrapping, probes, goal delivery, and server supervision.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use uuid::Uuid;

use super::command::{run_command, CommandCancelToken, CommandError, CommandOutput, CommandSpec};

pub const DEAD_PANE_BANNER: &str =
    "[Agent exited with #{?pane_dead_signal,signal #{pane_dead_signal},status #{pane_dead_status}}]";
pub const SUBMIT_SETTLE_DELAY_MS: u64 = 250;
const DEFAULT_TMUX_TIMEOUT_MS: u64 = 2_000;
const STABILIZATION_MARKERS: &[&str] = &[
    "❯",
    "> ",
    "cwd:",
    "? for help",
    "What would you like",
    "→ Add a follow-up",
    "→ Plan, search",
    "→ Tell the agent what to do instead",
    "→ Describe how to revise the plan",
];
const BLOCKED_ENV_KEYS: &[&str] = &[
    "CA_ASSERT_MAIN_THREAD_TRANSACTIONS",
    "CA_DEBUG_TRANSACTIONS",
    "IDE_DISABLED_OS_ACTIVITY_DT_MODE",
    "LLVM_PROFILE_FILE",
    "NSUnbufferedIO",
    "OS_ACTIVITY_DT_MODE",
    "OS_ACTIVITY_TOOLS_OVERSIZE",
    "OS_ACTIVITY_TOOLS_PRIVACY",
    "PERFC_SUPPRESS_SYSTEM_REPORTS",
    "SQLITE_ENABLE_THREAD_ASSERTIONS",
    "SWIFTUI_VIEW_DEBUG",
    "XCODE_RUNNING_FOR_PREVIEWS",
    "XCInjectBundleInto",
    "XCTestBundlePath",
    "XCTestConfigurationFilePath",
    "XCTestSessionIdentifier",
    "XCTestSessionIdentifierPrototype",
    "XPC_FLAGS",
    "XPC_SERVICE_NAME",
    "__XPC_LLVM_PROFILE_FILE",
];
const BLOCKED_ENV_PREFIXES: &[&str] = &[
    "DYLD_",
    "DYMTL_",
    "GPUTOOLS_",
    "METAL_",
    "MTL_",
    "MTLREPLAYER_",
    "__XCODE_",
    "__XPC_DYLD_",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum TmuxServerLifetime {
    /// macOS: non-daemon child (`tmux -D`) stopped on quit so TCC attributes
    /// folder prompts to Flotilla.
    OwnedChild,
    /// Linux: daemonized server so sessions survive an app restart.
    Daemon,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct TmuxConfig {
    pub socket_name: String,
    pub support_dir: String,
    pub lifetime: TmuxServerLifetime,
    pub fallback_if_unavailable: bool,
    pub tmux_tmp_dir: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct TmuxWrapRequest {
    pub agent_executable: String,
    pub arguments: Vec<String>,
    pub environment: HashMap<String, String>,
    pub working_directory: String,
    pub session_id: String,
    pub tmux_executable: Option<String>,
    pub configuration_file: Option<String>,
    pub environment_keys_to_unset: Vec<String>,
    pub support_directory: String,
    pub socket_name: String,
    pub bundle_identifier: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct TmuxWrapPlan {
    pub executable: String,
    pub arguments: Vec<String>,
    pub environment: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct TmuxSize {
    pub cols: i32,
    pub rows: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum TmuxPaneExit {
    Status { code: i32 },
    Signal { signal: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum TmuxEnsureStatus {
    RunningUnderFlotilla,
    ReusingOrphanedServer,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct TmuxEnsureResult {
    pub status: TmuxEnsureStatus,
    pub orphan_warning: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Error))]
pub enum TmuxError {
    CommandFailed { command: String, exit_code: i32 },
    Cancelled,
}

impl std::fmt::Display for TmuxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CommandFailed { command, exit_code } => write!(f, "tmux {command} exited with code {exit_code}."),
            Self::Cancelled => write!(f, "tmux goal delivery was cancelled."),
        }
    }
}

impl std::error::Error for TmuxError {}

pub fn is_blocked_env_key(key: &str) -> bool {
    BLOCKED_ENV_KEYS.contains(&key) || BLOCKED_ENV_PREFIXES.iter().any(|p| key.starts_with(p))
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn blocked_env_keys(environment: HashMap<String, String>) -> Vec<String> {
    let mut keys: Vec<String> = environment.keys().filter(|k| is_blocked_env_key(k)).cloned().collect();
    keys.sort();
    keys
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn sanitize_environment(
    environment: HashMap<String, String>,
    bundle_identifier: Option<String>,
) -> HashMap<String, String> {
    let mut out: HashMap<String, String> = environment
        .into_iter()
        .filter(|(k, _)| !is_blocked_env_key(k))
        .collect();
    if !out.contains_key("__CFBundleIdentifier") {
        if let Some(id) = bundle_identifier.filter(|id| id.starts_with("com.niclassslua.flotilla")) {
            out.insert("__CFBundleIdentifier".into(), id);
        }
    }
    out
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn tmux_session_name(session_id: String) -> String {
    format!("flotilla-{session_id}")
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn tmux_global_options() -> Vec<Vec<String>> {
    vec![
        vec!["default-terminal".into(), "tmux-256color".into()],
        vec!["status".into(), "off".into()],
        vec!["history-limit".into(), "50000".into()],
        vec!["mouse".into(), "on".into()],
        vec!["remain-on-exit".into(), "on".into()],
        vec!["remain-on-exit-format".into(), DEAD_PANE_BANNER.into()],
    ]
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn tmux_configuration_contents(lifetime: TmuxServerLifetime) -> String {
    let mut options = tmux_global_options();
    if lifetime == TmuxServerLifetime::Daemon {
        options.push(vec!["exit-empty".into(), "off".into()]);
    }
    options
        .into_iter()
        .map(|opt| {
            let words: Vec<String> = opt
                .into_iter()
                .map(|w| if w.contains(' ') { format!("\"{w}\"") } else { w })
                .collect();
            format!("set-option -g {}", words.join(" "))
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn write_tmux_configuration_file(support_directory: String, lifetime: TmuxServerLifetime) -> Option<String> {
    let dir = Path::new(&support_directory);
    std::fs::create_dir_all(dir).ok()?;
    let file = dir.join("tmux.conf");
    let staging = dir.join(format!(".tmux-{}.conf", Uuid::new_v4()));
    let written = std::fs::write(&staging, tmux_configuration_contents(lifetime))
        .and_then(|()| std::fs::rename(&staging, &file));
    if written.is_err() {
        let _ = std::fs::remove_file(&staging);
        return None;
    }
    Some(file.to_string_lossy().into_owned())
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn tmux_socket_path(config: &TmuxConfig) -> String {
    let base = config
        .tmux_tmp_dir
        .clone()
        .or_else(|| std::env::var("TMUX_TMPDIR").ok())
        .unwrap_or_else(|| "/tmp".into());
    #[cfg(unix)]
    let uid = unsafe { libc::geteuid() };
    #[cfg(not(unix))]
    let uid = 0u32;
    Path::new(&base)
        .join(format!("tmux-{uid}"))
        .join(&config.socket_name)
        .to_string_lossy()
        .into_owned()
}

fn shell_quoted(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn tmux_wrap(request: TmuxWrapRequest) -> TmuxWrapPlan {
    let mut unset: BTreeSet<String> = request.environment_keys_to_unset.into_iter().collect();
    for k in request.environment.keys() {
        if is_blocked_env_key(k) {
            unset.insert(k.clone());
        }
    }
    let keys_to_unset: Vec<String> = unset.into_iter().collect();
    let sanitized = sanitize_environment(request.environment, request.bundle_identifier);

    let Some(tmux_exe) = request.tmux_executable.filter(|s| !s.is_empty()) else {
        return TmuxWrapPlan {
            executable: request.agent_executable,
            arguments: request.arguments,
            environment: sanitized,
        };
    };

    let mut args = vec!["-L".to_string(), request.socket_name];
    if let Some(conf) = request.configuration_file.filter(|s| !s.is_empty()) {
        args.push("-f".into());
        args.push(conf);
    }
    args.extend([
        "new-session".into(),
        "-A".into(),
        "-D".into(),
        "-s".into(),
        tmux_session_name(request.session_id.clone()),
        "-c".into(),
        request.working_directory,
    ]);

    let mut sorted_env: Vec<(&String, &String)> = sanitized
        .iter()
        .filter(|(k, _)| k.as_str() != "TMUX" && k.as_str() != "TMUX_PANE")
        .collect();
    sorted_env.sort_by(|a, b| a.0.cmp(b.0));
    for (k, v) in sorted_env {
        args.push("-e".into());
        args.push(format!("{k}={v}"));
    }
    args.push("--".into());

    let total_len = request.agent_executable.len()
        + request.arguments.iter().map(|a| a.len() + 1).sum::<usize>();
    let mut inline_cmd = if keys_to_unset.is_empty() {
        vec![request.agent_executable.clone()]
    } else {
        let mut v = vec!["/usr/bin/env".to_string()];
        for k in &keys_to_unset {
            v.push("-u".into());
            v.push(k.clone());
        }
        v.push(request.agent_executable.clone());
        v
    };
    inline_cmd.extend(request.arguments);

    if total_len > 8192 {
        if let Some(script) = write_launch_script(&inline_cmd, &request.session_id, &request.support_directory) {
            args.push("/bin/sh".into());
            args.push(script);
        } else {
            args.extend(inline_cmd);
        }
    } else {
        args.extend(inline_cmd);
    }

    let mut wrapped_env = sanitized;
    wrapped_env.remove("TMUX");
    wrapped_env.remove("TMUX_PANE");
    wrapped_env.insert("TERM".into(), "xterm-256color".into());
    TmuxWrapPlan { executable: tmux_exe, arguments: args, environment: wrapped_env }
}

fn write_launch_script(command: &[String], session_id: &str, support_dir: &str) -> Option<String> {
    let dir = Path::new(support_dir);
    std::fs::create_dir_all(dir).ok()?;
    let script = format!(
        "#!/bin/sh\nexec {}\n",
        command.iter().map(|w| shell_quoted(w)).collect::<Vec<_>>().join(" ")
    );
    let file = dir.join(format!("launch-{session_id}.sh"));
    std::fs::write(&file, script).ok()?;
    Some(file.to_string_lossy().into_owned())
}

/// The single tmux subprocess helper on `runtime::command`.
pub(crate) fn run_tmux(
    tmux_executable: &str,
    config: &TmuxConfig,
    args: &[&str],
    stdin: Option<Vec<u8>>,
    timeout_ms: u64,
    cancel: Option<Arc<CommandCancelToken>>,
) -> Result<CommandOutput, CommandError> {
    let mut full_args = vec!["-L".to_string(), config.socket_name.clone()];
    full_args.extend(args.iter().map(|s| s.to_string()));
    let mut env_overrides = HashMap::new();
    if let Some(tmp) = &config.tmux_tmp_dir {
        env_overrides.insert("TMUX_TMPDIR".into(), tmp.clone());
    }
    let removed: Vec<String> = std::env::vars().map(|(k, _)| k).filter(|k| is_blocked_env_key(k)).collect();
    run_command(
        CommandSpec {
            executable: tmux_executable.to_string(),
            arguments: full_args,
            working_directory: Some("/".into()),
            environment_overrides: env_overrides,
            removed_environment_keys: removed,
            stdin,
            timeout_ms: Some(timeout_ms),
        },
        cancel,
    )
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_tmux_pane_exit(line: String) -> Option<TmuxPaneExit> {
    let trimmed = line.trim_matches(['\r', '\n']);
    let fields: Vec<&str> = trimmed.split(' ').map(|s| s.trim()).collect();
    if fields.first().copied() != Some("1") {
        return None;
    }
    let status = fields.get(1).and_then(|s| s.parse::<i32>().ok());
    let signal = fields.get(2).copied().unwrap_or("");
    if !signal.is_empty() && signal != "0" {
        Some(TmuxPaneExit::Signal { signal: signal.to_string() })
    } else {
        status.map(|code| TmuxPaneExit::Status { code })
    }
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn tmux_is_wedge_stderr(stderr: String) -> bool {
    let l = stderr.to_lowercase();
    l.contains("server exited unexpectedly")
        || l.contains("lost server")
        || l.contains("protocol version mismatch")
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn tmux_server_is_usable(tmux_executable: String, config: TmuxConfig) -> bool {
    if !Path::new(&tmux_socket_path(&config)).exists() {
        return true;
    }
    match run_tmux(&tmux_executable, &config, &["ls"], None, DEFAULT_TMUX_TIMEOUT_MS, None) {
        Ok(out) => out.exit_code == 0 || !tmux_is_wedge_stderr(out.stderr),
        Err(CommandError::Timeout { .. }) => false,
        Err(_) => true,
    }
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn tmux_server_pid(tmux_executable: String, config: TmuxConfig) -> Option<i32> {
    if !Path::new(&tmux_socket_path(&config)).exists() {
        return None;
    }
    let out = run_tmux(&tmux_executable, &config, &["display-message", "-p", "#{pid}"], None, 1_000, None).ok()?;
    if out.exit_code != 0 {
        return None;
    }
    out.stdout.trim().parse::<i32>().ok().filter(|&p| p > 0)
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn tmux_client_size(tmux_executable: String, config: TmuxConfig, session_name: String) -> Option<TmuxSize> {
    let out = run_tmux(
        &tmux_executable,
        &config,
        &["list-clients", "-t", &session_name, "-F", "#{client_width}x#{client_height}"],
        None,
        DEFAULT_TMUX_TIMEOUT_MS,
        None,
    )
    .ok()?;
    if out.exit_code != 0 { return None; }
    let first = out.stdout.lines().map(str::trim).find(|l| !l.is_empty())?;
    let (cols, rows) = first.split_once('x')?;
    Some(TmuxSize { cols: cols.parse().ok()?, rows: rows.parse().ok()? })
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn tmux_refresh_client(tmux_executable: String, config: TmuxConfig, session_name: String) {
    let Ok(out) = run_tmux(
        &tmux_executable,
        &config,
        &["list-clients", "-t", &session_name, "-F", "#{client_name}"],
        None,
        DEFAULT_TMUX_TIMEOUT_MS,
        None,
    ) else { return; };
    if out.exit_code != 0 { return; }
    for name in out.stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let _ = run_tmux(&tmux_executable, &config, &["refresh-client", "-t", name], None, DEFAULT_TMUX_TIMEOUT_MS, None);
    }
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn tmux_dead_pane_exit(tmux_executable: String, config: TmuxConfig, session_name: String) -> Option<TmuxPaneExit> {
    let out = run_tmux(
        &tmux_executable,
        &config,
        &["display-message", "-p", "-t", &session_name, "#{pane_dead} #{pane_dead_status} #{pane_dead_signal}"],
        None,
        DEFAULT_TMUX_TIMEOUT_MS,
        None,
    )
    .ok()?;
    if out.exit_code != 0 { return None; }
    parse_tmux_pane_exit(out.stdout)
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn tmux_kill_session(tmux_executable: String, config: TmuxConfig, session_name: String) -> bool {
    let socket = tmux_socket_path(&config);
    if matches!(Path::new(&socket).try_exists(), Ok(false)) {
        return true;
    }
    let target = format!("={session_name}");
    run_tmux(&tmux_executable, &config, &["kill-session", "-t", &target], None, DEFAULT_TMUX_TIMEOUT_MS, None)
        .is_ok_and(|out| out.exit_code == 0
            // tmux 3.7's wording when the server has no sessions at all.
            || out.stderr.trim() == "no current target"
            || out.stderr.trim() == format!("can't find session: {target}")
            || out.stderr.trim() == format!("can't find session: {session_name}")
            || out.stderr.trim() == format!("no server running on {socket}")
            || matches!(Path::new(&socket).try_exists(), Ok(false)))
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn tmux_list_sessions(tmux_executable: String, config: TmuxConfig) -> Vec<String> {
    if !Path::new(&tmux_socket_path(&config)).exists() {
        return vec![];
    }
    let Ok(out) = run_tmux(
        &tmux_executable,
        &config,
        &["list-sessions", "-F", "#{session_name}"],
        None,
        DEFAULT_TMUX_TIMEOUT_MS,
        None,
    ) else { return vec![]; };
    if out.exit_code != 0 { return vec![]; }
    out.stdout.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn tmux_capture_pane(tmux_executable: String, config: TmuxConfig, session_name: String) -> Option<String> {
    capture_pane(&tmux_executable, &config, &session_name, None)
}

/// Captures full history scrollback with ANSI SGR (`-e`) and joined wrapped lines (`-J`)
/// from tmux (`-S -`), avoiding mid-UTF-8 or mid-escape splits (B13–B15).
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn tmux_capture_scrollback(tmux_executable: String, config: TmuxConfig, session_name: String) -> Option<Vec<u8>> {
    if !Path::new(&tmux_socket_path(&config)).exists() {
        return None;
    }
    let out = run_tmux(
        &tmux_executable,
        &config,
        &["capture-pane", "-p", "-e", "-J", "-S", "-", "-t", &session_name],
        None,
        DEFAULT_TMUX_TIMEOUT_MS,
        None,
    )
    .ok()?;
    if out.exit_code != 0 || out.stdout.is_empty() {
        None
    } else {
        Some(out.stdout.into_bytes())
    }
}

fn capture_pane(
    tmux_executable: &str,
    config: &TmuxConfig,
    session_name: &str,
    cancel: Option<Arc<CommandCancelToken>>,
) -> Option<String> {
    if !Path::new(&tmux_socket_path(config)).exists() {
        return None;
    }
    let out = run_tmux(
        tmux_executable,
        config,
        &["capture-pane", "-p", "-t", session_name],
        None,
        DEFAULT_TMUX_TIMEOUT_MS,
        cancel,
    )
    .ok()?;
    if out.exit_code != 0 || out.stdout.is_empty() { None } else { Some(out.stdout) }
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn tmux_set_global_options(tmux_executable: String, config: TmuxConfig) {
    let Some(file) = write_tmux_configuration_file(config.support_dir.clone(), config.lifetime) else {
        return;
    };
    let _ = run_tmux(&tmux_executable, &config, &["source-file", &file], None, DEFAULT_TMUX_TIMEOUT_MS, None);
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn tmux_deliver_goal(
    tmux_executable: String,
    config: TmuxConfig,
    session_name: String,
    goal: String,
    cancel: Option<Arc<CommandCancelToken>>,
) -> Result<(), TmuxError> {
    let paste = goal.contains('\n') || goal.contains('\r');
    deliver(&tmux_executable, &config, &session_name, goal, paste, cancel)
}

/// Writes raw bytes to the agent, as its terminal would for keys a person pressed.
pub fn tmux_send_bytes(exe: &str, config: &TmuxConfig, session_name: &str, bytes: &[u8]) -> Result<(), TmuxError> {
    // Chunked, because every byte is its own argument.
    for chunk in bytes.chunks(2048) {
        let hex: Vec<String> = chunk.iter().map(|byte| format!("{byte:02x}")).collect();
        let mut args = vec!["send-keys", "-t", session_name, "-H"];
        args.extend(hex.iter().map(String::as_str));
        run_tmux_checked(exe, config, "send-keys", &args, None, &CommandCancelToken::new())?;
    }
    Ok(())
}

/// Submits text as one bracketed paste whatever it contains. In Pi's composer,
/// typed text can open a completion menu (`@README`), which then takes the Enter.
pub fn tmux_paste_goal(exe: &str, config: &TmuxConfig, session_name: &str, goal: &str) -> Result<(), TmuxError> {
    deliver(exe, config, session_name, goal.to_string(), true, None)
}

fn deliver(
    tmux_executable: &str,
    config: &TmuxConfig,
    session_name: &str,
    goal: String,
    paste: bool,
    cancel: Option<Arc<CommandCancelToken>>,
) -> Result<(), TmuxError> {
    let cancel = cancel.unwrap_or_else(CommandCancelToken::new);
    wait_for_pane_to_stabilize(tmux_executable, config, session_name, &cancel)?;

    if paste {
        let buffer = format!("flotilla-paste-{}", Uuid::new_v4());
        run_tmux_checked(tmux_executable, config, "load-buffer", &["load-buffer", "-b", &buffer, "-"], Some(goal.into_bytes()), &cancel)?;
        run_tmux_checked(tmux_executable, config, "paste-buffer", &["paste-buffer", "-p", "-d", "-b", &buffer, "-t", session_name], None, &cancel)?;
    } else {
        run_tmux_checked(tmux_executable, config, "send-keys", &["send-keys", "-t", session_name, "-l", &goal], None, &cancel)?;
    }

    sleep_cancellable(Duration::from_millis(SUBMIT_SETTLE_DELAY_MS), &cancel)?;
    run_tmux_checked(tmux_executable, config, "send-keys", &["send-keys", "-t", session_name, "Enter"], None, &cancel)
}

fn run_tmux_checked(
    exe: &str,
    config: &TmuxConfig,
    label: &str,
    args: &[&str],
    stdin: Option<Vec<u8>>,
    cancel: &Arc<CommandCancelToken>,
) -> Result<(), TmuxError> {
    if cancel.is_cancelled() { return Err(TmuxError::Cancelled); }
    match run_tmux(exe, config, args, stdin, DEFAULT_TMUX_TIMEOUT_MS, Some(cancel.clone())) {
        Ok(out) if out.exit_code == 0 => Ok(()),
        Ok(out) => Err(TmuxError::CommandFailed { command: label.into(), exit_code: out.exit_code }),
        Err(CommandError::Cancelled) => Err(TmuxError::Cancelled),
        Err(_) => Err(TmuxError::CommandFailed { command: label.into(), exit_code: -1 }),
    }
}

fn sleep_cancellable(dur: Duration, cancel: &CommandCancelToken) -> Result<(), TmuxError> {
    let end = Instant::now() + dur;
    while Instant::now() < end {
        if cancel.is_cancelled() { return Err(TmuxError::Cancelled); }
        std::thread::sleep(Duration::from_millis(25).min(end.saturating_duration_since(Instant::now())));
    }
    if cancel.is_cancelled() { Err(TmuxError::Cancelled) } else { Ok(()) }
}

fn wait_for_pane_to_stabilize(
    exe: &str,
    config: &TmuxConfig,
    session_name: &str,
    cancel: &Arc<CommandCancelToken>,
) -> Result<(), TmuxError> {
    let deadline = Instant::now() + Duration::from_secs(6);
    let mut previous: Option<String> = None;
    let mut streak = 0u8;
    while Instant::now() < deadline {
        if cancel.is_cancelled() { return Err(TmuxError::Cancelled); }
        if let Some(cur) = capture_pane(exe, config, session_name, Some(cancel.clone())) {
            if STABILIZATION_MARKERS.iter().any(|m| cur.contains(m)) {
                return Ok(());
            }
            if previous.as_deref() == Some(cur.as_str()) {
                streak += 1;
                if streak >= 3 { return Ok(()); }
            } else {
                streak = 0;
            }
            previous = Some(cur);
        }
        sleep_cancellable(Duration::from_millis(100), cancel)?;
    }
    Ok(())
}

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct TmuxSupervisor {
    config: TmuxConfig,
    child: Mutex<Option<Child>>,
    operation: Mutex<()>,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl TmuxSupervisor {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn new(config: TmuxConfig) -> Self {
        Self { config, child: Mutex::new(None), operation: Mutex::new(()) }
    }

    pub fn ensure_running(&self, tmux_executable: String) -> TmuxEnsureResult {
        let _operation = self.operation.lock().unwrap();
        {
            let mut guard = self.child.lock().unwrap();
            if let Some(child) = guard.as_mut() {
                if matches!(child.try_wait(), Ok(None)) {
                    return TmuxEnsureResult { status: TmuxEnsureStatus::RunningUnderFlotilla, orphan_warning: None };
                }
                *guard = None;
            }
        }

        if let Some(pid) = tmux_server_pid(tmux_executable.clone(), self.config.clone()) {
            if self.config.lifetime == TmuxServerLifetime::Daemon
                || parent_pid(pid) == Some(std::process::id() as i32)
            {
                return TmuxEnsureResult { status: TmuxEnsureStatus::RunningUnderFlotilla, orphan_warning: None };
            }
            let warning = format!(
                "An older Flotilla tmux server is still running outside this app. \
                 Sessions under Documents, Desktop, Downloads, or iCloud Drive may fail until you \
                 quit Flotilla, run `tmux -L {} kill-server` in Terminal, and reopen Flotilla.",
                self.config.socket_name
            );
            return TmuxEnsureResult { status: TmuxEnsureStatus::ReusingOrphanedServer, orphan_warning: Some(warning) };
        }

        let started = match self.config.lifetime {
            TmuxServerLifetime::OwnedChild => self.start_non_daemon(&tmux_executable),
            TmuxServerLifetime::Daemon => self.start_daemon(&tmux_executable),
        };
        if !started && !self.config.fallback_if_unavailable {
            return TmuxEnsureResult { status: TmuxEnsureStatus::Unavailable, orphan_warning: None };
        }
        TmuxEnsureResult { status: TmuxEnsureStatus::RunningUnderFlotilla, orphan_warning: None }
    }

    pub fn shutdown(&self) {
        let _operation = self.operation.lock().unwrap();
        let Some(mut child) = self.child.lock().unwrap().take() else { return; };
        if !matches!(child.try_wait(), Ok(None)) { return; }
        #[cfg(unix)]
        unsafe { libc::kill(child.id() as i32, libc::SIGTERM); }
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if !matches!(child.try_wait(), Ok(None)) { return; }
            std::thread::sleep(Duration::from_millis(25));
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl TmuxSupervisor {
    fn start_non_daemon(&self, tmux_executable: &str) -> bool {
        let conf = write_tmux_configuration_file(self.config.support_dir.clone(), self.config.lifetime);
        let mut cmd = Command::new(tmux_executable);
        cmd.args(["-L", &self.config.socket_name]);
        if let Some(ref c) = conf {
            cmd.args(["-f", c]);
        }
        cmd.arg("-D")
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(ref tmp) = self.config.tmux_tmp_dir {
            cmd.env("TMUX_TMPDIR", tmp);
        }
        for (k, _) in std::env::vars() {
            if is_blocked_env_key(&k) { cmd.env_remove(&k); }
        }
        super::command::clear_inherited_signal_mask(&mut cmd);
        let Ok(mut child) = cmd.spawn() else { return false; };
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if !matches!(child.try_wait(), Ok(None)) { return false; }
            if tmux_server_pid(tmux_executable.into(), self.config.clone()) == Some(child.id() as i32) {
                *self.child.lock().unwrap() = Some(child);
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
        let _ = child.wait();
        false
    }

    fn start_daemon(&self, tmux_executable: &str) -> bool {
        let conf = write_tmux_configuration_file(self.config.support_dir.clone(), self.config.lifetime);
        let ok = match conf {
            Some(ref c) => run_tmux(tmux_executable, &self.config, &["-f", c, "start-server"], None, DEFAULT_TMUX_TIMEOUT_MS, None),
            None => run_tmux(tmux_executable, &self.config, &["start-server"], None, DEFAULT_TMUX_TIMEOUT_MS, None),
        };
        ok.is_ok_and(|o| o.exit_code == 0)
    }
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parent_pid(pid: i32) -> Option<i32> {
    #[cfg(target_os = "macos")]
    {
        #[repr(C)]
        struct ProcBsdShortInfo {
            pbsi_pid: u32,
            pbsi_ppid: u32,
            _rest: [u8; 56],
        }
        unsafe extern "C" {
            fn proc_pidinfo(
                pid: i32,
                flavor: i32,
                arg: u64,
                buffer: *mut u8,
                buffersize: i32,
            ) -> i32;
        }
        const PROC_PIDT_SHORTBSDINFO: i32 = 13;
        let mut info: ProcBsdShortInfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<ProcBsdShortInfo>() as i32;
        let written = unsafe {
            proc_pidinfo(pid, PROC_PIDT_SHORTBSDINFO, 0, (&mut info as *mut ProcBsdShortInfo).cast(), size)
        };
        if written == size { Some(info.pbsi_ppid as i32) } else { None }
    }
    #[cfg(target_os = "linux")]
    {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let rparen = stat.rfind(')')?;
        let after = stat.get(rparen + 2..)?;
        after.split_whitespace().nth(1)?.parse::<i32>().ok()
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = pid;
        None
    }
}
