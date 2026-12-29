//! Launch changes that give the iPhone companion a control endpoint beside an
//! agent's TUI. Twin of the Mac's `CompanionRuntimeLaunch`.
//!
//! Only applied while `SessionRuntimeConfig::companion_runtimes` is on, so a
//! user without the companion runs the plain CLIs.

use std::collections::HashMap;
use std::fs;
use std::net::TcpListener;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::lifecycle::now_unix_ms;
use crate::domain::AgentKind;

/// Where a running agent can be controlled. Local-only; never sent to a phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeDescriptor {
    pub agent: AgentKind,
    /// Codex: a Unix socket. OpenCode: a loopback URL. Antigravity: a log file.
    pub endpoint: String,
    pub password: Option<String>,
    pub created_at_unix_ms: i64,
}

fn directory(support: &Path) -> PathBuf {
    support.join("companion-runtimes")
}

fn descriptor_path(session_id: &str, support: &Path) -> PathBuf {
    directory(support).join(format!("{session_id}.json"))
}

impl RuntimeDescriptor {
    pub fn read(session_id: &str, support: &Path) -> Option<Self> {
        let value: Value =
            serde_json::from_slice(&fs::read(descriptor_path(session_id, support)).ok()?).ok()?;
        let agent = value["agent"].as_str()?;
        Some(Self {
            agent: AgentKind::ALL.into_iter().find(|a| a.case_name() == agent)?,
            endpoint: value["endpoint"].as_str()?.into(),
            password: value["password"].as_str().map(Into::into),
            created_at_unix_ms: value["createdAt"].as_i64()?,
        })
    }

    fn write(&self, session_id: &str, support: &Path) -> Result<(), String> {
        let value = json!({
            "agent": self.agent.case_name(),
            "endpoint": self.endpoint,
            "password": self.password,
            "createdAt": self.created_at_unix_ms,
        });
        write_private(&descriptor_path(session_id, support), value.to_string().as_bytes(), 0o600)
    }
}

/// Removes a session's descriptor, wrapper and logs.
pub fn cleanup(session_id: &str, support: &Path) {
    if let Some(descriptor) = RuntimeDescriptor::read(session_id, support) {
        if descriptor.agent == AgentKind::CodexCli {
            let _ = fs::remove_file(&descriptor.endpoint);
        }
    }
    for suffix in ["json", "codex.sh", "codex.sh.log", "agy.log"] {
        let _ = fs::remove_file(directory(support).join(format!("{session_id}.{suffix}")));
    }
}

/// Written under a private name first, so a secret is never briefly readable.
fn write_private(path: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    let temporary = path.with_extension(format!("tmp-{}", uuid::Uuid::new_v4()));
    let result = (|| {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&temporary)?;
        file.write_all(bytes)?;
        fs::rename(&temporary, path)
    })();
    result.map_err(|error| {
        let _ = fs::remove_file(&temporary);
        format!("{}: {error}", path.display())
    })
}

/// A directory only this user can enter. `/tmp` is shared, so one that somebody
/// else made there first is refused.
fn private_directory(path: &Path) -> Result<(), String> {
    match fs::DirBuilder::new().recursive(true).mode(0o700).create(path) {
        Ok(()) => {}
        Err(error) => return Err(format!("{}: {error}", path.display())),
    }
    let metadata = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !metadata.is_dir() || metadata.uid() != unsafe { libc::getuid() } {
        return Err(format!("{} belongs to another user", path.display()));
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())
}

/// Short, because a socket path is limited to about 100 bytes.
fn codex_socket_directory(environment: &HashMap<String, String>) -> PathBuf {
    environment
        .get("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute() && path.is_dir() && path.as_os_str().len() < 48)
        .map(|path| path.join("flotilla-cx"))
        .unwrap_or_else(|| format!("/tmp/flotilla-cx-{}", unsafe { libc::getuid() }).into())
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// Rewrites a launch so the agent's control endpoint starts with its TUI, and
/// returns the executable to run.
pub(crate) fn prepare(
    agent: AgentKind,
    session_id: &str,
    executable: String,
    binary_name: &str,
    arguments: &mut Vec<String>,
    environment: &mut HashMap<String, String>,
    support: &Path,
) -> Result<String, String> {
    // A custom wrapper may not accept the CLI's own flags.
    if Path::new(&executable).file_name().and_then(|n| n.to_str()) != Some(binary_name) {
        cleanup(session_id, support);
        return Ok(executable);
    }
    let directory = directory(support);
    private_directory(&directory)?;
    let mut launched = executable.clone();
    let (endpoint, password) = match agent {
        AgentKind::CodexCli => {
            let sockets = codex_socket_directory(environment);
            private_directory(&sockets)?;
            let endpoint = sockets.join(format!("{session_id}.sock")).to_string_lossy().into_owned();
            environment.insert("FLOTILLA_CODEX_REMOTE".into(), "1".into());
            let mut server = vec![
                executable.clone(),
                "app-server".into(),
                "--listen".into(),
                format!("unix://{endpoint}"),
            ];
            let mut index = 0;
            while index < arguments.len() {
                if ["-c", "--config", "--enable", "--disable"].contains(&arguments[index].as_str())
                    && index + 1 < arguments.len()
                {
                    server.extend_from_slice(&arguments[index..index + 2]);
                    index += 2;
                } else {
                    index += 1;
                }
            }
            arguments.extend(["--remote".into(), format!("unix://{endpoint}")]);
            let join = |words: &[String]| {
                words.iter().map(|word| quote(word)).collect::<Vec<_>>().join(" ")
            };
            let mut client = vec![executable];
            client.append(arguments);
            let wrapper = directory.join(format!("{session_id}.codex.sh"));
            let wrapper_text = wrapper.to_string_lossy().into_owned();
            // Both processes are children of the pane: reattaching leaves them
            // intact, and killing the pane tears down the control server.
            let script = format!(
                r#"#!/bin/sh
rm -f {socket}
{server} >{log} 2>&1 &
server_pid=$!
trap "kill $server_pid 2>/dev/null" EXIT HUP INT TERM
i=0
while [ ! -S {socket} ]; do
    kill -0 $server_pid 2>/dev/null || exit 1
    i=$((i + 1)); [ $i -lt 100 ] || exit 1
    sleep 0.1
done
{client}
"#,
                socket = quote(&endpoint),
                server = join(&server),
                log = quote(&format!("{wrapper_text}.log")),
                client = join(&client),
            );
            write_private(&wrapper, script.as_bytes(), 0o700)?;
            *arguments = vec!["-c".into(), quote(&wrapper_text)];
            launched = "/bin/sh".into();
            (endpoint, None)
        }
        AgentKind::OpenCode => {
            let port = TcpListener::bind("127.0.0.1:0")
                .and_then(|listener| listener.local_addr())
                .map_err(|error| error.to_string())?
                .port();
            let password = format!("{}{}", uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
            arguments.extend(
                ["--hostname", "127.0.0.1", "--port", &port.to_string()].map(String::from),
            );
            environment.insert("OPENCODE_SERVER_USERNAME".into(), "opencode".into());
            environment.insert("OPENCODE_SERVER_PASSWORD".into(), password.clone());
            let mut config = environment
                .get("OPENCODE_CONFIG_CONTENT")
                .and_then(|text| serde_json::from_str::<Map<String, Value>>(text).ok())
                .unwrap_or_default();
            config.insert("autoupdate".into(), Value::Bool(false));
            environment.insert("OPENCODE_CONFIG_CONTENT".into(), Value::Object(config).to_string());
            (format!("http://127.0.0.1:{port}"), Some(password))
        }
        AgentKind::Antigravity => {
            let log = directory.join(format!("{session_id}.agy.log"));
            let _ = fs::remove_file(&log);
            let log = log.to_string_lossy().into_owned();
            arguments.extend(["--log-file".into(), log.clone()]);
            (log, None)
        }
        AgentKind::ClaudeCode | AgentKind::CursorAgent | AgentKind::Pi => {
            cleanup(session_id, support);
            return Ok(executable);
        }
    };
    RuntimeDescriptor { agent, endpoint, password, created_at_unix_ms: now_unix_ms() }
        .write(session_id, support)?;
    Ok(launched)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(agent: AgentKind, exe: &str, binary: &str, args: &[&str]) -> (String, Vec<String>, HashMap<String, String>, PathBuf) {
        let support = std::env::temp_dir().join(format!("fc-{}", uuid::Uuid::new_v4()));
        let mut args = args.iter().map(|a| a.to_string()).collect();
        let mut env = HashMap::new();
        let exe = prepare(agent, "s1", exe.into(), binary, &mut args, &mut env, &support).unwrap();
        (exe, args, env, support)
    }

    #[test]
    fn codex_runs_an_app_server_with_the_same_config() {
        let (exe, args, env, support) =
            run(AgentKind::CodexCli, "/usr/bin/codex", "codex", &["--config", "a='b'", "--model", "m", "it's"]);
        assert_eq!((exe.as_str(), args[0].as_str()), ("/bin/sh", "-c"));
        assert_eq!(env["FLOTILLA_CODEX_REMOTE"], "1");
        let script = fs::read_to_string(support.join("companion-runtimes/s1.codex.sh")).unwrap();
        assert!(script.contains(r"'app-server' '--listen'"));
        assert_eq!(script.matches(r"'--config' 'a='\''b'\'''").count(), 2, "{script}");
        assert!(script.contains(r"'it'\''s' '--remote'"));
        let descriptor = RuntimeDescriptor::read("s1", &support).unwrap();
        assert!(script.contains(&descriptor.endpoint));
        let mode = fs::metadata(support.join("companion-runtimes/s1.json")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        cleanup("s1", &support);
        assert!(RuntimeDescriptor::read("s1", &support).is_none());
        let _ = fs::remove_dir_all(support);
    }

    #[test]
    fn a_custom_wrapper_and_claude_launch_unchanged() {
        for (agent, exe, binary) in [
            (AgentKind::OpenCode, "/opt/my-wrapper", "opencode"),
            (AgentKind::ClaudeCode, "claude", "claude"),
        ] {
            let (launched, args, env, support) = run(agent, exe, binary, &["x"]);
            assert_eq!((launched.as_str(), args.len(), env.len()), (exe, 1, 0));
            assert!(RuntimeDescriptor::read("s1", &support).is_none());
            let _ = fs::remove_dir_all(support);
        }
    }
}
