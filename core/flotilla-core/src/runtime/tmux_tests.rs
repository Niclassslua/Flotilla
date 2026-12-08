use std::collections::HashMap;
use std::fs;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use serde_json::Value;
use uuid::Uuid;

use super::tmux::*;
use crate::runtime::locate_executable;

struct ServerCleanup<'a> {
    tmux: &'a str,
    config: &'a TmuxConfig,
}

impl Drop for ServerCleanup<'_> {
    fn drop(&mut self) {
        let _ = run_tmux(self.tmux, self.config, &["kill-server"], None, 2_000, None);
    }
}

struct TempCleanup(PathBuf);

impl Drop for TempCleanup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn concurrent_supervisor_starts_share_one_owned_server() {
    struct Cleanup(std::sync::Arc<TmuxSupervisor>, PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            self.0.shutdown();
            let _ = fs::remove_dir_all(&self.1);
        }
    }
    let Some(tmux) = locate_executable("tmux".into(), None, None, vec![]) else { return; };
    let tmp = PathBuf::from(format!("/tmp/fl-tmux-{}", &Uuid::new_v4().simple().to_string()[..8]));
    fs::create_dir_all(&tmp).unwrap();
    let config = TmuxConfig {
        socket_name: "concurrent".into(),
        support_dir: tmp.join("support").to_string_lossy().into_owned(),
        lifetime: TmuxServerLifetime::OwnedChild,
        fallback_if_unavailable: false,
        tmux_tmp_dir: Some(tmp.to_string_lossy().into_owned()),
    };
    let supervisor = std::sync::Arc::new(TmuxSupervisor::new(config.clone()));
    let _cleanup = Cleanup(supervisor.clone(), tmp.clone());
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
    let threads: Vec<_> = (0..8).map(|_| {
        let (supervisor, barrier, tmux) = (supervisor.clone(), barrier.clone(), tmux.clone());
        std::thread::spawn(move || { barrier.wait(); supervisor.ensure_running(tmux).status })
    }).collect();
    let statuses: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    let pid = tmux_server_pid(tmux.clone(), config.clone());
    supervisor.shutdown();
    let stopped = tmux_server_pid(tmux, config).is_none();
    assert!(statuses.iter().all(|s| *s == TmuxEnsureStatus::RunningUnderFlotilla));
    assert!(pid.is_some());
    assert!(stopped, "the owned server must stop after concurrent starts");
}

fn fixtures_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../FlotillaUnitTests/RuntimeFixtures/tmux-matrix.json")
}

#[test]
fn matches_tmux_matrix_golden_fixture() {
    let raw = fs::read_to_string(fixtures_path()).unwrap();
    let v: Value = serde_json::from_str(&raw).unwrap();

    assert_eq!(DEAD_PANE_BANNER, v["deadPaneBanner"].as_str().unwrap());
    assert_eq!(tmux_configuration_contents(TmuxServerLifetime::OwnedChild), v["configurationFileContents"].as_str().unwrap());
    assert_eq!(SUBMIT_SETTLE_DELAY_MS as i64, v["submitSettleDelayMs"].as_i64().unwrap());

    let expected_opts: Vec<Vec<String>> = serde_json::from_value(v["globalOptions"].clone()).unwrap();
    assert_eq!(tmux_global_options(), expected_opts);

    // Verify wrapCases
    let support = std::env::temp_dir().join(format!("flotilla-tmux-matrix-{}", Uuid::new_v4()));
    fs::create_dir_all(&support).unwrap();
    for case in v["wrapCases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let has_tmux = case["hasTmux"].as_bool().unwrap();
        let has_conf = case["hasConfigFile"].as_bool().unwrap();
        let args: Vec<String> = serde_json::from_value(case["arguments"].clone()).unwrap();
        let env: HashMap<String, String> = serde_json::from_value(case["environment"].clone()).unwrap();
        let session_id = case["sessionID"].as_str().unwrap().to_string();

        let plan = tmux_wrap(TmuxWrapRequest {
            agent_executable: "/usr/local/bin/claude".into(),
            arguments: args,
            environment: env,
            working_directory: case["workingDirectory"].as_str().unwrap().into(),
            session_id: session_id.clone(),
            tmux_executable: has_tmux.then(|| "/opt/homebrew/bin/tmux".into()),
            configuration_file: has_conf.then(|| "/SUPPORT/tmux.conf".into()),
            environment_keys_to_unset: vec![],
            support_directory: support.to_string_lossy().into_owned(),
            socket_name: "<SOCKET>".into(),
            bundle_identifier: Some("com.niclassslua.flotilla".into()),
        });

        let expected_args: Vec<String> = serde_json::from_value(case["expectedArguments"].clone()).unwrap();
        let normalized_args: Vec<String> = plan
            .arguments
            .iter()
            .map(|a| a.replace(support.to_str().unwrap(), "/SUPPORT"))
            .collect();
        assert_eq!(plan.executable, case["expectedExecutable"].as_str().unwrap(), "{name}");
        assert_eq!(normalized_args, expected_args, "{name}");
        let expected_env: HashMap<String, String> = serde_json::from_value(case["expectedEnvironment"].clone()).unwrap();
        assert_eq!(plan.environment, expected_env, "{name}");

        if let Some(expected_script) = case["launchScriptContent"].as_str() {
            let script_path = support.join(format!("launch-{session_id}.sh"));
            assert_eq!(fs::read_to_string(script_path).unwrap(), expected_script, "{name}");
        }
    }
    let _ = fs::remove_dir_all(&support);

    // Verify paneExitCases
    for case in v["paneExitCases"].as_array().unwrap() {
        let line = case["line"].as_str().unwrap().to_string();
        let got = parse_tmux_pane_exit(line.clone());
        match case["kind"].as_str() {
            None => assert_eq!(got, None, "{line}"),
            Some("status") => assert_eq!(got, Some(TmuxPaneExit::Status { code: case["value"].as_str().unwrap().parse().unwrap() })),
            Some("signal") => assert_eq!(got, Some(TmuxPaneExit::Signal { signal: case["value"].as_str().unwrap().into() })),
            other => panic!("unexpected kind {other:?}"),
        }
    }

    // Verify serverWedgeVerdicts
    for (stderr, usable) in v["serverWedgeVerdicts"].as_object().unwrap() {
        assert_eq!(!tmux_is_wedge_stderr(stderr.clone()), usable.as_bool().unwrap(), "{stderr}");
    }
}

#[test]
fn probes_time_out_on_wedged_socket_b6() {
    let Some(tmux) = locate_executable("tmux".into(), None, None, vec![]) else { return; };
    let short_id = &Uuid::new_v4().simple().to_string()[..8];
    let tmp = PathBuf::from(format!("/tmp/flt-w-{short_id}"));
    let socket_name = "wedged".to_string();
    let cfg = TmuxConfig {
        socket_name,
        support_dir: tmp.to_string_lossy().into_owned(),
        lifetime: TmuxServerLifetime::OwnedChild,
        fallback_if_unavailable: false,
        tmux_tmp_dir: Some(tmp.to_string_lossy().into_owned()),
    };
    let sock_path = PathBuf::from(tmux_socket_path(&cfg));
    fs::create_dir_all(sock_path.parent().unwrap()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(sock_path.parent().unwrap(), fs::Permissions::from_mode(0o700)).unwrap();
    }
    let _listener = UnixListener::bind(&sock_path).unwrap();

    let start = Instant::now();
    assert!(!tmux_server_is_usable(tmux.clone(), cfg.clone()));
    assert!(start.elapsed() < Duration::from_secs(4), "server_is_usable hung on wedged socket");

    let start = Instant::now();
    assert_eq!(tmux_server_pid(tmux.clone(), cfg.clone()), None);
    assert!(start.elapsed() < Duration::from_secs(3), "server_pid hung on wedged socket");

    let start = Instant::now();
    assert!(tmux_list_sessions(tmux.clone(), cfg.clone()).is_empty());
    assert!(start.elapsed() < Duration::from_secs(4), "list_sessions hung on wedged socket");

    let start = Instant::now();
    assert_eq!(tmux_dead_pane_exit(tmux.clone(), cfg.clone(), "x".into()), None);
    assert!(start.elapsed() < Duration::from_secs(4), "dead_pane_exit hung on wedged socket");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn supervisor_manages_owned_child_and_daemon_lifetimes() {
    let Some(tmux) = locate_executable("tmux".into(), None, None, vec![]) else { return; };
    let short_id = &Uuid::new_v4().simple().to_string()[..8];
    let tmp = PathBuf::from(format!("/tmp/flt-s-{short_id}"));
    fs::create_dir_all(&tmp).unwrap();

    // OwnedChild mode (macOS)
    let owned_cfg = TmuxConfig {
        socket_name: format!("own-{short_id}"),
        support_dir: tmp.join("owned").to_string_lossy().into_owned(),
        lifetime: TmuxServerLifetime::OwnedChild,
        fallback_if_unavailable: false,
        tmux_tmp_dir: Some(tmp.to_string_lossy().into_owned()),
    };
    let _temp = TempCleanup(tmp.clone());
    let _owned_cleanup = ServerCleanup { tmux: &tmux, config: &owned_cfg };
    let sup = TmuxSupervisor::new(owned_cfg.clone());
    let res = sup.ensure_running(tmux.clone());
    assert_eq!(res.status, TmuxEnsureStatus::RunningUnderFlotilla);
    assert_eq!(res.orphan_warning, None);
    let pid = tmux_server_pid(tmux.clone(), owned_cfg.clone()).unwrap();
    assert_eq!(parent_pid(pid), Some(std::process::id() as i32));
    sup.shutdown();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(tmux_server_pid(tmux.clone(), owned_cfg.clone()), None);

    // Daemon mode (Linux)
    let daemon_cfg = TmuxConfig {
        socket_name: format!("dmn-{short_id}"),
        support_dir: tmp.join("daemon").to_string_lossy().into_owned(),
        lifetime: TmuxServerLifetime::Daemon,
        fallback_if_unavailable: false,
        tmux_tmp_dir: Some(tmp.to_string_lossy().into_owned()),
    };
    let _daemon_cleanup = ServerCleanup { tmux: &tmux, config: &daemon_cfg };
    let sup_daemon = TmuxSupervisor::new(daemon_cfg.clone());
    let res = sup_daemon.ensure_running(tmux.clone());
    assert_eq!(res.status, TmuxEnsureStatus::RunningUnderFlotilla);
    assert_eq!(res.orphan_warning, None);
    let d_pid = tmux_server_pid(tmux.clone(), daemon_cfg.clone()).unwrap();
    sup_daemon.shutdown();
    // Daemon stays alive after shutdown
    assert_eq!(tmux_server_pid(tmux.clone(), daemon_cfg.clone()), Some(d_pid));

    // Clean up daemon server
    let _ = super::tmux::run_tmux(&tmux, &daemon_cfg, &["kill-server"], None, 2_000, None);

    // Orphan daemon detection (OwnedChild detects non-child daemon and leaves it alone on shutdown)
    let orphan_cfg = TmuxConfig {
        socket_name: format!("orp-{short_id}"),
        support_dir: tmp.join("orphan").to_string_lossy().into_owned(),
        lifetime: TmuxServerLifetime::OwnedChild,
        fallback_if_unavailable: false,
        tmux_tmp_dir: Some(tmp.to_string_lossy().into_owned()),
    };
    let _orphan_cleanup = ServerCleanup { tmux: &tmux, config: &orphan_cfg };
    let launch = run_tmux(&tmux, &orphan_cfg, &["new-session", "-d", "-s", "o", "sleep", "20"], None, 2_000, None).unwrap();
    assert_eq!(launch.exit_code, 0, "{}", launch.stderr);
    let orphan_pid = tmux_server_pid(tmux.clone(), orphan_cfg.clone()).expect("daemon server PID");
    assert_ne!(parent_pid(orphan_pid), Some(std::process::id() as i32));
    let sup_orphan = TmuxSupervisor::new(orphan_cfg.clone());
    let res = sup_orphan.ensure_running(tmux.clone());
    assert_eq!(res.status, TmuxEnsureStatus::ReusingOrphanedServer);
    assert!(res.orphan_warning.is_some());
    sup_orphan.shutdown();
    assert_eq!(tmux_server_pid(tmux.clone(), orphan_cfg.clone()), Some(orphan_pid));
}

#[test]
fn real_tmux_session_wrap_goal_delivery_capture_and_dead_pane() {
    let Some(tmux) = locate_executable("tmux".into(), None, None, vec![]) else { return; };
    let short_id = &Uuid::new_v4().simple().to_string()[..8];
    let tmp = PathBuf::from(format!("/tmp/flt-r-{short_id}"));
    fs::create_dir_all(&tmp).unwrap();
    let _temp = TempCleanup(tmp.clone());
    let cfg = TmuxConfig {
        socket_name: format!("real-{short_id}"),
        support_dir: tmp.join("sup").to_string_lossy().into_owned(),
        lifetime: TmuxServerLifetime::OwnedChild,
        fallback_if_unavailable: false,
        tmux_tmp_dir: Some(tmp.to_string_lossy().into_owned()),
    };
    let _server = ServerCleanup { tmux: &tmux, config: &cfg };
    let sup = TmuxSupervisor::new(cfg.clone());
    assert_eq!(sup.ensure_running(tmux.clone()).status, TmuxEnsureStatus::RunningUnderFlotilla);

    let session_id = Uuid::new_v4().to_string();
    let sname = tmux_session_name(session_id.clone());
    let script = tmp.join("agent.sh");
    fs::write(&script, "#!/bin/sh\nprintf '❯ '\nwhile IFS= read -r line; do\n  printf 'GOT:%s\\n' \"$line\"\n  if [ \"$line\" = \"quit\" ]; then exit 42; fi\ndone\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    }

    let plan = tmux_wrap(TmuxWrapRequest {
        agent_executable: script.to_string_lossy().into_owned(),
        arguments: vec![],
        environment: HashMap::new(),
        working_directory: tmp.to_string_lossy().into_owned(),
        session_id: session_id.clone(),
        tmux_executable: Some(tmux.clone()),
        configuration_file: write_tmux_configuration_file(cfg.support_dir.clone(), cfg.lifetime),
        environment_keys_to_unset: vec![],
        support_directory: cfg.support_dir.clone(),
        socket_name: cfg.socket_name.clone(),
        bundle_identifier: None,
    });
    // Start detached session using the same pane command after `--`
    let sep = plan.arguments.iter().position(|a| a == "--").unwrap();
    let mut start_args: Vec<&str> = vec!["new-session", "-d", "-s", &sname, "-c", tmp.to_str().unwrap()];
    start_args.extend(plan.arguments[sep + 1..].iter().map(String::as_str));
    let out = super::tmux::run_tmux(&tmux, &cfg, &start_args, None, 2_000, None).unwrap();
    assert_eq!(out.exit_code, 0);
    // A warm server ignores -f, so apply options the way the app does before the pane can exit.
    tmux_set_global_options(tmux.clone(), cfg.clone());
    assert!(tmux_list_sessions(tmux.clone(), cfg.clone()).contains(&sname));

    tmux_deliver_goal(tmux.clone(), cfg.clone(), sname.clone(), "hello-agent".into(), None).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let pane = tmux_capture_pane(tmux.clone(), cfg.clone(), sname.clone()).unwrap_or_default();
        if pane.contains("GOT:hello-agent") { break; }
        assert!(Instant::now() < deadline, "captured pane:\n{pane}");
        std::thread::sleep(Duration::from_millis(50));
    }
    let option = run_tmux(&tmux, &cfg, &["show-options", "-gwv", "remain-on-exit"], None, 2_000, None).unwrap();
    assert_eq!(option.stdout.trim(), "on", "{}", option.stderr);

    tmux_deliver_goal(tmux.clone(), cfg.clone(), sname.clone(), "quit".into(), None).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut dead = None;
    while Instant::now() < deadline {
        dead = tmux_dead_pane_exit(tmux.clone(), cfg.clone(), sname.clone());
        if dead.is_some() { break; }
        std::thread::sleep(Duration::from_millis(50));
    }
    let expected = Some(TmuxPaneExit::Status { code: 42 });
    if dead != expected {
        let details = run_tmux(&tmux, &cfg, &["display-message", "-p", "-t", &sname,
            "#{pane_dead} #{pane_dead_status} #{pane_dead_signal}"], None, 2_000, None);
        let pane = tmux_capture_pane(tmux.clone(), cfg.clone(), sname.clone());
        // tmux 3.4 on Linux intermittently leaves pane_dead=1 with empty status/signal when
        // tmux: server misses SIGCHLD reaping (docs/linux-verification.md, section 3).
        let un_reaped_dead_pane = cfg!(target_os = "linux")
            && dead.is_none()
            && details.as_ref().is_ok_and(|out| out.exit_code == 0 && out.stdout.trim() == "1")
            && pane.as_deref().is_some_and(|text| text.contains("GOT:quit"));
        if !un_reaped_dead_pane {
            panic!("expected {expected:?}, got {dead:?}; tmux probe: {details:?}; pane: {pane:?}");
        }
    }

    tmux_kill_session(tmux.clone(), cfg.clone(), sname.clone());
    assert!(!tmux_list_sessions(tmux.clone(), cfg.clone()).contains(&sname));
    sup.shutdown();
}
