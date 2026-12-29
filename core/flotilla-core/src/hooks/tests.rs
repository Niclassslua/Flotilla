use super::*;
use crate::domain::{AgentKind, SessionStatus, SessionWaitingReason};
use serde_json::Value;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn session_fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../FlotillaUnitTests/SessionFixtures")
}

fn parse_agent(s: &str) -> AgentKind {
    match s {
        "claudeCode" => AgentKind::ClaudeCode,
        "codexCLI" => AgentKind::CodexCli,
        "openCode" => AgentKind::OpenCode,
        "antigravity" => AgentKind::Antigravity,
        "cursorAgent" => AgentKind::CursorAgent,
        "pi" => AgentKind::Pi,
        other => panic!("unknown agent: {other}"),
    }
}

fn status_name(s: SessionStatus) -> &'static str {
    match s {
        SessionStatus::Working => "working",
        SessionStatus::WaitingForInput => "waitingForInput",
        SessionStatus::ReadyForReview => "readyForReview",
        SessionStatus::Crashed => "crashed",
    }
}

fn reason_name(r: SessionWaitingReason) -> &'static str {
    match r {
        SessionWaitingReason::Permission => "permission",
        SessionWaitingReason::Question => "question",
        SessionWaitingReason::PlanApproval => "planApproval",
        SessionWaitingReason::Ci => "ci",
    }
}

#[test]
fn matches_hook_corpus_fixture() {
    let raw = fs::read_to_string(session_fixtures_dir().join("hook-corpus.json")).unwrap();
    let doc: Value = serde_json::from_str(&raw).unwrap();
    let cases = doc["cases"].as_array().unwrap();
    assert!(cases.len() >= 100);

    for case in cases {
        let name = case["name"].as_str().unwrap();
        let agent = parse_agent(case["agent"].as_str().unwrap());
        let line = case["line"].as_str().unwrap();
        let got = parse_hook_line(line.into(), agent);

        assert_eq!(got.status.as_ref().map(|s| status_name(s.status)), case["expectedStatus"].as_str(), "status {name}");
        assert_eq!(got.status.as_ref().and_then(|s| s.waiting_reason).map(reason_name), case["expectedWaitingReason"].as_str(), "reason {name}");
        assert_eq!(got.status.as_ref().map(|s| s.cause.as_str()), case["expectedCause"].as_str(), "cause {name}");

        match &case["expectedPermission"] {
            Value::Null => assert_eq!(got.permission, None, "unexpected permission {name}"),
            exp => {
                let perm = got.permission.as_ref().unwrap_or_else(|| panic!("missing permission {name}"));
                assert_eq!(perm.tool_name, exp["toolName"].as_str().unwrap(), "{name}");
                assert_eq!(perm.primary_argument.as_deref(), exp["primaryArgument"].as_str(), "{name}");
            }
        }

        match &case["expectedIdentity"] {
            Value::Null => assert_eq!(got.identity, None, "unexpected identity {name}"),
            exp => {
                let id = got.identity.as_ref().unwrap_or_else(|| panic!("missing identity {name}"));
                assert_eq!(id.native_session_id, exp["nativeSessionID"].as_str().unwrap(), "{name}");
                assert_eq!(id.source.as_deref(), exp["source"].as_str(), "{name}");
            }
        }
    }
}

struct TempDir(PathBuf);
impl TempDir {
    fn new(prefix: &str) -> Self {
        let p = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn tailer_handles_utf8_splits_atomic_replacement_and_reattach_b11() {
    let dir = TempDir::new("flotilla-tailer");
    let support = dir.0.join("support");
    let work = dir.0.join("work");
    fs::create_dir_all(&work).unwrap();
    let paths = HookGlobalConfigPaths {
        antigravity_global_hooks_file: Some(dir.0.join("agy.json").to_string_lossy().into()),
        cursor_global_hooks_file: Some(dir.0.join("cursor.json").to_string_lossy().into()),
        opencode_global_plugins_dir: Some(dir.0.join("oc").to_string_lossy().into()),
    };

    // Fresh launch truncates event file and deletes queued prompts
    let event_file = event_file_path("s1", &support);
    fs::create_dir_all(event_file.parent().unwrap()).unwrap();
    fs::write(&event_file, b"{\"hook_event_name\":\"Stop\"}\n").unwrap();
    let queue_file = PathBuf::from(format!("{}{ANTIGRAVITY_QUEUE_SUFFIX}", event_file.display()));
    let followup_file = PathBuf::from(format!("{}{CURSOR_FOLLOWUP_SUFFIX}", event_file.display()));
    fs::write(&queue_file, b"stale").unwrap();
    fs::write(&followup_file, b"stale").unwrap();

    let fresh = prepare_hooks_impl(AgentKind::ClaudeCode, "s1", &work, &support, &paths, false);
    assert!(fresh.ok);
    assert_eq!(fresh.tail_start.offset, 0);
    assert!(fs::read(&event_file).unwrap().is_empty());
    assert!(!queue_file.exists());
    assert!(!followup_file.exists());

    // Split UTF-8 line across two reads
    let mut tailer = HookTailerState::new(event_file.clone(), AgentKind::ClaudeCode, fresh.tail_start);
    let line = "{\"message\":\"Grüße\",\"hook_event_name\":\"Stop\"}\n".as_bytes();
    let split = line.iter().position(|&b| b == 0xC3).unwrap() + 1;
    fs::write(&event_file, &line[..split]).unwrap();
    assert!(tailer.poll_once().is_empty());
    OpenOptions::new().append(true).open(&event_file).unwrap().write_all(&line[split..]).unwrap();
    let got = tailer.poll_once();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].status.as_ref().unwrap().status, SessionStatus::ReadyForReview);

    // Reattach leaves event file and queued prompts intact and starts from EOF (B11)
    fs::write(&followup_file, b"queued prompt\n").unwrap();
    fs::write(&queue_file, b"{\"injectSteps\":[{\"userMessage\":\"hi\"}]}").unwrap();
    let reattach = prepare_hooks_impl(AgentKind::ClaudeCode, "s1", &work, &support, &paths, true);
    assert!(reattach.ok);
    assert!(reattach.tail_start.offset > 0);
    assert!(followup_file.exists());
    assert!(queue_file.exists());

    let mut reattach_tailer = HookTailerState::new(event_file.clone(), AgentKind::ClaudeCode, reattach.tail_start);
    assert!(reattach_tailer.poll_once().is_empty(), "must not replay pre-reattach Stop");
    OpenOptions::new().append(true).open(&event_file).unwrap().write_all(b"{\"hook_event_name\":\"UserPromptSubmit\"}\n").unwrap();
    let next = reattach_tailer.poll_once();
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].status.as_ref().unwrap().status, SessionStatus::Working);

    // Atomic replacement resets offset even when replacement is larger
    let replacement = "{\"hook_event_name\":\"Stop\"}\n".repeat(6);
    let tmp = dir.0.join("rep.tmp");
    fs::write(&tmp, replacement.as_bytes()).unwrap();
    fs::rename(&tmp, &event_file).unwrap();
    assert_eq!(reattach_tailer.poll_once().len(), 6);
}

#[test]
fn tailer_thread_streams_lines_and_stops_cleanly() {
    let dir = TempDir::new("flotilla-tailer-thread");
    let event_file = dir.0.join("events.jsonl");
    fs::write(&event_file, b"").unwrap();

    struct BoxSink(Mutex<Vec<HookLine>>);
    impl HookEventSink for BoxSink {
        fn on_line(&self, line: HookLine) {
            self.0.lock().unwrap().push(line);
        }
    }
    let sink = Arc::new(BoxSink(Mutex::new(Vec::new())));
    let tailer = CoreHookTailer::start(
        event_file.to_string_lossy().into(),
        AgentKind::ClaudeCode,
        HookTailStart { offset: 0, file_identity: file_identity_of(&event_file) },
        20,
        sink.clone(),
    );
    OpenOptions::new().append(true).open(&event_file).unwrap()
        .write_all(b"{\"hook_event_name\":\"SessionStart\",\"session_id\":\"conv-1\",\"source\":\"startup\"}\n")
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if !sink.0.lock().unwrap().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    tailer.stop();
    let lines = sink.0.lock().unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].identity.as_ref().unwrap().native_session_id, "conv-1");
}

#[test]
fn concurrent_large_hooks_and_antigravity_edge_inputs_b21_b22() {
    let dir = TempDir::new("flotilla-b21-b22");
    let support = dir.0.join("support");
    let work = dir.0.join("work");
    fs::create_dir_all(&work).unwrap();
    let paths = HookGlobalConfigPaths {
        antigravity_global_hooks_file: Some(dir.0.join("agy.json").to_string_lossy().into()),
        cursor_global_hooks_file: Some(dir.0.join("cursor.json").to_string_lossy().into()),
        opencode_global_plugins_dir: Some(dir.0.join("oc").to_string_lossy().into()),
    };

    // B21 via Claude command
    assert!(prepare_hooks_impl(AgentKind::ClaudeCode, "b21", &work, &support, &paths, false).ok);
    let args = launch_arguments_for(AgentKind::ClaudeCode, &support);
    let settings: Value = serde_json::from_str(&args[1]).unwrap();
    let cmd = settings["hooks"]["PostToolUse"][0]["hooks"][0]["command"].as_str().unwrap().to_string();
    let event_file = event_file_path("b21", &support);

    let big = format!("{{\"hook_event_name\":\"PostToolUse\",\"tool_name\":\"Write\",\"tool_input\":{{\"content\":\"{}\"}}}}", "A".repeat(200_000));
    let small = "{\"hook_event_name\":\"Stop\",\"session_id\":\"s1\"}".to_string();
    let mut children = Vec::new();
    for i in 0..10 {
        let mut child = Command::new("/bin/sh")
            .args(["-c", &cmd])
            .env(EVENT_FILE_ENV_KEY, &event_file)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let payload = if i % 2 == 0 { &big } else { &small };
        child.stdin.take().unwrap().write_all(payload.as_bytes()).unwrap();
        children.push(child);
    }
    for mut c in children {
        assert!(c.wait().unwrap().success());
    }
    let text = fs::read_to_string(&event_file).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 10, "B21: all 10 lines must stay intact");
    assert!(lines.iter().all(|l| parse_hook_line_ref(l, AgentKind::ClaudeCode).status.is_some()));

    // B22 via Antigravity wrapper (empty + multiline stdin)
    assert!(prepare_hooks_impl(AgentKind::Antigravity, "b22", &work, &support, &paths, false).ok);
    let agy_event = event_file_path("b22", &support);
    let wrapper = support.join("hooks/flotilla-antigravity.sh");
    for stdin_bytes in [&b""[..], b"{\n  \"toolCall\": {\n    \"name\": \"ask_question\"\n  }\n}"] {
        let mut child = Command::new(&wrapper)
            .arg("PreToolUse")
            .env(EVENT_FILE_ENV_KEY, &agy_event)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin_bytes).unwrap();
        assert!(child.wait().unwrap().success());
    }
    let agy_text = fs::read_to_string(&agy_event).unwrap();
    let agy_lines: Vec<&str> = agy_text.lines().collect();
    assert_eq!(agy_lines.len(), 2, "B22: got:\n{agy_text}");
    assert_eq!(parse_hook_line_ref(agy_lines[0], AgentKind::Antigravity).status.unwrap().status, SessionStatus::Working);
    assert_eq!(
        parse_hook_line_ref(agy_lines[1], AgentKind::Antigravity).status.unwrap().waiting_reason,
        Some(SessionWaitingReason::Question)
    );
}

#[test]
fn shared_config_merges_malformed_guards_and_legacy_cleanups() {
    let dir = TempDir::new("flotilla-config-merges");
    let support = dir.0.join("support");
    let work = dir.0.join("work");
    fs::create_dir_all(&work).unwrap();
    let agy_global = dir.0.join("agy-hooks.json");
    let cursor_global = dir.0.join("cursor-hooks.json");
    let oc_dir = dir.0.join("oc-plugins");
    let paths = HookGlobalConfigPaths {
        antigravity_global_hooks_file: Some(agy_global.to_string_lossy().into()),
        cursor_global_hooks_file: Some(cursor_global.to_string_lossy().into()),
        opencode_global_plugins_dir: Some(oc_dir.to_string_lossy().into()),
    };

    // Malformed global config fails closed and leaves bytes untouched
    fs::write(&agy_global, b"{bad").unwrap();
    assert!(!prepare_hooks_impl(AgentKind::Antigravity, "s1", &work, &support, &paths, false).ok);
    assert_eq!(fs::read(&agy_global).unwrap(), b"{bad");

    // Valid global config preserves user keys & cleans legacy .agents/hooks.json
    fs::write(&agy_global, br#"{"other":{"k":1}}"#).unwrap();
    fs::create_dir_all(work.join(".agents")).unwrap();
    fs::write(work.join(".agents/hooks.json"), br#"{"flotilla-status":{}}"#).unwrap();
    assert!(prepare_hooks_impl(AgentKind::Antigravity, "s1", &work, &support, &paths, false).ok);
    let agy_root: Value = serde_json::from_slice(&fs::read(&agy_global).unwrap()).unwrap();
    assert!(agy_root.get("other").is_some());
    assert!(agy_root.get("flotilla-status").is_some());
    assert!(!work.join(".agents/hooks.json").exists());

    // Cursor preserves other entries & strips obsolete flotilla entries
    fs::write(&cursor_global, br#"{"version":2,"hooks":{"sessionStart":[{"command":"old flotilla-cursor.sh"}],"stop":[{"command":"other-tool"},{"command":"old flotilla-cursor.sh"}]}}"#).unwrap();
    assert!(prepare_hooks_impl(AgentKind::CursorAgent, "s1", &work, &support, &paths, false).ok);
    let cursor_root: Value = serde_json::from_slice(&fs::read(&cursor_global).unwrap()).unwrap();
    assert_eq!(cursor_root["version"], 2);
    assert!(cursor_root["hooks"].get("sessionStart").is_none());
    let stop_arr = cursor_root["hooks"]["stop"].as_array().unwrap();
    assert_eq!(stop_arr.len(), 2);
    assert_eq!(stop_arr[0]["command"], "other-tool");

    // Legacy Claude settings cleanup keeps user & FLOTILLA_HOOK_EVENT_FILE hooks
    fs::create_dir_all(work.join(".claude")).unwrap();
    let legacy_id = "11111111-2222-3333-4444-555555555555";
    let settings = format!(
        r#"{{"model":"sonnet","hooks":{{"Stop":[{{"hooks":[{{"type":"command","command":"cat >> '/tmp/hooks/{legacy_id}.jsonl'"}}]}}],"PreToolUse":[{{"hooks":[{{"type":"command","command":"cat >> \"$FLOTILLA_HOOK_EVENT_FILE\""}}]}}]}}}}"#
    );
    fs::write(work.join(".claude/settings.json"), settings).unwrap();
    assert!(remove_legacy_claude_hook_groups(&work));
    let cleaned: Value = serde_json::from_slice(&fs::read(work.join(".claude/settings.json")).unwrap()).unwrap();
    assert!(cleaned["hooks"].get("Stop").is_none());
    assert!(cleaned["hooks"].get("PreToolUse").is_some());
}
