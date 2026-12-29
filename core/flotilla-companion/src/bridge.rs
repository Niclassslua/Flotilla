//! Holds Claude Code and Codex permission requests for the phone; twin of
//! `ClaudePermissionBridge`.
//!
//! Each request arrives on `companion.sock` as two lines — the hook event file
//! (its name is the session) and the hook JSON — and the connection stays open
//! until someone answers. Closing it without a decision leaves the terminal
//! dialog in charge.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::model::{Answer, Card, Kind, Outcome, Permission, Plan, PlanMode, Step, choices, list, text};

const MAXIMUM_REQUEST: u64 = 4 * 1024 * 1024;
/// Covers the moment before the hook's own status update lands.
const RESOLVED_GRACE: Duration = Duration::from_secs(3);

struct Held {
    codex: bool,
    tool: String,
    input: Value,
    suggestions: Option<Vec<Value>>,
    tool_use: Option<String>,
    card: Card,
    connection: UnixStream,
}

fn clip(text: &str) -> String {
    if text.chars().count() > 160 { text.chars().take(157).chain(['…']).collect() } else { text.into() }
}

fn summary(tool: &str, input: &Value) -> String {
    ["command", "file_path", "path", "url", "pattern", "query", "description", "prompt"]
        .iter()
        .find_map(|key| input[key].as_str().filter(|value| !value.is_empty()))
        .map_or(tool.into(), clip)
}

fn detail(input: &Value) -> Option<String> {
    let first_lines = |lines: Vec<String>| lines.into_iter().take(12).collect::<Vec<_>>().join("\n");
    if let Some(command) = input["command"].as_str() {
        return Some(command.into());
    }
    if let Some(new) = input["new_string"].as_str() {
        let removed = input["old_string"].as_str().unwrap_or("").split('\n').map(|line| format!("- {line}"));
        return Some(first_lines(removed.chain(new.split('\n').map(|line| format!("+ {line}"))).collect()));
    }
    input["content"].as_str().map(|content| first_lines(content.split('\n').map(String::from).collect()))
}

pub fn plan_title(markdown: &str) -> String {
    markdown
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with('#'))
        .map(|line| line.trim_start_matches('#').trim())
        .filter(|title| !title.is_empty())
        .unwrap_or("Plan")
        .into()
}

fn parse(json: &str, connection: UnixStream) -> Option<Held> {
    let envelope: Value = serde_json::from_str(json).ok()?;
    let codex = envelope["flotilla_provider"] == "codex";
    let request = if codex { &envelope["request"] } else { &envelope };
    let tool = request["tool_name"].as_str()?.to_owned();
    let input = request["tool_input"].clone();
    let kind = match tool.as_str() {
        "AskUserQuestion" => {
            let steps: Vec<_> = list(&input["questions"])
                .iter()
                .enumerate()
                .map(|(index, question)| Step {
                    id: format!("q{index}"),
                    header: question["header"].as_str().unwrap_or("Question").into(),
                    prompt: text(&question["question"]),
                    options: choices(&question["options"]),
                    allows_multiple: question["multiSelect"].as_bool().unwrap_or(false),
                    allows_free_text: None,
                })
                .collect();
            if steps.is_empty() {
                return None;
            }
            Kind::Question { steps }
        }
        "ExitPlanMode" => {
            let markdown = text(&input["plan"]);
            Kind::Plan { plan: Plan { title: plan_title(&markdown), markdown } }
        }
        _ => Kind::Permission {
            request: Permission {
                summary: summary(&tool, &input),
                detail: detail(&input),
                tool: tool.clone(),
                pattern: None,
                allows_always_allow: codex.then_some(false),
                allows_deny_and_stop: codex.then_some(false),
            },
        },
    };
    Some(Held {
        codex,
        input,
        suggestions: request["permission_suggestions"].as_array().cloned(),
        tool_use: request["tool_use_id"].as_str().map(Into::into),
        card: Card::new(kind, request["agent_type"].as_str().map(Into::into)),
        tool,
        connection,
    })
}

/// The hook's stdout for an answer, or `None` for one it can't express.
fn decision(held: &Held, answer: &Answer) -> Option<Value> {
    let deny = |message: &str| json!({"behavior": "deny", "message": message});
    let decision = match answer {
        Answer::Allow {} | Answer::AllowWithNote { .. } => json!({"behavior": "allow"}),
        Answer::Deny {} => deny("The user denied this from their iPhone."),
        Answer::DenyWithNote { note } => deny(note),
        // Codex rejects updatedInput, updatedPermissions and interrupt.
        _ if held.codex => return None,
        Answer::AlwaysAllow {} => {
            let rules = held.suggestions.clone().map(|mut suggestions| {
                for suggestion in suggestions.iter_mut().filter(|value| value.is_object()) {
                    suggestion["destination"] = "session".into();
                }
                suggestions
            });
            let rules = rules.unwrap_or_else(|| {
                vec![json!({"type": "addRules", "rules": [{"toolName": held.tool}], "behavior": "allow", "destination": "session"})]
            });
            json!({"behavior": "allow", "updatedPermissions": rules})
        }
        Answer::DenyAndStop {} => {
            json!({"behavior": "deny", "message": "The user denied this and stopped the turn from their iPhone.", "interrupt": true})
        }
        Answer::QuestionAnswers { answers } => {
            let Kind::Question { steps } = &held.card.kind else { return None };
            let mut by_question = serde_json::Map::new();
            for step in steps {
                if let Some(answer) = answers.iter().find(|answer| answer.step == step.id) {
                    by_question.insert(step.prompt.clone(), answer.values().join(", ").into());
                }
            }
            let mut input = held.input.clone();
            input["answers"] = by_question.into();
            json!({"behavior": "allow", "updatedInput": input})
        }
        Answer::ApprovePlan { mode } => {
            let mut decision = json!({"behavior": "allow", "updatedInput": held.input});
            if let Some(mode) = mode {
                let mode = if matches!(mode, PlanMode::AutoAccept {}) { "acceptEdits" } else { "default" };
                decision["updatedPermissions"] = json!([{"type": "setMode", "mode": mode, "destination": "session"}]);
            }
            decision
        }
        Answer::RevisePlan { note } => deny(note),
    };
    Some(json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": decision}}))
}

#[derive(Default)]
struct State {
    held: HashMap<String, Vec<Held>>,
    /// Since when a session has continuously read as not waiting, so one
    /// misread can't drop a request a person is still reading.
    not_waiting: HashMap<String, Instant>,
}

struct Listening {
    stop: Arc<AtomicBool>,
    path: PathBuf,
    /// Another process given the same path must not unlink this socket.
    _lock: File,
}

pub struct Bridge {
    state: Mutex<State>,
    listening: Mutex<Option<Listening>>,
    on_change: Box<dyn Fn() + Send + Sync>,
}

fn key(session: &str) -> String {
    session.to_uppercase()
}

impl Bridge {
    pub fn new(on_change: impl Fn() + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self { state: Mutex::default(), listening: Mutex::default(), on_change: Box::new(on_change) })
    }

    pub fn start(self: &Arc<Self>, path: &Path) -> Result<(), String> {
        self.stop();
        let error = |error: std::io::Error| format!("{}: {error}", path.display());
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(error)?;
        }
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(path.with_extension("sock.lock"))
            .map_err(error)?;
        lock.try_lock().map_err(|_| "its socket is in use by another Flotilla".to_owned())?;
        // Only the lock holder may remove a stale socket left by a crash.
        let _ = fs::remove_file(path);
        let listener = UnixListener::bind(path).map_err(error)?;
        fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o600)).map_err(error)?;
        listener.set_nonblocking(true).map_err(error)?;
        let stop = Arc::new(AtomicBool::new(false));
        let (stopped, bridge) = (stop.clone(), Arc::downgrade(self));
        thread::Builder::new()
            .name("companion-bridge".into())
            .spawn(move || {
                while !stopped.load(Ordering::Acquire) {
                    let Ok((connection, _)) = listener.accept() else {
                        thread::sleep(Duration::from_millis(50));
                        continue;
                    };
                    let bridge = bridge.clone();
                    thread::spawn(move || bridge.upgrade()?.accept(connection));
                }
            })
            .map_err(error)?;
        *self.listening.lock().unwrap() = Some(Listening { stop, path: path.into(), _lock: lock });
        Ok(())
    }

    /// Whether a hook could reach this bridge now; catches the socket file
    /// being removed underneath it.
    pub fn is_serving(&self) -> bool {
        self.listening.lock().unwrap().as_ref().is_some_and(|on| UnixStream::connect(&on.path).is_ok())
    }

    pub fn stop(&self) {
        if let Some(listening) = self.listening.lock().unwrap().take() {
            listening.stop.store(true, Ordering::Release);
        }
        // Dropping a connection is "no decision".
        *self.state.lock().unwrap() = State::default();
        (self.on_change)();
    }

    fn accept(&self, connection: UnixStream) -> Option<()> {
        connection.set_nonblocking(false).ok()?;
        connection.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
        let mut request = Vec::new();
        let mut reader = (&connection).take(MAXIMUM_REQUEST);
        let mut chunk = [0; 16 * 1024];
        // The hook may keep its side open, so stop at the second newline.
        while request.iter().filter(|byte| **byte == b'\n').count() < 2 {
            match reader.read(&mut chunk).ok()? {
                0 => return None,
                count => request.extend_from_slice(&chunk[..count]),
            }
        }
        let request = String::from_utf8_lossy(&request);
        let mut lines = request.split('\n');
        let session = Path::new(lines.next()?).file_stem()?.to_str()?;
        uuid::Uuid::parse_str(session).ok()?;
        let held = parse(lines.next()?, connection.try_clone().ok()?)?;
        self.state.lock().unwrap().held.entry(key(session)).or_default().push(held);
        (self.on_change)();
        Some(())
    }

    pub fn pending(&self, session: &str) -> Vec<Card> {
        let state = self.state.lock().unwrap();
        state.held.get(&key(session)).into_iter().flatten().map(|held| held.card.clone()).collect()
    }

    pub fn has_pending(&self, session: &str) -> bool {
        self.state.lock().unwrap().held.get(&key(session)).is_some_and(|held| !held.is_empty())
    }

    pub fn answer(&self, session: &str, interaction: &str, answer: &Answer) -> Outcome {
        let mut state = self.state.lock().unwrap();
        let Some(requests) = state.held.get_mut(&key(session)) else { return Outcome::AlreadyAnswered };
        let Some(index) = requests.iter().position(|held| held.card.id.eq_ignore_ascii_case(interaction)) else {
            return Outcome::AlreadyAnswered;
        };
        let Some(decision) = decision(&requests[index], answer) else { return Outcome::AlreadyAnswered };
        let mut held = requests.remove(index);
        drop(state);
        // A hook that is gone was answered at the computer.
        let _ = held.connection.set_write_timeout(Some(Duration::from_secs(5)));
        let sent = held.connection.write_all(format!("{decision}\n").as_bytes());
        drop(held);
        (self.on_change)();
        if sent.is_ok() { Outcome::Accepted } else { Outcome::AlreadyAnswered }
    }

    /// Denies the oldest request with an interrupt: the stop path while a
    /// dialog is open, since Escape would also answer it.
    pub fn deny_and_stop(&self, session: &str) -> bool {
        let first = self.pending(session).into_iter().next();
        first.is_some_and(|card| self.answer(session, &card.id, &Answer::DenyAndStop {}) == Outcome::Accepted)
    }

    /// Drops requests the terminal has dealt with: the session stopped waiting,
    /// or the hook process went away.
    pub fn retract_resolved(&self, is_waiting: impl Fn(&str) -> bool) {
        let mut state = self.state.lock().unwrap();
        let State { held, not_waiting } = &mut *state;
        let before: usize = held.values().map(Vec::len).sum();
        for (session, requests) in held.iter_mut() {
            requests.retain(|held| !hung_up(&held.connection));
            if is_waiting(session) {
                not_waiting.remove(session);
            } else if not_waiting.entry(session.clone()).or_insert_with(Instant::now).elapsed() > RESOLVED_GRACE {
                requests.clear();
            }
        }
        held.retain(|_, requests| !requests.is_empty());
        not_waiting.retain(|session, _| held.contains_key(session));
        let changed = held.values().map(Vec::len).sum::<usize>() != before;
        drop(state);
        if changed {
            (self.on_change)();
        }
    }

    pub fn retract_completed(&self, session: &str, tool_use: &str) {
        self.retract(session, |held| held.tool_use.as_deref() == Some(tool_use));
    }

    pub fn retract_all(&self, session: &str) {
        self.retract(session, |_| true);
    }

    fn retract(&self, session: &str, matches: impl Fn(&Held) -> bool) {
        let mut state = self.state.lock().unwrap();
        let Some(requests) = state.held.get_mut(&key(session)) else { return };
        let before = requests.len();
        requests.retain(|held| !matches(held));
        let changed = requests.len() != before;
        drop(state);
        if changed {
            (self.on_change)();
        }
    }
}

/// The hook half-closes after writing, so end-of-file means nothing; Linux
/// reports a hang-up only once the whole socket is gone.
#[cfg(target_os = "linux")]
fn hung_up(connection: &UnixStream) -> bool {
    use std::os::fd::AsRawFd;
    let mut poll = libc::pollfd { fd: connection.as_raw_fd(), events: 0, revents: 0 };
    unsafe { libc::poll(&mut poll, 1, 0) > 0 && poll.revents & (libc::POLLHUP | libc::POLLERR) != 0 }
}

#[cfg(not(target_os = "linux"))]
fn hung_up(_: &UnixStream) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Shutdown;

    const SESSION: &str = "abcdef12-0000-4000-8000-00000000000f";

    fn ask(path: &Path, bridge: &Bridge, json: Value) -> (UnixStream, Card) {
        let before = bridge.pending(SESSION).len();
        let mut hook = UnixStream::connect(path).unwrap();
        write!(hook, "/x/{SESSION}.jsonl\n{json}\n").unwrap();
        hook.shutdown(Shutdown::Write).unwrap();
        let start = Instant::now();
        while bridge.pending(SESSION).len() == before {
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(5));
        }
        (hook, bridge.pending(SESSION).pop().unwrap())
    }

    fn reply(mut hook: UnixStream) -> Value {
        let mut text = String::new();
        hook.read_to_string(&mut text).unwrap();
        if text.is_empty() { Value::Null } else { serde_json::from_str::<Value>(&text).unwrap()["hookSpecificOutput"]["decision"].take() }
    }

    #[test]
    fn a_hook_waits_for_the_phone_and_gets_its_decision() {
        let path = PathBuf::from(format!("/tmp/fcb-{}/companion.sock", std::process::id()));
        let bridge = Bridge::new(|| {});
        bridge.start(&path).unwrap();
        assert!(bridge.is_serving());
        assert!(Bridge::new(|| {}).start(&path).is_err(), "a second host must not take the socket over");
        assert!(bridge.is_serving());

        let bash = json!({"tool_name": "Bash", "tool_input": {"command": "ls"}, "tool_use_id": "t1"});
        let (hook, card) = ask(&path, &bridge, bash.clone());
        assert_eq!(card.attention_summary(), "Allow ls?");
        bridge.retract_resolved(|_| true);
        // The phone sends the id in its own case.
        assert_eq!(bridge.answer(&SESSION.to_uppercase(), &card.id.to_lowercase(), &Answer::Allow {}), Outcome::Accepted);
        assert_eq!(reply(hook), json!({"behavior": "allow"}));
        assert_eq!(bridge.answer(SESSION, &card.id, &Answer::Allow {}), Outcome::AlreadyAnswered);

        let question = json!({"tool_name": "AskUserQuestion", "tool_input": {"questions": [{"question": "Which?", "options": [{"label": "A"}]}]}});
        let (hook, card) = ask(&path, &bridge, question);
        let answers = vec![crate::model::QuestionAnswer { step: "q0".into(), selected: vec!["A".into()], other: Some("B".into()) }];
        bridge.answer(SESSION, &card.id, &Answer::QuestionAnswers { answers });
        assert_eq!(reply(hook)["updatedInput"]["answers"], json!({"Which?": "A, B"}));

        let codex = json!({"flotilla_provider": "codex", "request": bash});
        let (hook, card) = ask(&path, &bridge, codex);
        assert_eq!(bridge.answer(SESSION, &card.id, &Answer::AlwaysAllow {}), Outcome::AlreadyAnswered);
        assert!(bridge.has_pending(SESSION), "an answer Codex can't take must keep the dialog");
        bridge.retract_completed(SESSION, "t1");
        assert_eq!(reply(hook), Value::Null);
        assert!(!bridge.has_pending(SESSION));
        bridge.stop();
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
