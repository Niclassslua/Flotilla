//! A Pi session's whole life in a private tmux server: the goal arrives once and
//! verbatim, a live pane is reattached, a dead one resumes the same conversation,
//! and a lost conversation is reported instead of replaced.
//!
//! The default run uses `fake_pi.py`. `live_pi` runs the same story against an
//! installed Pi with a throwaway profile and a local stub model:
//!
//! ```sh
//! FLOTILLA_LIVE_PI=$(command -v pi) cargo test -p flotilla-core --test pi_session -- --ignored
//! ```

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flotilla_core::core::{Command, Core, CoreConfig, CoreEvent, Event, EventSink};
use flotilla_core::domain::{AgentEffort, AgentKind, SessionMode, SessionStatus};
use flotilla_core::hooks::config::HookGlobalConfigPaths;
use flotilla_core::runtime::tmux::{TmuxConfig, TmuxServerLifetime};
use flotilla_core::runtime::{CommandSpec, locate_executable, run_command};
use flotilla_core::settings::{CoreAppSettings, save_settings_file};
use uuid::Uuid;

#[derive(Default)]
struct Events(Mutex<Vec<Event>>);

impl EventSink for Events {
    fn on_event(&self, envelope: CoreEvent) {
        self.0.lock().unwrap().push(envelope.event);
    }
}

struct World {
    root: PathBuf,
    tmux: String,
    config: CoreConfig,
}

impl Drop for World {
    fn drop(&mut self) {
        self.kill_server();
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl World {
    /// Without `pi`, installs the scripted one. `None` when tmux isn't installed.
    fn new(pi: Option<PathBuf>, extra_environment: &[(&str, String)]) -> Option<Self> {
        let tmux = locate_executable("tmux".into(), None, None, vec![])?;
        // Canonical, as Pi reports it, and short enough for a socket path.
        let root = fs::canonicalize("/tmp").unwrap().join(format!("fxpi-{}", &Uuid::new_v4().simple().to_string()[..8]));
        for dir in ["bin", "repo", "sup", "t", "home", "sessions"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        let path = |name: &str| root.join(name).to_string_lossy().into_owned();
        let mut settings = CoreAppSettings::default_with_worktree_dir(&path("worktrees"));
        let pi = pi.unwrap_or_else(|| {
            let scripted = root.join("bin/pi");
            fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake_pi.py"), &scripted).unwrap();
            fs::set_permissions(&scripted, fs::Permissions::from_mode(0o755)).unwrap();
            scripted
        });
        settings.agent_overrides.paths.insert("pi".into(), pi.to_string_lossy().into_owned());
        save_settings_file(path("settings.json"), settings).unwrap();
        let mut environment = HashMap::from([
            ("HOME".to_string(), path("home")),
            ("PATH".into(), std::env::var("PATH").unwrap()),
        ]);
        environment.extend(extra_environment.iter().map(|(k, v)| (k.to_string(), v.clone())));
        let config = CoreConfig {
            db_path: path("db.sqlite"),
            settings_path: Some(path("settings.json")),
            support_dir: path("sup"),
            default_worktree_dir: path("worktrees"),
            tmux: Some(TmuxConfig {
                socket_name: "fxpi".into(),
                support_dir: path("sup"),
                lifetime: TmuxServerLifetime::Daemon,
                fallback_if_unavailable: false,
                tmux_tmp_dir: Some(path("t")),
            }),
            tmux_executable: Some(tmux.clone()),
            git_executable: None,
            hook_global_paths: HookGlobalConfigPaths::default(),
            host_name: Some("Flotilla".into()),
            host_bundle_identifier: None,
            base_environment: environment,
        };
        Some(Self { root, tmux, config })
    }

    fn open(&self) -> (Arc<Core>, Arc<Events>) {
        let events = Arc::new(Events::default());
        let core = Core::with_config(self.config.clone(), events.clone()).unwrap();
        assert!(core.send(Command::EnablePolling { home: self.root.join("home").to_string_lossy().into_owned() }));
        (core, events)
    }

    fn kill_server(&self) {
        let _ = run_command(
            CommandSpec {
                executable: self.tmux.clone(),
                arguments: ["-L", "fxpi", "kill-server"].map(String::from).into(),
                working_directory: None,
                environment_overrides: HashMap::from([(
                    "TMUX_TMPDIR".into(),
                    self.root.join("t").to_string_lossy().into_owned(),
                )]),
                removed_environment_keys: vec![],
                stdin: None,
                timeout_ms: Some(2_000),
            },
            None,
        );
    }
}

fn eventually(what: &str, events: &Events, mut check: impl FnMut() -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(12) {
        if check() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("timed out: {what}\n{:#?}", events.0.lock().unwrap());
}

/// The user prompts in a Pi conversation file.
fn prompts(file: &str) -> Vec<String> {
    fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|entry| entry["message"]["role"] == "user")
        .map(|entry| match &entry["message"]["content"] {
            serde_json::Value::String(text) => text.clone(),
            parts => parts[0]["text"].as_str().unwrap_or_default().to_string(),
        })
        .collect()
}

fn session_story(world: &World, model: &str) {
    // `@README` typed as keys opens a completion menu that eats the Enter.
    let goal = "- first line\n@README";
    let id = Uuid::new_v4().to_string();
    let (core, events) = world.open();
    let snapshot = |core: &Core| core.session_snapshot(id.clone()).unwrap().unwrap();
    let finished = |events: &Events| {
        events.0.lock().unwrap().iter().filter(|e| matches!(e, Event::StatusChanged { finished: true, .. })).count()
    };
    core.send(Command::CreateSession {
        id: Some(id.clone()),
        title: "Pi".into(),
        goal: goal.into(),
        agent: AgentKind::Pi,
        model: Some(model.into()),
        effort: Some(AgentEffort::High),
        project_id: None,
        working_directory: world.root.join("repo").to_string_lossy().into_owned(),
        use_new_worktree: false,
        branch_name: None,
        starting_mode: SessionMode::Act,
        auto_start: true,
        linked_issue: None,
    });
    eventually("the goal runs to the end", &events, || {
        finished(&events) == 1 && snapshot(&core).native_transcript_path.is_some()
    });
    let first = snapshot(&core);
    let file = first.native_transcript_path.clone().unwrap();
    assert_eq!(prompts(&file), [goal]);
    assert_eq!(first.effort, Some(AgentEffort::Off), "the effective level replaces the unsupported request");
    core.shutdown();

    // Flotilla quits, the pane keeps running.
    let (core, events) = world.open();
    core.send(Command::RestoreExistingPanes);
    eventually("the live pane is reattached", &events, || {
        events.0.lock().unwrap().iter().any(|e| matches!(e, Event::SessionRestored { reattached: true, .. }))
    });
    core.send(Command::DeliverMessage { session_id: id.clone(), text: "-x @README".into() });
    eventually("a follow-up is delivered", &events, || prompts(&file).len() == 2 && finished(&events) == 1);
    core.shutdown();

    // The machine restarts: same conversation, nothing replayed.
    world.kill_server();
    let (core, events) = world.open();
    core.send(Command::RestoreAll);
    eventually("the conversation is resumed", &events, || {
        core.send(Command::DeliverMessage { session_id: id.clone(), text: "three".into() });
        std::thread::sleep(Duration::from_millis(700));
        prompts(&file).len() >= 3
    });
    assert_eq!(prompts(&file)[..3], [goal, "-x @README", "three"]);
    assert_eq!(snapshot(&core).agent_session_id, first.agent_session_id);
    core.send(Command::StopSession { session_id: id.clone(), including_detached: true });

    // The conversation is gone: say so, keep pointing at it, start nothing.
    let conversations = || fs::read_dir(Path::new(&file).parent().unwrap()).unwrap().count();
    fs::rename(&file, world.root.join("moved.jsonl")).unwrap();
    let before = conversations();
    core.send(Command::RestartSession { session_id: id.clone(), fresh: false });
    eventually("the lost conversation is reported", &events, || {
        events.0.lock().unwrap().iter().any(|e| matches!(e, Event::RestoreRetryFreshRecommended { .. }))
    });
    let lost = snapshot(&core);
    assert_eq!(lost.status, Some(SessionStatus::Crashed));
    assert_eq!(lost.agent_session_id, first.agent_session_id);
    assert_eq!(lost.native_transcript_path.as_deref(), Some(file.as_str()));
    assert_eq!(conversations(), before);

    // Put back, it resumes; only an explicit fresh start replaces it.
    fs::rename(world.root.join("moved.jsonl"), &file).unwrap();
    core.send(Command::RestartSession { session_id: id.clone(), fresh: false });
    eventually("the returned conversation resumes", &events, || snapshot(&core).status == Some(SessionStatus::ReadyForReview));
    assert_eq!(snapshot(&core).agent_session_id, first.agent_session_id);
    core.send(Command::RestartSession { session_id: id.clone(), fresh: true });
    eventually("a fresh start gets its own conversation", &events, || {
        let now = snapshot(&core);
        now.agent_session_id != first.agent_session_id && now.status == Some(SessionStatus::ReadyForReview)
    });
    assert_eq!(snapshot(&core).native_transcript_path, None);
    core.shutdown();
}

#[test]
fn scripted_pi() {
    let Some(world) = World::new(None, &[]) else {
        eprintln!("skipped: tmux is not installed");
        return;
    };
    session_story(&world, "fake/plain");

    let argv: Vec<Vec<String>> = fs::read_to_string(world.root.join("argv.log"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let has = |i: usize, flag: &str| argv[i].iter().any(|a| a == flag);
    assert_eq!(argv.len(), 4, "launch, resume after the server died, resume after recovery, fresh start");
    for (i, resumes) in [false, true, true, false].into_iter().enumerate() {
        assert_eq!((has(i, "--session"), has(i, "--session-id"), has(i, "--model")), (resumes, !resumes, !resumes), "{:?}", argv[i]);
        assert!(!argv[i].iter().any(|a| a.contains("README")), "the goal never goes on argv");
    }
}

/// An OpenAI-compatible endpoint that answers every request with "Done."
fn stub_model() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = Vec::new();
            let mut chunk = [0; 65536];
            loop {
                let Ok(n @ 1..) = stream.read(&mut chunk) else { break };
                request.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&request);
                let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
                let length = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:")?.trim().parse::<usize>().ok());
                if length.is_none_or(|length| body.len() >= length) {
                    break;
                }
            }
            let part = |delta: &str, finish: &str| format!(
                "data: {{\"id\":\"x\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"plain\",\"choices\":[{{\"index\":0,\"delta\":{delta},\"finish_reason\":{finish}}}]}}\n\n"
            );
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n{}{}data: [DONE]\n\n",
                part(r#"{"role":"assistant","content":"Done."}"#, "null"),
                part("{}", "\"stop\""),
            );
        }
    });
    port
}

#[test]
#[ignore = "needs FLOTILLA_LIVE_PI=/path/to/pi"]
fn live_pi() {
    let pi = PathBuf::from(std::env::var("FLOTILLA_LIVE_PI").expect("FLOTILLA_LIVE_PI"));
    let profile = std::env::temp_dir().join(format!("fxpi-profile-{}", Uuid::new_v4()));
    fs::create_dir_all(&profile).unwrap();
    let models = serde_json::json!({"providers": {"fake": {
        "baseUrl": format!("http://127.0.0.1:{}/v1", stub_model()),
        "api": "openai-completions", "apiKey": "unused", "models": [{"id": "plain"}],
    }}});
    fs::write(profile.join("models.json"), models.to_string()).unwrap();
    let environment = [
        ("PI_CODING_AGENT_DIR", profile.to_string_lossy().into_owned()),
        ("PI_OFFLINE", "1".to_string()),
    ];
    let world = World::new(Some(pi), &environment).expect("tmux");
    session_story(&world, "fake/plain");
    drop(world);
    let _ = fs::remove_dir_all(profile);
}
