//! One synchronous subprocess runner with process-group timeouts,
//! deadline-bounded pipe reads, stdin feeding, and cancellation.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::path::augmented_path;

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CommandSpec {
    pub executable: String,
    pub arguments: Vec<String>,
    pub working_directory: Option<String>,
    pub environment_overrides: HashMap<String, String>,
    pub removed_environment_keys: Vec<String>,
    pub stdin: Option<Vec<u8>>,
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CommandOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Error))]
pub enum CommandError {
    Timeout { timeout_ms: u64 },
    Cancelled,
    SpawnFailed { message: String },
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Timeout { timeout_ms } => {
                let secs = (*timeout_ms as f64 / 1000.0).ceil() as u64;
                write!(f, "The command did not finish within {secs}s and was cancelled.")
            }
            Self::Cancelled => write!(f, "The command was cancelled."),
            Self::SpawnFailed { message } => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for CommandError {}

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct CommandCancelToken {
    cancelled: AtomicBool,
    inner: Mutex<CancelInner>,
}

#[derive(Default)]
struct CancelInner {
    pgid: Option<i32>,
    waiter: Option<Arc<Condvar>>,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl CommandCancelToken {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            cancelled: AtomicBool::new(false),
            inner: Mutex::new(CancelInner::default()),
        })
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        let (pgid, waiter) = {
            let guard = self.inner.lock().unwrap();
            (guard.pgid, guard.waiter.clone())
        };
        if let Some(pgid) = pgid {
            kill_group(pgid);
        }
        if let Some(cvar) = waiter {
            cvar.notify_all();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

struct ActiveRunGuard {
    token: Arc<CommandCancelToken>,
}

impl Drop for ActiveRunGuard {
    fn drop(&mut self) {
        let mut guard = self.token.inner.lock().unwrap();
        guard.pgid = None;
        guard.waiter = None;
    }
}

#[derive(Default)]
struct PipeState {
    stdout: Option<Vec<u8>>,
    stderr: Option<Vec<u8>>,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn run_command(
    spec: CommandSpec,
    cancel: Option<Arc<CommandCancelToken>>,
) -> Result<CommandOutput, CommandError> {
    let cancel = cancel.unwrap_or_else(CommandCancelToken::new);
    if cancel.is_cancelled() {
        return Err(CommandError::Cancelled);
    }

    let cwd = spec
        .working_directory
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);

    let mut cmd = Command::new(&spec.executable);
    cmd.args(&spec.arguments)
        .current_dir(&cwd)
        .stdin(if spec.stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if !spec.environment_overrides.contains_key("PATH") {
        let inherited = std::env::var("PATH").unwrap_or_default();
        cmd.env("PATH", augmented_path(inherited));
    }
    for k in &spec.removed_environment_keys {
        cmd.env_remove(k);
    }
    for (k, v) in &spec.environment_overrides {
        cmd.env(k, v);
    }

    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);

    let mut child = cmd
        .spawn()
        .map_err(|e| CommandError::SpawnFailed { message: e.to_string() })?;
    let pgid = child.id() as i32;
    let cvar = Arc::new(Condvar::new());
    {
        let mut guard = cancel.inner.lock().unwrap();
        guard.pgid = Some(pgid);
        guard.waiter = Some(cvar.clone());
    }
    let _active_guard = ActiveRunGuard { token: cancel.clone() };

    if cancel.is_cancelled() {
        kill_group(pgid);
        let _ = child.wait();
        return Err(CommandError::Cancelled);
    }

    if let Some(bytes) = spec.stdin {
        if let Some(mut stdin) = child.stdin.take() {
            std::thread::spawn(move || {
                #[cfg(target_os = "macos")]
                {
                    use std::os::unix::io::AsRawFd;
                    // SAFETY: plain fcntl on our own freshly created pipe fd.
                    unsafe { libc::fcntl(stdin.as_raw_fd(), libc::F_SETNOSIGPIPE, 1) };
                }
                let _ = stdin.write_all(&bytes);
            });
        }
    }

    let state = Arc::new(Mutex::new(PipeState::default()));
    spawn_reader(child.stdout.take(), state.clone(), cvar.clone(), true);
    spawn_reader(child.stderr.take(), state.clone(), cvar.clone(), false);

    let deadline = spec.timeout_ms.map(|ms| Instant::now() + Duration::from_millis(ms));
    let (stdout, stderr) = {
        let mut guard = state.lock().unwrap();
        loop {
            if cancel.is_cancelled() {
                drop(guard);
                kill_group(pgid);
                let _ = child.wait();
                return Err(CommandError::Cancelled);
            }
            if guard.stdout.is_some() && guard.stderr.is_some() {
                break (guard.stdout.take().unwrap(), guard.stderr.take().unwrap());
            }
            if let Some(dl) = deadline {
                let remaining = dl.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    drop(guard);
                    kill_group(pgid);
                    let _ = child.wait();
                    return Err(CommandError::Timeout {
                        timeout_ms: spec.timeout_ms.unwrap_or(0),
                    });
                }
                (guard, _) = cvar.wait_timeout(guard, remaining).unwrap();
            } else {
                guard = cvar.wait(guard).unwrap();
            }
        }
    };

    loop {
        if cancel.is_cancelled() {
            kill_group(pgid);
            let _ = child.wait();
            return Err(CommandError::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                return Ok(CommandOutput {
                    exit_code: status.code().unwrap_or(-1),
                    stdout: String::from_utf8_lossy(&stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&stderr).into_owned(),
                });
            }
            Ok(None) => {
                if let Some(dl) = deadline {
                    if Instant::now() >= dl {
                        kill_group(pgid);
                        let _ = child.wait();
                        return Err(CommandError::Timeout {
                            timeout_ms: spec.timeout_ms.unwrap_or(0),
                        });
                    }
                }
                let guard = state.lock().unwrap();
                let _ = cvar.wait_timeout(guard, Duration::from_millis(10)).unwrap();
            }
            Err(e) => {
                kill_group(pgid);
                let _ = child.wait();
                return Err(CommandError::SpawnFailed { message: e.to_string() });
            }
        }
    }
}

fn spawn_reader<R: Read + Send + 'static>(
    pipe: Option<R>,
    state: Arc<Mutex<PipeState>>,
    cvar: Arc<Condvar>,
    is_stdout: bool,
) {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        let mut guard = state.lock().unwrap();
        if is_stdout {
            guard.stdout = Some(buf);
        } else {
            guard.stderr = Some(buf);
        }
        cvar.notify_all();
    });
}

fn kill_group(pgid: i32) {
    #[cfg(unix)]
    // SAFETY: plain syscall on the process group this runner created.
    unsafe {
        libc::kill(-pgid, libc::SIGKILL);
    }
    #[cfg(not(unix))]
    let _ = pgid;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use uuid::Uuid;

    fn spec(executable: &str, arguments: Vec<&str>) -> CommandSpec {
        CommandSpec {
            executable: executable.into(),
            arguments: arguments.into_iter().map(String::from).collect(),
            working_directory: Some(std::env::temp_dir().to_string_lossy().into_owned()),
            environment_overrides: HashMap::new(),
            removed_environment_keys: Vec::new(),
            stdin: None,
            timeout_ms: Some(10_000),
        }
    }

    #[test]
    fn drains_large_and_simultaneous_stdout_stderr_without_deadlock() {
        let out = run_command(
            spec("/bin/sh", vec!["-c", "seq 1 30000 & seq 1 30000 >&2; wait"]),
            None,
        )
        .unwrap();
        assert_eq!(out.exit_code, 0);
        assert!(out.stdout.ends_with("30000\n"));
        assert!(out.stderr.ends_with("30000\n"));
    }

    #[test]
    fn feeds_stdin_and_closes_eof() {
        let mut s = spec("/bin/cat", vec![]);
        s.stdin = Some(b"hello stdin\nline two\n".to_vec());
        let out = run_command(s, None).unwrap();
        assert_eq!(out.exit_code, 0);
        assert_eq!(out.stdout, "hello stdin\nline two\n");
    }

    #[test]
    fn timeout_kills_entire_process_group_leaving_no_orphan_b1() {
        let dir = std::env::temp_dir().join(format!("flotilla-b1-fix-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let pid_file = dir.join("child.pid");

        let mut s = spec(
            "/bin/sh",
            vec![
                "-c",
                &format!("sleep 30 & echo $! > '{}'; sleep 30", pid_file.display()),
            ],
        );
        s.timeout_ms = Some(250);

        let start = Instant::now();
        let err = run_command(s, None).unwrap_err();
        assert!(matches!(err, CommandError::Timeout { timeout_ms: 250 }));
        assert!(start.elapsed() < Duration::from_secs(2));

        let pid: i32 = fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
        // Give the kernel a brief moment to reap/clear the killed process group.
        std::thread::sleep(Duration::from_millis(50));
        #[cfg(unix)]
        {
            let alive = unsafe { libc::kill(pid, 0) } == 0;
            if alive {
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
            assert!(!alive, "grandchild pid {pid} must be killed with process group on timeout");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancel_before_launch_does_not_spawn() {
        let dir = std::env::temp_dir().join(format!("flotilla-cancel-pre-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("touched");
        let token = CommandCancelToken::new();
        token.cancel();

        let s = spec("/bin/sh", vec!["-c", &format!("touch '{}'", marker.display())]);
        let err = run_command(s, Some(token)).unwrap_err();
        assert_eq!(err, CommandError::Cancelled);
        assert!(!marker.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancel_mid_run_kills_process_quickly() {
        let token = CommandCancelToken::new();
        let killer = token.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            killer.cancel();
        });
        let start = Instant::now();
        let err = run_command(spec("/bin/sleep", vec!["10"]), Some(token)).unwrap_err();
        assert_eq!(err, CommandError::Cancelled);
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn spawn_failure_returns_error() {
        let err = run_command(spec("/definitely/not/an/executable", vec![]), None).unwrap_err();
        assert!(matches!(err, CommandError::SpawnFailed { .. }));
    }
}
