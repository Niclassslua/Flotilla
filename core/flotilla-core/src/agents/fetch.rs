//! Live CLI model-catalog querying with timeouts and static fallbacks.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::descriptor::{agent_descriptor, ModelCatalogFormat};
use super::effort::effort_static_options;
use super::launch::augmented_path;
use super::models::{
    group_antigravity_models, group_cursor_models, model_display_name,
    parse_antigravity_model_entries, parse_claude_initialize_models, parse_codex_model_catalog,
    parse_cursor_model_list, parse_opencode_model_list, parse_opencode_verbose_model_list,
    static_antigravity_groups, static_cursor_groups, static_fallback_profiles,
    variant_effort_options, AgentModelProfile, ModelFamily,
};
use crate::domain::{AgentKind, OpenCodeSubscription};

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct AgentCommandResult {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

#[cfg_attr(feature = "ffi", uniffi::export(with_foreign))]
pub trait AgentCommandRunner: Send + Sync {
    fn locate(&self, binary: String) -> Option<String>;
    fn run(
        &self,
        executable: String,
        arguments: Vec<String>,
        input: Option<Vec<u8>>,
        timeout_ms: u64,
    ) -> Option<AgentCommandResult>;
}

pub struct SystemCommandRunner;

impl SystemCommandRunner {
    fn is_executable_file(path: &Path) -> bool {
        let Ok(meta) = std::fs::metadata(path) else {
            return false;
        };
        if !meta.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            meta.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        {
            true
        }
    }
}

impl AgentCommandRunner for SystemCommandRunner {
    fn locate(&self, binary: String) -> Option<String> {
        if binary.contains('/') {
            let p = Path::new(&binary);
            return Self::is_executable_file(p).then_some(binary);
        }
        let path_env = std::env::var("PATH").unwrap_or_default();
        let augmented = augmented_path(path_env);
        for dir in augmented.split(':') {
            if dir.is_empty() {
                continue;
            }
            let candidate = Path::new(dir).join(&binary);
            if Self::is_executable_file(&candidate) {
                return Some(candidate.to_string_lossy().into_owned());
            }
        }
        None
    }

    fn run(
        &self,
        executable: String,
        arguments: Vec<String>,
        input: Option<Vec<u8>>,
        timeout_ms: u64,
    ) -> Option<AgentCommandResult> {
        let path_env = augmented_path(std::env::var("PATH").unwrap_or_default());
        let mut cmd = Command::new(&executable);
        cmd.args(&arguments)
            .current_dir(std::env::temp_dir())
            .env("PATH", path_env)
            .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
        let mut child = cmd.spawn().ok()?;
        if let Some(bytes) = input {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(&bytes);
            }
        }

        // The CLI leads its own process group so a timeout can kill whatever
        // it spawned too; a surviving child would hold the pipes open.
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let read = |pipe: Option<Box<dyn Read + Send>>| {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                if let Some(mut pipe) = pipe {
                    let _ = pipe.read_to_end(&mut buf);
                }
                let _ = tx.send(buf);
            });
            rx
        };
        let stdout_rx = read(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
        let stderr_rx = read(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
        let remaining = || deadline.saturating_duration_since(Instant::now());
        let output = stdout_rx.recv_timeout(remaining()).ok().zip(stderr_rx.recv_timeout(remaining()).ok());
        let status = match output {
            Some(_) => loop {
                match child.try_wait() {
                    Ok(Some(status)) => break Some(status),
                    Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
                    _ => break None,
                }
            },
            None => None,
        };
        if status.is_none() {
            kill_group(&child);
        }
        let _ = child.wait();
        let (stdout, stderr) = output?;
        let (stdout, stderr) = (String::from_utf8_lossy(&stdout).into_owned(), String::from_utf8_lossy(&stderr).into_owned());
        let status = status?;
        Some(AgentCommandResult {
            exit_code: status.code().unwrap_or(-1),
            stdout,
            stderr,
        })
    }
}

fn kill_group(child: &std::process::Child) {
    #[cfg(unix)]
    // SAFETY: plain syscall on the group this runner created.
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    #[cfg(not(unix))]
    let _ = child;
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn fetch_model_profiles(
    agent: AgentKind,
    open_code_subscription: OpenCodeSubscription,
    timeout_ms: u64,
) -> Vec<AgentModelProfile> {
    fetch_model_profiles_with_runner(
        agent,
        open_code_subscription,
        timeout_ms,
        Arc::new(SystemCommandRunner),
    )
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn fetch_model_families(
    agent: AgentKind,
    open_code_subscription: OpenCodeSubscription,
    timeout_ms: u64,
) -> Vec<ModelFamily> {
    fetch_model_families_with_runner(
        agent,
        open_code_subscription,
        timeout_ms,
        Arc::new(SystemCommandRunner),
    )
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn fetch_model_profiles_with_runner(
    agent: AgentKind,
    open_code_subscription: OpenCodeSubscription,
    timeout_ms: u64,
    runner: Arc<dyn AgentCommandRunner>,
) -> Vec<AgentModelProfile> {
    let descriptor = agent_descriptor(agent);
    let Some(executable) = runner.locate(descriptor.binary_name.clone()) else {
        return static_fallback_profiles(agent);
    };

    let fetched = match descriptor.model_catalog_format {
        ModelCatalogFormat::ClaudeInitialize => {
            let request = br#"{"type":"control_request","request_id":"flotilla-models","request":{"subtype":"initialize"}}
"#;
            runner
                .run(
                    executable,
                    vec![
                        "--print".into(),
                        "--input-format".into(),
                        "stream-json".into(),
                        "--output-format".into(),
                        "stream-json".into(),
                        "--verbose".into(),
                    ],
                    Some(request.to_vec()),
                    timeout_ms,
                )
                .filter(|r| r.exit_code == 0)
                .and_then(|r| parse_claude_initialize_models(r.stdout))
        }
        ModelCatalogFormat::CodexDebugModels => runner
            .run(executable, vec!["debug".into(), "models".into()], None, timeout_ms)
            .filter(|r| r.exit_code == 0)
            .and_then(|r| parse_codex_model_catalog(r.stdout)),
        ModelCatalogFormat::OpenCodeModels => {
            fetch_opencode_profiles(executable, open_code_subscription, timeout_ms, runner.as_ref())
        }
        ModelCatalogFormat::AntigravityModels => {
            let entries = runner
                .run(executable, vec!["models".into()], None, timeout_ms)
                .filter(|r| r.exit_code == 0)
                .map(|r| parse_antigravity_model_entries(r.stdout))
                .unwrap_or_default();
            if entries.is_empty() {
                None
            } else {
                let groups = group_antigravity_models(entries.clone());
                Some(
                    entries
                        .into_iter()
                        .map(|entry| {
                            let options = variant_effort_options(&entry.slug, agent, &groups);
                            AgentModelProfile {
                                slug: entry.slug,
                                display_name: entry.display_name,
                                description: None,
                                effort_options: options,
                            }
                        })
                        .collect(),
                )
            }
        }
        ModelCatalogFormat::CursorListModels => {
            let entries = runner
                .run(executable, vec!["--list-models".into()], None, timeout_ms)
                .filter(|r| r.exit_code == 0)
                .map(|r| parse_cursor_model_list(r.stdout))
                .unwrap_or_default();
            if entries.is_empty() {
                None
            } else {
                let groups = group_cursor_models(entries.clone());
                Some(
                    entries
                        .into_iter()
                        .map(|entry| {
                            let options = variant_effort_options(&entry.slug, agent, &groups);
                            AgentModelProfile {
                                slug: entry.slug,
                                display_name: entry.display_name,
                                description: None,
                                effort_options: options,
                            }
                        })
                        .collect(),
                )
            }
        }
    };

    match fetched {
        Some(profiles) if !profiles.is_empty() => profiles,
        _ => static_fallback_profiles(agent),
    }
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn fetch_model_families_with_runner(
    agent: AgentKind,
    _open_code_subscription: OpenCodeSubscription,
    timeout_ms: u64,
    runner: Arc<dyn AgentCommandRunner>,
) -> Vec<ModelFamily> {
    let descriptor = agent_descriptor(agent);
    match descriptor.model_catalog_format {
        ModelCatalogFormat::AntigravityModels => {
            let Some(executable) = runner.locate(descriptor.binary_name) else {
                return static_antigravity_groups();
            };
            let entries = runner
                .run(executable, vec!["models".into()], None, timeout_ms)
                .filter(|r| r.exit_code == 0)
                .map(|r| parse_antigravity_model_entries(r.stdout))
                .unwrap_or_default();
            if entries.is_empty() {
                static_antigravity_groups()
            } else {
                group_antigravity_models(entries)
            }
        }
        ModelCatalogFormat::CursorListModels => {
            let Some(executable) = runner.locate(descriptor.binary_name) else {
                return static_cursor_groups();
            };
            let entries = runner
                .run(executable, vec!["--list-models".into()], None, timeout_ms)
                .filter(|r| r.exit_code == 0)
                .map(|r| parse_cursor_model_list(r.stdout))
                .unwrap_or_default();
            if entries.is_empty() {
                static_cursor_groups()
            } else {
                group_cursor_models(entries)
            }
        }
        ModelCatalogFormat::ClaudeInitialize
        | ModelCatalogFormat::CodexDebugModels
        | ModelCatalogFormat::OpenCodeModels => vec![],
    }
}

fn fetch_opencode_profiles(
    executable: String,
    subscription: OpenCodeSubscription,
    timeout_ms: u64,
    runner: &dyn AgentCommandRunner,
) -> Option<Vec<AgentModelProfile>> {
    let provider = subscription.provider_id()?;
    if let Some(verbose) = runner
        .run(
            executable.clone(),
            vec!["models".into(), provider.into(), "--verbose".into()],
            None,
            timeout_ms,
        )
        .filter(|r| r.exit_code == 0)
    {
        let profiles = parse_opencode_verbose_model_list(verbose.stdout);
        if !profiles.is_empty() {
            return Some(profiles);
        }
    }

    let plain = runner
        .run(executable, vec!["models".into(), provider.into()], None, timeout_ms)
        .filter(|r| r.exit_code == 0)?;
    let slugs = parse_opencode_model_list(plain.stdout);
    if slugs.is_empty() {
        return None;
    }
    let options = effort_static_options(AgentKind::OpenCode);
    Some(
        slugs
            .into_iter()
            .map(|slug| AgentModelProfile {
                display_name: model_display_name(&slug, AgentKind::OpenCode),
                slug,
                description: None,
                effort_options: options.clone(),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct StubRunner {
        located: Option<String>,
        calls: Mutex<Vec<Vec<String>>>,
        responder: Box<dyn Fn(&[String]) -> Option<AgentCommandResult> + Send + Sync>,
    }

    impl AgentCommandRunner for StubRunner {
        fn locate(&self, _binary: String) -> Option<String> {
            self.located.clone()
        }

        fn run(
            &self,
            _executable: String,
            arguments: Vec<String>,
            _input: Option<Vec<u8>>,
            _timeout_ms: u64,
        ) -> Option<AgentCommandResult> {
            self.calls.lock().unwrap().push(arguments.clone());
            (self.responder)(&arguments)
        }
    }

    #[test]
    fn falls_back_when_binary_missing_or_command_fails() {
        let missing = Arc::new(StubRunner {
            located: None,
            calls: Mutex::new(vec![]),
            responder: Box::new(|_| None),
        });
        assert_eq!(
            fetch_model_profiles_with_runner(
                AgentKind::ClaudeCode,
                OpenCodeSubscription::None,
                1000,
                missing,
            ),
            static_fallback_profiles(AgentKind::ClaudeCode)
        );

        let nonzero = Arc::new(StubRunner {
            located: Some("/usr/bin/codex".into()),
            calls: Mutex::new(vec![]),
            responder: Box::new(|_| {
                Some(AgentCommandResult {
                    exit_code: 1,
                    stdout: String::new(),
                    stderr: "err".into(),
                })
            }),
        });
        assert_eq!(
            fetch_model_profiles_with_runner(
                AgentKind::CodexCli,
                OpenCodeSubscription::None,
                1000,
                nonzero,
            ),
            static_fallback_profiles(AgentKind::CodexCli)
        );
    }

    #[test]
    fn opencode_scopes_by_subscription_and_falls_back_from_verbose_to_plain() {
        let no_sub = Arc::new(StubRunner {
            located: Some("/usr/bin/opencode".into()),
            calls: Mutex::new(vec![]),
            responder: Box::new(|_| panic!("should not invoke opencode without subscription")),
        });
        assert_eq!(
            fetch_model_profiles_with_runner(
                AgentKind::OpenCode,
                OpenCodeSubscription::None,
                1000,
                no_sub.clone(),
            ),
            static_fallback_profiles(AgentKind::OpenCode)
        );
        assert!(no_sub.calls.lock().unwrap().is_empty());

        let plain_fallback = Arc::new(StubRunner {
            located: Some("/usr/bin/opencode".into()),
            calls: Mutex::new(vec![]),
            responder: Box::new(|args| {
                if args.contains(&"--verbose".to_string()) {
                    None
                } else {
                    Some(AgentCommandResult {
                        exit_code: 0,
                        stdout: "opencode/big-pickle\n".into(),
                        stderr: String::new(),
                    })
                }
            }),
        });
        let profiles = fetch_model_profiles_with_runner(
            AgentKind::OpenCode,
            OpenCodeSubscription::Go,
            1000,
            plain_fallback.clone(),
        );
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].slug, "opencode/big-pickle");
        assert_eq!(profiles[0].display_name.as_deref(), Some("Big Pickle"));
        assert_eq!(
            *plain_fallback.calls.lock().unwrap(),
            vec![
                vec!["models".to_string(), "opencode-go".into(), "--verbose".into()],
                vec!["models".to_string(), "opencode-go".into()],
            ]
        );
    }

    #[test]
    fn system_command_runner_enforces_timeout() {
        let start = Instant::now();
        let res = SystemCommandRunner.run(
            "/bin/sh".into(),
            vec!["-c".into(), "sleep 5".into()],
            None,
            120,
        );
        assert!(res.is_none());
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn timeout_holds_when_a_spawned_child_keeps_the_pipes_open() {
        let start = Instant::now();
        let res = SystemCommandRunner.run("/bin/sh".into(), vec!["-c".into(), "sleep 5 & echo hi".into()], None, 200);
        assert!(res.is_none());
        assert!(start.elapsed() < Duration::from_secs(2));
        let ok = SystemCommandRunner.run("/bin/sh".into(), vec!["-c".into(), "echo out; echo err >&2; exit 3".into()], None, 5_000).unwrap();
        assert_eq!((ok.exit_code, ok.stdout.as_str(), ok.stderr.as_str()), (3, "out\n", "err\n"));
    }
}
