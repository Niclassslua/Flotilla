//! Provider hook configuration: launch arguments, wrapper scripts, shared-file merges, and B11/B21/B22-safe prep.

use crate::domain::AgentKind;
use crate::hooks::events::{file_identity_of, HookTailStart};
use serde_json::{json, Map, Value};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const EVENT_FILE_ENV_KEY: &str = "FLOTILLA_HOOK_EVENT_FILE";
pub const DISPLAY_FILE_SUFFIX: &str = ".display";
pub const CURSOR_FOLLOWUP_SUFFIX: &str = ".followup";
pub const ANTIGRAVITY_QUEUE_SUFFIX: &str = ".queue";
const ANTIGRAVITY_GROUP_KEY: &str = "flotilla-status";

static SHARED_CONFIG_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct HookGlobalConfigPaths {
    pub antigravity_global_hooks_file: Option<String>,
    pub cursor_global_hooks_file: Option<String>,
    pub opencode_global_plugins_dir: Option<String>,
}

impl Default for HookGlobalConfigPaths {
    fn default() -> Self {
        Self { antigravity_global_hooks_file: None, cursor_global_hooks_file: None, opencode_global_plugins_dir: None }
    }
}

impl HookGlobalConfigPaths {
    fn antigravity_file(&self) -> PathBuf {
        self.antigravity_global_hooks_file
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".gemini/config/hooks.json"))
    }

    fn cursor_file(&self) -> PathBuf {
        self.cursor_global_hooks_file
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".cursor/hooks.json"))
    }

    fn opencode_plugins_dir(&self) -> PathBuf {
        self.opencode_global_plugins_dir
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::var_os("XDG_CONFIG_HOME")
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home_dir().join(".config"))
                    .join("opencode/plugins")
            })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct PrepareHooksResult {
    pub ok: bool,
    pub tail_start: HookTailStart,
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"))
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn supports_hooks(_agent: AgentKind) -> bool {
    true
}

pub fn event_file_path(session_id: &str, support_dir: &Path) -> PathBuf {
    support_dir.join("hooks").join(format!("{session_id}.jsonl"))
}

const PI_EXTENSION: &str = include_str!("../../assets/flotilla-pi.ts");

fn pi_extension_path(support_dir: &Path) -> PathBuf {
    support_dir.join("hooks/flotilla-pi.ts")
}

pub fn display_file_path(session_id: &str, support_dir: &Path) -> PathBuf {
    PathBuf::from(format!("{}{DISPLAY_FILE_SUFFIX}", event_file_path(session_id, support_dir).display()))
}

pub fn companion_socket_path(support_dir: &Path) -> PathBuf {
    support_dir.join("companion.sock")
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn hook_event_file_path(session_id: String, support_directory: String) -> String {
    event_file_path(&session_id, Path::new(&support_directory)).to_string_lossy().into_owned()
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn hook_display_file_path(session_id: String, support_directory: String) -> String {
    display_file_path(&session_id, Path::new(&support_directory)).to_string_lossy().into_owned()
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn hook_companion_socket_path(support_directory: String) -> String {
    companion_socket_path(Path::new(&support_directory)).to_string_lossy().into_owned()
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn cleanup_session_hook_files(session_id: String, support_directory: String) {
    let support = Path::new(&support_directory);
    let event = event_file_path(&session_id, support);
    let _ = fs::remove_file(&event);
    let _ = fs::remove_file(format!("{}{CURSOR_FOLLOWUP_SUFFIX}", event.display()));
    let _ = fs::remove_file(format!("{}{ANTIGRAVITY_QUEUE_SUFFIX}", event.display()));
    let _ = fs::remove_file(display_file_path(&session_id, support));
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn hook_launch_arguments(agent: AgentKind, support_directory: String) -> Vec<String> {
    launch_arguments_for(agent, Path::new(&support_directory))
}

pub fn launch_arguments_for(agent: AgentKind, support_dir: &Path) -> Vec<String> {
    match agent {
        AgentKind::ClaudeCode => {
            let cmd = claude_append_command("");
            let display_cmd = claude_append_command(DISPLAY_FILE_SUFFIX);
            let perm_cmd = claude_permission_command(&companion_socket_path(support_dir));
            let hook_group = json!([{"hooks": [{"type": "command", "command": cmd, "async": true}]}]);
            let mut hooks = Map::new();
            hooks.insert("PreToolUse".into(), json!([{"matcher": "AskUserQuestion|ExitPlanMode", "hooks": [{"type": "command", "command": cmd, "async": true}]}]));
            hooks.insert("PermissionRequest".into(), json!([{"hooks": [{"type": "command", "command": perm_cmd, "timeout": 86_400}]}]));
            hooks.insert("MessageDisplay".into(), json!([{"hooks": [{"type": "command", "command": display_cmd, "async": true}]}]));
            for ev in [
                "SessionStart", "UserPromptSubmit", "PostToolUse", "PostToolUseFailure",
                "PermissionDenied", "Notification", "Stop", "StopFailure",
                "PreCompact", "PostCompact", "SubagentStart",
            ] {
                hooks.insert(ev.into(), hook_group.clone());
            }
            let settings = json!({ "hooks": hooks });
            vec!["--settings".into(), settings.to_string()]
        }
        AgentKind::CodexCli => {
            let script = support_dir.join("hooks/flotilla-codex.sh");
            let quoted_script = shell_quote(&script.to_string_lossy());
            let cmd_lit = serde_json::to_string(&quoted_script).unwrap_or_else(|_| "\"\"".into());
            let perm_lit = serde_json::to_string(&format!("{quoted_script} PermissionRequest")).unwrap_or_else(|_| "\"\"".into());
            let group = format!("[{{matcher=\"\",hooks=[{{type=\"command\",command={cmd_lit}}}]}}]");
            let perm_group = format!("[{{matcher=\"\",hooks=[{{type=\"command\",command={perm_lit},timeout=86400}}]}}]");
            let mut args = vec![
                "--config".into(), "features.hooks=true".into(),
                "--config".into(), format!("hooks.PreToolUse={group}"),
                "--config".into(), format!("hooks.PermissionRequest={perm_group}"),
                "--config".into(), format!("hooks.PostToolUse={group}"),
                "--config".into(), format!("hooks.Stop={group}"),
            ];
            for ev in ["UserPromptSubmit", "SessionStart", "Interrupt", "PreCompact", "PostCompact", "SubagentStart", "SubagentStop"] {
                args.push("--config".into());
                args.push(format!("hooks.{ev}={group}"));
            }
            args
        }
        AgentKind::Pi => vec!["--extension".into(), pi_extension_path(support_dir).to_string_lossy().into_owned()],
        AgentKind::OpenCode | AgentKind::Antigravity | AgentKind::CursorAgent => Vec::new(),
    }
}

/// Atomic single-write JSONL append via `flock(LOCK_EX)` (fixes B21).
fn claude_append_command(suffix: &str) -> String {
    format!(
        r#"event_file="${{FLOTILLA_HOOK_EVENT_FILE:-}}"; [ -n "$event_file" ] || exit 0; /usr/bin/python3 -I -c 'import fcntl,os,sys; d=sys.stdin.buffer.read().strip(); d or sys.exit(0); d=b" ".join(d.splitlines()) if b"\n" in d else d; fd=os.open(sys.argv[1],os.O_WRONLY|os.O_CREAT|os.O_APPEND,0o644); fcntl.flock(fd,fcntl.LOCK_EX); mv=memoryview(d+b"\n");
while mv: mv=mv[os.write(fd,mv):]
os.close(fd)' "$event_file{suffix}""#
    )
}

fn claude_permission_command(socket_path: &Path) -> String {
    let sock = shell_quote(&socket_path.to_string_lossy());
    format!(
        r#"event_file="${{FLOTILLA_HOOK_EVENT_FILE:-}}"; [ -n "$event_file" ] || exit 0; /usr/bin/python3 -I -c 'import fcntl,os,socket,sys; raw=sys.stdin.buffer.read().strip(); ef=sys.argv[1]; sp=sys.argv[2]
if raw:
 d=b" ".join(raw.splitlines()) if b"\n" in raw else raw
 fd=os.open(ef,os.O_WRONLY|os.O_CREAT|os.O_APPEND,0o644); fcntl.flock(fd,fcntl.LOCK_EX); mv=memoryview(d+b"\n")
 while mv: mv=mv[os.write(fd,mv):]
 os.close(fd)
if os.path.exists(sp):
 try:
  s=socket.socket(socket.AF_UNIX,socket.SOCK_STREAM); s.connect(sp); s.sendall(ef.encode()+b"\n"+raw+b"\n"); s.shutdown(socket.SHUT_WR)
  while True:
   c=s.recv(4096)
   if not c: break
   sys.stdout.buffer.write(c)
  s.close()
 except OSError: pass' "$event_file" {sock}"#
    )
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn prepare_hooks(
    agent: AgentKind,
    session_id: String,
    working_directory: String,
    support_directory: String,
    paths: HookGlobalConfigPaths,
    reattaching: bool,
) -> PrepareHooksResult {
    prepare_hooks_impl(
        agent,
        &session_id,
        Path::new(&working_directory),
        Path::new(&support_directory),
        &paths,
        reattaching,
    )
}

pub fn prepare_hooks_impl(
    agent: AgentKind,
    session_id: &str,
    working_dir: &Path,
    support_dir: &Path,
    paths: &HookGlobalConfigPaths,
    reattaching: bool,
) -> PrepareHooksResult {
    let event_file = event_file_path(session_id, support_dir);
    if fs::create_dir_all(support_dir.join("hooks")).is_err() {
        return PrepareHooksResult::default();
    }

    let tail_start = if reattaching {
        // B11: live pane reattach preserves existing event/display/queue files and starts from current EOF.
        let offset = fs::metadata(&event_file).map(|m| m.len()).unwrap_or(0);
        HookTailStart { offset, file_identity: file_identity_of(&event_file) }
    } else {
        if write_atomic(&event_file, b"", false).is_err() {
            return PrepareHooksResult::default();
        }
        let _ = fs::remove_file(format!("{}{CURSOR_FOLLOWUP_SUFFIX}", event_file.display()));
        let _ = fs::remove_file(format!("{}{ANTIGRAVITY_QUEUE_SUFFIX}", event_file.display()));
        if agent == AgentKind::ClaudeCode {
            let _ = write_atomic(&display_file_path(session_id, support_dir), b"", false);
        }
        HookTailStart { offset: 0, file_identity: file_identity_of(&event_file) }
    };

    let ok = match agent {
        AgentKind::ClaudeCode => {
            let _ = remove_legacy_claude_hook_groups(working_dir);
            true
        }
        AgentKind::Antigravity => configure_antigravity(working_dir, support_dir, &paths.antigravity_file()),
        AgentKind::CodexCli => configure_codex(support_dir),
        AgentKind::OpenCode => configure_opencode(working_dir, &paths.opencode_plugins_dir()),
        AgentKind::CursorAgent => configure_cursor(working_dir, support_dir, &paths.cursor_file()),
        // Loaded per process with `--extension`; Pi's own settings stay untouched.
        AgentKind::Pi => write_atomic(&pi_extension_path(support_dir), PI_EXTENSION.as_bytes(), false).is_ok(),
    };
    PrepareHooksResult { ok, tail_start }
}

fn configure_antigravity(working_dir: &Path, support_dir: &Path, global_file: &Path) -> bool {
    let script = support_dir.join("hooks/flotilla-antigravity.sh");
    if write_atomic(&script, ANTIGRAVITY_WRAPPER.as_bytes(), true).is_err() {
        return false;
    }
    let group_cmd = |ev: &str| {
        json!({
            "type": "command",
            "command": format!(r#"event_file="${{FLOTILLA_HOOK_EVENT_FILE:-}}"; [ -n "$event_file" ] || exit 0; wrapper="$(dirname "$event_file")/flotilla-antigravity.sh"; [ -x "$wrapper" ] || exit 0; exec "$wrapper" {ev}"#),
            "timeout": 10
        })
    };
    let group = json!({
        "PreToolUse": [{"matcher": "*", "hooks": [group_cmd("PreToolUse")]}],
        "PostToolUse": [{"matcher": "*", "hooks": [group_cmd("PostToolUse")]}],
        "PreInvocation": [group_cmd("PreInvocation")],
        "Stop": [group_cmd("Stop")]
    });
    let merged = with_shared_config_lock(support_dir, || {
        let mut root = load_json_object(global_file)?;
        root.insert(ANTIGRAVITY_GROUP_KEY.into(), group);
        write_json_object(&Value::Object(root), global_file)
    });
    if merged.is_err() {
        return false;
    }
    let _ = with_shared_config_lock(support_dir, || {
        let legacy = working_dir.join(".agents/hooks.json");
        if let Ok(mut root) = load_json_object(&legacy) {
            if root.remove(ANTIGRAVITY_GROUP_KEY).is_some() {
                if root.is_empty() {
                    let _ = fs::remove_file(&legacy);
                } else {
                    let _ = write_json_object(&Value::Object(root), &legacy);
                }
            }
        }
        Ok(())
    });
    true
}

fn configure_codex(support_dir: &Path) -> bool {
    let script = support_dir.join("hooks/flotilla-codex.sh");
    let sock = shell_quote(&companion_socket_path(support_dir).to_string_lossy());
    let contents = format!(
        r#"#!/bin/sh
event_file="${{FLOTILLA_HOOK_EVENT_FILE:-}}"
[ -n "$event_file" ] || exit 0
/usr/bin/python3 -I -c 'import fcntl,os,socket,sys
raw=sys.stdin.buffer.read().strip()
ef=sys.argv[1]; arg1=sys.argv[2]; remote=sys.argv[3]; sp=sys.argv[4]
if raw:
 d=b" ".join(raw.splitlines()) if b"\n" in raw else raw
 fd=os.open(ef,os.O_WRONLY|os.O_CREAT|os.O_APPEND,0o644); fcntl.flock(fd,fcntl.LOCK_EX); mv=memoryview(d+b"\n")
 while mv: mv=mv[os.write(fd,mv):]
 os.close(fd)
if arg1=="PermissionRequest" and remote!="1" and os.path.exists(sp):
 try:
  s=socket.socket(socket.AF_UNIX,socket.SOCK_STREAM); s.connect(sp)
  s.sendall(ef.encode()+b"\n"+b"{{\"flotilla_provider\":\"codex\",\"request\":"+raw+b"}}\n"); s.shutdown(socket.SHUT_WR)
  while True:
   c=s.recv(4096)
   if not c: break
   sys.stdout.buffer.write(c)
  s.close()
 except OSError: pass' "$event_file" "${{1:-}}" "${{FLOTILLA_CODEX_REMOTE:-}}" {sock}
"#
    );
    write_atomic(&script, contents.as_bytes(), true).is_ok()
}

fn configure_opencode(working_dir: &Path, plugins_dir: &Path) -> bool {
    let plugin = plugins_dir.join("flotilla-status.js");
    if write_atomic(&plugin, OPENCODE_PLUGIN.as_bytes(), false).is_err() {
        return false;
    }
    remove_legacy_opencode_project_plugins(working_dir);
    true
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn remove_legacy_opencode_project_plugins_ffi(working_directory: String) {
    remove_legacy_opencode_project_plugins(Path::new(&working_directory));
}

pub fn remove_legacy_opencode_project_plugins(working_dir: &Path) {
    let dir = working_dir.join(".opencode/plugins");
    let Ok(entries) = fs::read_dir(&dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == "flotilla-status.js" || (name.starts_with("flotilla-status-") && name.ends_with(".js")) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

const CURSOR_EVENTS: &[&str] = &[
    "beforeSubmitPrompt", "preToolUse", "beforeShellExecution", "beforeMCPExecution",
    "postToolUse", "postToolUseFailure", "afterShellExecution", "afterFileEdit",
    "afterAgentThought", "afterAgentResponse", "subagentStart", "preCompact", "sessionEnd", "stop",
];

fn configure_cursor(working_dir: &Path, support_dir: &Path, global_file: &Path) -> bool {
    let script = support_dir.join("hooks/flotilla-cursor.sh");
    if write_atomic(&script, CURSOR_WRAPPER.as_bytes(), true).is_err() {
        return false;
    }
    let _ = fs::remove_file(support_dir.join("hooks/flotilla-cursor-bridge.py"));
    let entry = json!({
        "command": r#"event_file="${FLOTILLA_HOOK_EVENT_FILE:-}"; [ -n "$event_file" ] || exit 0; wrapper="$(dirname "$event_file")/flotilla-cursor.sh"; [ -x "$wrapper" ] || exit 0; exec "$wrapper""#,
        "timeout": 30
    });
    let merged = with_shared_config_lock(support_dir, || {
        let mut root = load_json_object(global_file)?;
        if !root.contains_key("version") {
            root.insert("version".into(), json!(1));
        }
        let existing_hooks = root.get("hooks").and_then(Value::as_object).cloned().unwrap_or_default();
        let mut hooks = without_flotilla_cursor_entries(&existing_hooks);
        for ev in CURSOR_EVENTS {
            let mut list = hooks.get(*ev).and_then(Value::as_array).cloned().unwrap_or_default();
            list.push(entry.clone());
            hooks.insert((*ev).into(), Value::Array(list));
        }
        root.insert("hooks".into(), Value::Object(hooks));
        write_json_object(&Value::Object(root), global_file)
    });
    if merged.is_err() {
        return false;
    }
    let _ = with_shared_config_lock(support_dir, || {
        let legacy = working_dir.join(".cursor/hooks.json");
        if let Ok(mut root) = load_json_object(&legacy) {
            if let Some(existing_hooks) = root.get("hooks").and_then(Value::as_object).cloned() {
                let kept = without_flotilla_cursor_entries(&existing_hooks);
                if kept != existing_hooks {
                    let only_known_keys = root.keys().all(|k| k == "version" || k == "hooks");
                    if kept.is_empty() && only_known_keys {
                        let _ = fs::remove_file(&legacy);
                    } else {
                        root.insert("hooks".into(), Value::Object(kept));
                        let _ = write_json_object(&Value::Object(root), &legacy);
                    }
                }
            }
        }
        Ok(())
    });
    true
}

fn without_flotilla_cursor_entries(hooks: &Map<String, Value>) -> Map<String, Value> {
    let mut kept = Map::new();
    for (ev, val) in hooks {
        let Some(arr) = val.as_array() else {
            kept.insert(ev.clone(), val.clone());
            continue;
        };
        if !arr.iter().all(Value::is_object) {
            kept.insert(ev.clone(), val.clone());
            continue;
        }
        let others: Vec<Value> = arr.iter().filter(|item| {
            !item.get("command").and_then(Value::as_str).unwrap_or("").contains("flotilla-cursor.sh")
        }).cloned().collect();
        if !others.is_empty() {
            kept.insert(ev.clone(), Value::Array(others));
        }
    }
    kept
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn remove_legacy_claude_hook_groups_ffi(working_directory: String) -> bool {
    remove_legacy_claude_hook_groups(Path::new(&working_directory))
}

pub fn remove_legacy_claude_hook_groups(working_dir: &Path) -> bool {
    let settings_file = working_dir.join(".claude/settings.json");
    if !settings_file.exists() {
        return false;
    }
    let _guard = SHARED_CONFIG_LOCK.lock().unwrap();
    let Ok(bytes) = fs::read(&settings_file) else { return false };
    let Ok(Value::Object(mut settings)) = serde_json::from_slice::<Value>(&bytes) else { return false };
    let Some(hooks) = settings.get("hooks").and_then(Value::as_object).cloned() else { return false };

    let mut changed = false;
    let mut updated_hooks = hooks.clone();
    for (ev, val) in &hooks {
        let Some(groups) = val.as_array() else { continue };
        let filtered: Vec<Value> = groups.iter().filter_map(clean_claude_group).collect();
        if filtered.len() != groups.len() {
            changed = true;
            if filtered.is_empty() {
                updated_hooks.remove(ev);
            } else {
                updated_hooks.insert(ev.clone(), Value::Array(filtered));
            }
        }
    }
    if !changed {
        return false;
    }
    if updated_hooks.is_empty() {
        settings.remove("hooks");
    } else {
        settings.insert("hooks".into(), Value::Object(updated_hooks));
    }
    write_json_object(&Value::Object(settings), &settings_file).is_ok()
}

fn clean_claude_group(group: &Value) -> Option<Value> {
    let mut obj = group.as_object()?.clone();
    let Some(entries) = obj.get("hooks").and_then(Value::as_array) else { return Some(group.clone()) };
    let remaining: Vec<Value> = entries.iter().filter(|entry| {
        let Some(cmd) = entry.get("command").and_then(Value::as_str) else { return true };
        !is_legacy_claude_command(cmd)
    }).cloned().collect();
    if remaining.is_empty() {
        None
    } else {
        obj.insert("hooks".into(), Value::Array(remaining));
        Some(Value::Object(obj))
    }
}

fn is_legacy_claude_command(cmd: &str) -> bool {
    if cmd.contains(EVENT_FILE_ENV_KEY) || !cmd.contains("cat >>") || !cmd.contains("/hooks/") {
        return false;
    }
    // `<8>-<4>-<4>-<4>-<12>.jsonl`
    cmd.split("/hooks/").skip(1).any(|tail| {
        let bytes = tail.as_bytes();
        bytes.len() >= 42
            && &bytes[36..42] == b".jsonl"
            && [8usize, 13, 18, 23].iter().all(|&i| bytes[i] == b'-')
            && bytes[..36].iter().enumerate().all(|(i, b)| matches!(i, 8 | 13 | 18 | 23) || b.is_ascii_hexdigit())
    })
}

fn with_shared_config_lock<T>(support_dir: &Path, op: impl FnOnce() -> Result<T, ()>) -> Result<T, ()> {
    let _guard = SHARED_CONFIG_LOCK.lock().unwrap();
    let hooks_dir = support_dir.join("hooks");
    fs::create_dir_all(&hooks_dir).map_err(|_| ())?;
    let lock_path = hooks_dir.join("shared-config.lock");
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&lock_path).map_err(|_| ())?;
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        let fd = file.as_raw_fd();
        if unsafe { libc::lockf(fd, libc::F_LOCK, 0) } != 0 {
            return Err(());
        }
        let res = op();
        unsafe { libc::lockf(fd, libc::F_ULOCK, 0) };
        res
    }
    #[cfg(not(unix))]
    {
        let _ = file;
        op()
    }
}

fn load_json_object(path: &Path) -> Result<Map<String, Value>, ()> {
    if !path.exists() {
        return Ok(Map::new());
    }
    let bytes = fs::read(path).map_err(|_| ())?;
    match serde_json::from_slice::<Value>(&bytes).map_err(|_| ())? {
        Value::Object(map) => Ok(map),
        _ => Err(()),
    }
}

fn write_json_object(value: &Value, path: &Path) -> Result<(), ()> {
    let json = serde_json::to_string_pretty(value).map_err(|_| ())?;
    write_atomic(path, json.as_bytes(), false).map_err(|_| ())
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8], executable: bool) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_file_name(format!(
        ".{}.tmp-{}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("flotilla"),
        uuid::Uuid::new_v4()
    ));
    {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    if executable {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))?;
        }
    }
    fs::rename(&tmp, path)
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Fixes B21 & B22: parses/compacts stdin JSON (empty stdin -> `{}`, multi-line JSON -> single line) and appends under `flock`.
const ANTIGRAVITY_WRAPPER: &str = r#"#!/bin/sh
event="${1:-}"
event_file="${FLOTILLA_HOOK_EVENT_FILE:-}"
[ -n "$event_file" ] || exit 0
/usr/bin/python3 -I -c 'import fcntl,json,os,sys
event=sys.argv[1]; ef=sys.argv[2]; raw=sys.stdin.read().strip()
if not raw: payload={}
else:
 try: payload=json.loads(raw)
 except Exception: payload={"raw":raw}
line=(json.dumps({"event":event,"payload":payload},separators=(",",":"))+"\n").encode()
fd=os.open(ef,os.O_WRONLY|os.O_CREAT|os.O_APPEND,0o644); fcntl.flock(fd,fcntl.LOCK_EX); mv=memoryview(line)
while mv: mv=mv[os.write(fd,mv):]
os.close(fd)' "$event" "$event_file"
if [ "$event" = "PreInvocation" ] && [ -f "$event_file.queue" ]; then
    queue="$event_file.queue.$$"
    mv "$event_file.queue" "$queue" 2>/dev/null && cat "$queue" && rm -f "$queue"
fi
exit 0
"#;

const CURSOR_WRAPPER: &str = r#"#!/bin/sh
event_file="${FLOTILLA_HOOK_EVENT_FILE:-}"
[ -n "$event_file" ] || exit 0
/usr/bin/python3 -I -c 'import fcntl,json,os,sys
ef=sys.argv[1]; fallback=sys.argv[2]; raw=sys.stdin.read().strip()
try: payload=json.loads(raw) if raw else {}
except Exception: payload={"raw":raw}
event=(payload.get("hook_event_name") if isinstance(payload,dict) else None) or fallback
status=(payload.get("status") if isinstance(payload,dict) else None) or ""
line=(json.dumps({"flotilla_provider":"cursor","hook_event_name":event,"payload":payload},separators=(",",":"))+"\n").encode()
fd=os.open(ef,os.O_WRONLY|os.O_CREAT|os.O_APPEND,0o644); fcntl.flock(fd,fcntl.LOCK_EX); mv=memoryview(line)
while mv: mv=mv[os.write(fd,mv):]
os.close(fd)
queue=ef+".followup"
if event=="stop" and status=="completed" and os.path.isfile(queue) and os.path.getsize(queue)>0:
 taken=f"{queue}.{os.getpid()}"
 try:
  os.replace(queue,taken)
  with open(taken,"r",encoding="utf-8") as f: msg=f.read().strip()
  os.remove(taken)
  if msg: print(json.dumps({"followup_message":msg}))
 except OSError: pass' "$event_file" "${1:-unknown}"
exit 0
"#;

const OPENCODE_PLUGIN: &str = r#"import fs from "node:fs";
// Written by Flotilla. Records this OpenCode process's status for the
// Flotilla session that launched it; does nothing anywhere else.
const eventFile = process.env.FLOTILLA_HOOK_EVENT_FILE;
const subagentSessions = new Set();
function append(event, fields) {
  try { fs.appendFileSync(eventFile, JSON.stringify({ event, ...fields }) + "\n"); } catch {}
}
export const FlotillaStatus = async () => {
  if (!eventFile) return {};
  return {
    "tool.execute.before": async (input) => { append("tool.execute.before", { sessionID: input.sessionID, tool: input.tool }); },
    "tool.execute.after": async (input) => { append("tool.execute.after", { sessionID: input.sessionID, tool: input.tool }); },
    event: async ({ event }) => {
      const p = event.properties || {};
      switch (event.type) {
        case "session.created":
          if (p.info && p.info.parentID) { subagentSessions.add(p.info.id); return; }
          append(event.type, { sessionID: p.sessionID || (p.info && p.info.id) });
          return;
        case "session.status":
          if (subagentSessions.has(p.sessionID)) return;
          append(event.type, { sessionID: p.sessionID, status: p.status && p.status.type, attempt: p.status && p.status.attempt });
          return;
        case "session.idle":
        case "session.compacted":
          if (subagentSessions.has(p.sessionID)) return;
          append(event.type, { sessionID: p.sessionID });
          return;
        case "session.error":
          if (subagentSessions.has(p.sessionID)) return;
          append(event.type, { sessionID: p.sessionID, message: p.error && ((p.error.data && p.error.data.message) || p.error.name) });
          return;
        case "permission.asked":
        case "permission.v2.asked":
          append(event.type, { sessionID: p.sessionID, permission: p.permission || p.action, patterns: p.patterns || p.resources });
          return;
        case "permission.replied":
        case "permission.v2.replied":
        case "question.asked":
        case "question.v2.asked":
        case "question.replied":
        case "question.v2.replied":
        case "question.rejected":
        case "question.v2.rejected":
          append(event.type, { sessionID: p.sessionID });
          return;
      }
    },
  };
};
"#;
