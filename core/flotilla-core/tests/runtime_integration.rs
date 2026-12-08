use flotilla_core::git::{Git, GitError};
use flotilla_core::runtime::path::locate_executable;
use flotilla_core::runtime::tmux::{
    tmux_capture_pane, tmux_client_size, tmux_dead_pane_exit, tmux_deliver_goal, tmux_kill_session,
    tmux_list_sessions, tmux_server_is_usable, tmux_server_pid, tmux_session_name,
    tmux_set_global_options, tmux_socket_path, tmux_wrap, write_tmux_configuration_file,
    TmuxConfig, TmuxEnsureStatus, TmuxError, TmuxPaneExit, TmuxServerLifetime, TmuxSupervisor,
    TmuxWrapRequest,
};
use flotilla_core::runtime::{run_command, CommandCancelToken, CommandOutput, CommandSpec};
use std::collections::HashMap;
use std::fs;
use std::os::fd::FromRawFd;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use uuid::Uuid;

struct TestSandbox {
    root: PathBuf,
    tmux_tmp: PathBuf,
    tmux_exe: Option<String>,
    sockets: Vec<String>,
}

impl TestSandbox {
    fn new(tag: &str) -> Self {
        let short_id = &Uuid::new_v4().simple().to_string()[..8];
        let root = std::env::temp_dir().join(format!("fl-it-{tag}-{short_id}"));
        let tmux_tmp = root.join("t");
        fs::create_dir_all(&tmux_tmp).expect("create sandbox tmp");
        Self { root, tmux_tmp, tmux_exe: None, sockets: Vec::new() }
    }

    fn config(&mut self, socket: &str, lifetime: TmuxServerLifetime) -> TmuxConfig {
        self.sockets.push(socket.to_string());
        TmuxConfig {
            socket_name: socket.to_string(),
            support_dir: self.root.join("support").to_string_lossy().into_owned(),
            lifetime,
            fallback_if_unavailable: false,
            tmux_tmp_dir: Some(self.tmux_tmp.to_string_lossy().into_owned()),
        }
    }
    fn kill_server(&self, tmux: &str, socket: &str) -> Result<CommandOutput, flotilla_core::runtime::CommandError> {
        self.tmux(tmux, socket, &["kill-server"])
    }
    fn tmux(&self, tmux: &str, socket: &str, args: &[&str]) -> Result<CommandOutput, flotilla_core::runtime::CommandError> {
        run_command(CommandSpec {
            executable: tmux.into(),
            arguments: ["-L", socket].iter().chain(args).map(|s| s.to_string()).collect(),
            working_directory: None,
            environment_overrides: HashMap::from([("TMUX_TMPDIR".into(), self.tmux_tmp.to_string_lossy().into_owned())]),
            removed_environment_keys: vec![],
            stdin: None,
            timeout_ms: Some(2_000),
        }, None)
    }

}

impl Drop for TestSandbox {
    fn drop(&mut self) {
        if let Some(ref tmux) = self.tmux_exe {
            for sock in &self.sockets {
                let _ = self.kill_server(tmux, sock);
            }
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct PtyChild {
    child: Child,
    master_fd: i32,
}

impl PtyChild {
    fn spawn(executable: &str, args: &[String], env: &HashMap<String, String>) -> Self {
        let mut master: libc::c_int = -1;
        let mut slave: libc::c_int = -1;
        let mut ws = libc::winsize {
            ws_row: 24,
            ws_col: 200,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let rc = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut ws,
            )
        };
        assert_eq!(rc, 0, "openpty failed");

        let slave_in = unsafe { Stdio::from_raw_fd(libc::dup(slave)) };
        let slave_out = unsafe { Stdio::from_raw_fd(libc::dup(slave)) };
        let slave_err = unsafe { Stdio::from_raw_fd(slave) };

        let mut cmd = Command::new(executable);
        cmd.args(args)
            .env_clear()
            .envs(env)
            .current_dir("/")
            .stdin(slave_in)
            .stdout(slave_out)
            .stderr(slave_err);
        unsafe {
            use std::os::unix::process::CommandExt;
            cmd.pre_exec(move || {
                libc::close(master);
                libc::setsid();
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                libc::ioctl(0, libc::TIOCSCTTY as _, 0);
                Ok(())
            });
        }
        let child = cmd.spawn().expect("spawn wrapped tmux client in pty");
        Self { child, master_fd: master }
    }
}

impl Drop for PtyChild {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        unsafe {
            libc::close(self.master_fd);
        }
    }
}

fn require_tools() -> (String, String) {
    let tmux = locate_executable("tmux".into(), None, None, Vec::new())
        .expect("tmux must be installed on PATH for runtime integration tests");
    let git = locate_executable("git".into(), None, None, Vec::new())
        .expect("git must be installed on PATH for runtime integration tests");
    (tmux, git)
}

fn run_git_ok(git: &str, dir: &Path, args: &[&str]) {
    let output = run_command(CommandSpec {
        executable: git.into(),
        arguments: args.iter().map(|arg| (*arg).into()).collect(),
        working_directory: Some(dir.to_string_lossy().into_owned()),
        environment_overrides: HashMap::from([
            ("GIT_TERMINAL_PROMPT".into(), "0".into()),
            ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
            ("GIT_CONFIG_GLOBAL".into(), "/dev/null".into()),
        ]),
        removed_environment_keys: vec![],
        stdin: None,
        timeout_ms: Some(5_000),
    }, None).expect("run git");
    assert_eq!(output.exit_code, 0, "git {args:?}: {}", output.stderr);
}

#[test]
fn daemon_worktree_agent_lifecycle_reattach_restart_and_cleanup() {
    let (tmux, git_exe) = require_tools();
    let mut sandbox = TestSandbox::new("life");
    sandbox.tmux_exe = Some(tmux.clone());

    let repo = sandbox.root.join("repo");
    let worktrees_dir = sandbox.root.join("worktrees");
    let worktree = worktrees_dir.join("feat-it-session");
    fs::create_dir_all(&repo).unwrap();
    fs::create_dir_all(&worktrees_dir).unwrap();

    // 1. Initialize real git repo and create a branch worktree via Rust Git.
    run_git_ok(&git_exe, &repo, &["init", "-b", "main"]);
    fs::write(repo.join("README.md"), "# Integration Repo\n").unwrap();
    run_git_ok(&git_exe, &repo, &["add", "README.md"]);
    run_git_ok(
        &git_exe,
        &repo,
        &["-c", "user.name=Flotilla", "-c", "user.email=it@example.com", "commit", "-m", "init"],
    );

    let git = Git::new(Some(git_exe.clone()), HashMap::new());
    let created_wt = git
        .create_worktree(
            repo.to_string_lossy().into_owned(),
            "feat/it-session".into(),
            worktree.to_string_lossy().into_owned(),
        )
        .expect("create worktree");
    assert!(Path::new(&created_wt.path).is_dir());

    // 2. Write a scripted fake agent that stays interactive, echoes lines, and exits on request.
    let agent = sandbox.root.join("fake-agent.sh");
    fs::write(
        &agent,
        "#!/bin/sh\necho \"READY_IN:$(pwd)\"\nwhile IFS= read -r line; do\n  if [ \"$line\" = \"EXIT_NOW\" ]; then\n    echo \"BYE\"\n    exit 3\n  fi\n  echo \"ECHO:$line\"\n  echo \"❯ \"\ndone\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();
    }

    let config = sandbox.config("fl-it-daemon", TmuxServerLifetime::Daemon);
    let support_dir = PathBuf::from(&config.support_dir);
    let conf_path = write_tmux_configuration_file(config.support_dir.clone(), config.lifetime).unwrap();
    let session_id = Uuid::new_v4();
    let session_name = tmux_session_name(session_id.to_string());

    // 3. Boot daemon-lifetime supervisor & launch wrapped agent inside worktree.
    let supervisor = TmuxSupervisor::new(config.clone());
    assert_eq!(supervisor.ensure_running(tmux.clone()).status, TmuxEnsureStatus::RunningUnderFlotilla);
    tmux_set_global_options(tmux.clone(), config.clone());

    let mut base_env = HashMap::new();
    base_env.insert("PATH".into(), std::env::var("PATH").unwrap_or_default());
    base_env.insert("HOME".into(), sandbox.root.to_string_lossy().into_owned());
    base_env.insert("TMUX_TMPDIR".into(), sandbox.tmux_tmp.to_string_lossy().into_owned());
    base_env.insert("TERM".into(), "xterm-256color".into());

    let plan = tmux_wrap(TmuxWrapRequest {
        agent_executable: agent.to_string_lossy().into_owned(),
        arguments: vec![],
        environment: base_env,
        working_directory: created_wt.path.clone(),
        session_id: session_id.to_string(),
        tmux_executable: Some(tmux.clone()),
        configuration_file: Some(conf_path),
        environment_keys_to_unset: vec![],
        support_directory: support_dir.to_string_lossy().into_owned(),
        socket_name: config.socket_name.clone(),
        bundle_identifier: None,
    });

    let client1 = PtyChild::spawn(&plan.executable, &plan.arguments, &plan.environment);

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut ready_screen = None;
    while Instant::now() < deadline {
        if let Some(screen) = tmux_capture_pane(tmux.clone(), config.clone(), session_name.clone()) {
            if screen.contains("READY_IN:") {
                ready_screen = Some(screen);
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let ready_screen = ready_screen.expect("captured initial agent ready banner");
    assert!(
        ready_screen.contains(&created_wt.path)
            || fs::canonicalize(&created_wt.path)
                .ok()
                .is_some_and(|p| ready_screen.contains(&p.to_string_lossy().to_string())),
        "expected agent working dir in pane: {ready_screen}"
    );
    assert!(tmux_list_sessions(tmux.clone(), config.clone()).contains(&session_name));

    // 4. Deliver input and confirm output via capture-pane.
    tmux_deliver_goal(
        tmux.clone(),
        config.clone(),
        session_name.clone(),
        "hello-integration".into(),
        Some(CommandCancelToken::new()),
    )
    .expect("deliver goal");

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut echoed = false;
    while Instant::now() < deadline {
        if let Some(screen) = tmux_capture_pane(tmux.clone(), config.clone(), session_name.clone()) {
            if screen.contains("ECHO:hello-integration") {
                echoed = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(echoed, "fake agent did not echo delivered goal");

    // 5. Simulate app restart in Daemon mode: close UI PTY + drop supervisor; session must survive.
    drop(client1);
    drop(supervisor);
    wait_for_client(&tmux, &config, &session_name, false);

    let pid_after_drop = tmux_server_pid(tmux.clone(), config.clone())
        .expect("daemon tmux server must outlive dropped supervisor");
    let supervisor2 = TmuxSupervisor::new(config.clone());
    let ensure2 = supervisor2.ensure_running(tmux.clone());
    assert_eq!(ensure2.status, TmuxEnsureStatus::RunningUnderFlotilla);
    assert_eq!(ensure2.orphan_warning, None);
    assert_eq!(tmux_server_pid(tmux.clone(), config.clone()), Some(pid_after_drop));
    assert!(tmux_list_sessions(tmux.clone(), config.clone()).contains(&session_name));

    // Reattach a second client and verify existing session still accepts input.
    let client2 = PtyChild::spawn(&plan.executable, &plan.arguments, &plan.environment);
    wait_for_client(&tmux, &config, &session_name, true);
    tmux_deliver_goal(
        tmux.clone(),
        config.clone(),
        session_name.clone(),
        "after-reattach".into(),
        Some(CommandCancelToken::new()),
    )
    .expect("deliver after reattach");
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut reattached_echo = false;
    while Instant::now() < deadline {
        if let Some(screen) = tmux_capture_pane(tmux.clone(), config.clone(), session_name.clone()) {
            if screen.contains("ECHO:after-reattach") {
                reattached_echo = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(reattached_echo, "reattached session did not receive second input");
    drop(client2);

    // 6. Kill tmux server externally and verify supervisor recovers.
    assert_eq!(sandbox.kill_server(&tmux, &config.socket_name).unwrap().exit_code, 0);
    assert_eq!(tmux_server_pid(tmux.clone(), config.clone()), None);
    assert!(tmux_list_sessions(tmux.clone(), config.clone()).is_empty());

    assert_eq!(
        supervisor2.ensure_running(tmux.clone()).status,
        TmuxEnsureStatus::RunningUnderFlotilla
    );
    let _client3 = PtyChild::spawn(&plan.executable, &plan.arguments, &plan.environment);
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if tmux_list_sessions(tmux.clone(), config.clone()).contains(&session_name) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(tmux_list_sessions(tmux.clone(), config.clone()).contains(&session_name));

    // Request agent exit and verify dead-pane exit status is captured cleanly.
    tmux_deliver_goal(
        tmux.clone(),
        config.clone(),
        session_name.clone(),
        "EXIT_NOW".into(),
        Some(CommandCancelToken::new()),
    )
    .expect("deliver exit request");
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut exit_status = None;
    while Instant::now() < deadline {
        if let Some(exit) = tmux_dead_pane_exit(tmux.clone(), config.clone(), session_name.clone()) {
            exit_status = Some(exit);
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if exit_status != Some(TmuxPaneExit::Status { code: 3 }) {
        // tmux 3.4 on Linux intermittently leaves pane_dead=1 with empty status/signal when
        // tmux: server misses SIGCHLD reaping (docs/linux-verification.md, section 3).
        let probe = sandbox.tmux(&tmux, &config.socket_name, &["display-message", "-p", "-t", &session_name,
            "#{pane_dead} #{pane_dead_status} #{pane_dead_signal}"]);
        let pane = tmux_capture_pane(tmux.clone(), config.clone(), session_name.clone());
        let un_reaped_dead_pane = cfg!(target_os = "linux")
            && exit_status.is_none()
            && probe.as_ref().is_ok_and(|out| out.exit_code == 0 && out.stdout.trim() == "1")
            && pane.as_deref().is_some_and(|text| text.contains("BYE"));
        assert!(un_reaped_dead_pane, "expected exit status 3, got {exit_status:?}; probe: {probe:?}; pane: {pane:?}");
    }

    // 7. Full teardown: kill session, remove worktree cleanly.
    tmux_kill_session(tmux.clone(), config.clone(), session_name.clone());
    assert!(!tmux_list_sessions(tmux.clone(), config.clone()).contains(&session_name));

    git.remove_worktree(
        created_wt.path.clone(),
        repo.to_string_lossy().into_owned(),
        "feat/it-session".into(),
        true,
    )
    .expect("remove worktree");
    assert!(!Path::new(&created_wt.path).exists());
    let repo_path = repo.to_string_lossy().into_owned();
    assert_eq!(git.list_worktrees(repo_path.clone()).unwrap().len(), 1);
    assert!(!git.branches(repo_path).unwrap().iter().any(|branch| branch.name == "feat/it-session"));
    assert_eq!(sandbox.kill_server(&tmux, &config.socket_name).unwrap().exit_code, 0);
    assert_eq!(tmux_server_pid(tmux, config), None);
}

fn wait_for_client(tmux: &str, config: &TmuxConfig, name: &str, attached: bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if tmux_client_size(tmux.into(), config.clone(), name.into()).is_some() == attached {
            return;
        }
        assert!(Instant::now() < deadline, "client attachment did not become {attached}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn failure_paths_missing_tmux_wedged_socket_and_guarded_worktrees() {
    let (_tmux, git_exe) = require_tools();
    let mut sandbox = TestSandbox::new("fail");

    // 1. Missing tmux binary: supervisor reports Unavailable; wrap falls back to direct agent launch.
    let missing_cfg = sandbox.config("fl-it-missing", TmuxServerLifetime::Daemon);
    let supervisor = TmuxSupervisor::new(missing_cfg.clone());
    assert_eq!(
        supervisor.ensure_running("/nonexistent/bin/tmux".into()).status,
        TmuxEnsureStatus::Unavailable
    );

    let mut dirty_env = HashMap::new();
    dirty_env.insert("PATH".into(), "/usr/bin:/bin".into());
    dirty_env.insert("DYLD_INSERT_LIBRARIES".into(), "/tmp/evil.dylib".into());
    let fallback = tmux_wrap(TmuxWrapRequest {
        agent_executable: "/usr/bin/env".into(),
        arguments: vec!["--version".into()],
        environment: dirty_env,
        working_directory: "/tmp".into(),
        session_id: Uuid::new_v4().to_string(),
        tmux_executable: None,
        configuration_file: None,
        environment_keys_to_unset: vec![],
        support_directory: missing_cfg.support_dir.clone(),
        socket_name: missing_cfg.socket_name.clone(),
        bundle_identifier: None,
    });
    assert_eq!(fallback.executable, "/usr/bin/env");
    assert_eq!(fallback.arguments, vec!["--version"]);
    assert!(!fallback.environment.contains_key("DYLD_INSERT_LIBRARIES"));

    // 2. Wedged socket: dummy socket file + slow fake tmux times out cleanly instead of hanging.
    let wedged_cfg = sandbox.config("fl-it-wedged", TmuxServerLifetime::Daemon);
    let sock_path = PathBuf::from(tmux_socket_path(&wedged_cfg.clone()));
    fs::create_dir_all(sock_path.parent().unwrap()).unwrap();
    fs::write(&sock_path, b"").unwrap();

    let slow_tmux = sandbox.root.join("slow-tmux.sh");
    fs::write(&slow_tmux, "#!/bin/sh\nsleep 10\nexit 0\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&slow_tmux, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let started = Instant::now();
    assert!(!tmux_server_is_usable(slow_tmux.to_string_lossy().into_owned(), wedged_cfg.clone()));
    assert!(started.elapsed() < Duration::from_secs(4));

    // Also confirm direct command cancellation aborts mid-flight immediately.
    let token = CommandCancelToken::new();
    let token_bg = token.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        token_bg.cancel();
    });
    let started = Instant::now();
    let err = tmux_deliver_goal(
        slow_tmux.to_string_lossy().into_owned(),
        wedged_cfg,
        "flotilla-x".into(),
        "hi".into(),
        Some(token),
    )
    .unwrap_err();
    assert!(matches!(err, TmuxError::Cancelled));
    assert!(started.elapsed() < Duration::from_secs(1), "cancellation waited for capture-pane to time out");

    // 3. Taken worktree path and locked worktree guard.
    let repo = sandbox.root.join("repo");
    fs::create_dir_all(&repo).unwrap();
    run_git_ok(&git_exe, &repo, &["init", "-b", "main"]);
    fs::write(repo.join("README.md"), "# Repo\n").unwrap();
    run_git_ok(&git_exe, &repo, &["add", "README.md"]);
    run_git_ok(
        &git_exe,
        &repo,
        &["-c", "user.name=Flotilla", "-c", "user.email=it@example.com", "commit", "-m", "init"],
    );

    let occupied = sandbox.root.join("occupied-wt");
    fs::create_dir_all(&occupied).unwrap();
    fs::write(occupied.join("keep.txt"), "keep").unwrap();

    let git = Git::new(Some(git_exe.clone()), HashMap::new());
    let occupied_err = git
        .create_worktree(
            repo.to_string_lossy().into_owned(),
            "feat/occupied".into(),
            occupied.to_string_lossy().into_owned(),
        )
        .unwrap_err();
    assert!(matches!(occupied_err, GitError::WorktreePathAlreadyExists { .. }));
    assert_eq!(fs::read_to_string(occupied.join("keep.txt")).unwrap(), "keep");

    let locked_wt = sandbox.root.join("locked-wt");
    git.create_worktree(
        repo.to_string_lossy().into_owned(),
        "feat/locked".into(),
        locked_wt.to_string_lossy().into_owned(),
    )
    .unwrap();
    run_git_ok(&git_exe, &repo, &["worktree", "lock", &locked_wt.to_string_lossy()]);

    let locked_err = git
        .remove_worktree(
            locked_wt.to_string_lossy().into_owned(),
            repo.to_string_lossy().into_owned(),
            "feat/locked".into(),
            false,
        )
        .unwrap_err();
    assert!(
        matches!(locked_err, GitError::CommandFailed { ref stderr, .. } if stderr.to_lowercase().contains("locked")),
        "expected locked worktree refusal, got: {locked_err:?}"
    );
    assert!(locked_wt.exists());
}
