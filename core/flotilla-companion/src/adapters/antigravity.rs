//! Antigravity has no API for a running TUI. Its log says which dialogs are
//! open; the screen supplies the current keys and option labels.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flotilla_core::domain::SessionStatus;
use flotilla_core::hooks::config::{ANTIGRAVITY_QUEUE_SUFFIX, event_file_path};
use serde_json::{Value, json};

use super::{Adapter, Ctx, DIALOG_OPEN, TERMINAL_DIALOG_OPEN, WRONG_ANSWER, pasted};
use crate::model::{Answer, Card, Kind, Outcome, Permission, Plan, Step, choices, list};
use crate::transcript::Transcript;

const RECENT_EVENTS: u64 = 64 * 1024;

#[derive(Clone)]
struct Request {
    conversation: String,
    step: i64,
    tool: String,
    card: Card,
}

impl Request {
    fn is_plan(&self) -> bool {
        matches!(self.card.kind, Kind::Plan { .. })
    }
}

#[derive(Default)]
struct State {
    requests: Vec<Request>,
    reported_stops: HashSet<String>,
    live: Transcript,
}

pub struct Antigravity {
    ctx: Arc<Ctx>,
    log: PathBuf,
    events: PathBuf,
    state: Mutex<State>,
}

fn is_open(log: &str, step: i64, conversation: &str) -> bool {
    let lines: Vec<&str> = log.lines().collect();
    let names_step = |line: &str, prefix: &str| {
        line.match_indices(prefix).any(|(at, _)| !line[at + prefix.len()..].starts_with(|c: char| c.is_ascii_digit()))
    };
    let surfaced = lines.iter().rposition(|line| {
        line.contains("Surfacing")
            && names_step(line, &format!("step {step}"))
            && (line.contains("tool confirmation") || line.contains("ask_question"))
    });
    let Some(surfaced) = surfaced else { return false };
    !lines[surfaced + 1..].iter().any(|line| {
        (line.contains(&format!("stepIdx={step},")) && line.contains(&format!("convID={conversation}")))
            || (line.contains("AskQuestion response") && line.contains(&format!("step {step} ")))
            || line.contains("Interrupt cleared pending tool confirmation")
    })
}

#[derive(Debug, Clone, PartialEq)]
struct Choice {
    key: u8,
    label: String,
    highlighted: bool,
}

fn choice(line: &str) -> Option<Choice> {
    let line = line.trim_start();
    let unmarked = line.trim_start_matches(['›', '❯', '>']);
    let rest = unmarked.trim_start();
    let key = *rest.as_bytes().first().filter(|byte| (b'1'..=b'9').contains(byte))?;
    let rest = &rest[1..];
    let label = rest.strip_prefix(['.', ')']).or_else(|| {
        let checkbox = rest.strip_prefix(char::is_whitespace)?.trim_start();
        checkbox.strip_prefix("[ ]").or(checkbox.strip_prefix("[x]"))
    })?;
    let label = label.strip_prefix(char::is_whitespace)?.trim();
    (!label.is_empty()).then(|| Choice { key, label: label.into(), highlighted: unmarked != line })
}

/// The options of the last numbered block: earlier dialogs can linger above.
fn options(screen: &str) -> Vec<Choice> {
    let mut block = Vec::new();
    for choice in screen.lines().filter_map(choice) {
        if choice.key == b'1' {
            block.clear();
        }
        block.push(choice);
    }
    block
}

fn failure_message(payload: &Value) -> Option<String> {
    if let Some(error) = payload["error"].as_str().filter(|error| !error.is_empty()) {
        return Some(format!("Antigravity stopped: {error}"));
    }
    let reason = payload["terminationReason"].as_str().unwrap_or("").to_lowercase();
    reason.contains("max_steps").then(|| "Antigravity stopped: it reached its step limit.".into())
}

fn question_steps(arguments: &Value) -> Vec<Step> {
    let questions = arguments["questions"].as_array().cloned().unwrap_or_else(|| vec![arguments.clone()]);
    let multiple = |question: &Value| {
        ["is_multi_select", "multiple", "multiSelect"].iter().find_map(|key| question[key].as_bool()).unwrap_or(false)
    };
    questions
        .iter()
        .enumerate()
        .map(|(index, question)| Step {
            id: index.to_string(),
            header: question["header"].as_str().unwrap_or("Question").into(),
            prompt: question["question"].as_str().or(question["prompt"].as_str()).unwrap_or("Question").into(),
            options: choices(&question["options"]),
            allows_multiple: multiple(question),
            allows_free_text: None,
        })
        .collect()
}

impl Antigravity {
    pub fn new(ctx: Arc<Ctx>, log: String) -> Self {
        let events = event_file_path(&ctx.id, &ctx.support);
        Self { ctx, log: log.into(), events, state: Mutex::default() }
    }

    fn log(&self) -> String {
        fs::read(&self.log).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default()
    }

    fn recent_events(&self) -> String {
        let read = || -> std::io::Result<String> {
            let mut file = File::open(&self.events)?;
            let start = file.metadata()?.len().saturating_sub(RECENT_EVENTS);
            file.seek(SeekFrom::Start(start))?;
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            let text = String::from_utf8_lossy(&bytes).into_owned();
            // The first line is cut off unless this is the whole file.
            Ok(if start == 0 { text } else { text.split_once('\n').map_or("", |(_, rest)| rest).into() })
        };
        read().unwrap_or_default()
    }

    /// A card for a hook event that opened a dialog still on screen.
    fn request(&self, event: &Value, log: &str) -> Option<Request> {
        let payload = &event["payload"];
        let (step, conversation) = (payload["stepIdx"].as_i64()?, payload["conversationId"].as_str()?);
        let (tool, arguments) = (payload["toolCall"]["name"].as_str()?, &payload["toolCall"]["args"]);
        arguments.as_object()?;
        let argument = |key: &str| arguments[key].as_str().map(String::from);
        let kind = if event["event"] == "PostToolUse" {
            if tool != "write_to_file" || arguments["ArtifactMetadata"]["RequestFeedback"] != true {
                return None;
            }
            let title = argument("TargetFile").unwrap_or("Review the plan".into());
            Kind::Plan { plan: Plan { title, markdown: argument("CodeContent").unwrap_or_default() } }
        } else if event["event"] != "PreToolUse" || !is_open(log, step, conversation) {
            return None;
        } else if tool == "ask_question" {
            Kind::Question { steps: question_steps(arguments) }
        } else {
            let summary = argument("CommandLine").or(argument("TargetFile")).unwrap_or(tool.into());
            Kind::Permission { request: Permission { tool: tool.into(), summary, detail: argument("CodeContent"), ..Permission::default() } }
        };
        let main = self.ctx.session().agent_session_id;
        let subagent = main.filter(|main| main != conversation).map(|_| "Antigravity subagent".into());
        Some(Request { conversation: conversation.into(), step, tool: tool.into(), card: Card::new(kind, subagent) })
    }

    fn forget(&self, card: &str) {
        self.state.lock().unwrap().requests.retain(|request| request.card.id != card);
    }

    fn submit(&self, text: &str) -> Result<(), String> {
        let screen = self.ctx.screen().filter(|screen| !screen.contains("Write-in...") && !screen.contains("Persist"));
        if screen.is_none() {
            return Err(TERMINAL_DIALOG_OPEN.into());
        }
        if self.ctx.session().status != Some(SessionStatus::Working) {
            // Kill and yank keep a draft typed at the computer.
            return self.ctx.send(format!("\x01\x0b{}\r\x19", pasted(text)).as_bytes());
        }
        // Mid-turn, a hook injects the prompt at the next step.
        let queue = PathBuf::from(format!("{}{ANTIGRAVITY_QUEUE_SUFFIX}", self.events.display()));
        let queued = fs::read(&queue).ok().and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
        let mut queued = queued.filter(Value::is_object).unwrap_or_else(|| json!({}));
        let mut steps = list(&queued["injectSteps"]).to_vec();
        steps.push(json!({"userMessage": text}));
        queued["injectSteps"] = steps.into();
        let temporary = queue.with_extension("writing");
        fs::write(&temporary, queued.to_string())
            .and_then(|()| fs::rename(&temporary, &queue))
            .map_err(|error| error.to_string())
    }
}

/// The keys that pick an answer in the dialog on screen.
fn keys(request: &Request, answer: &Answer, screen: &str) -> Result<String, String> {
    let options = options(screen);
    let key = |choice: &Choice| char::from(choice.key).to_string();
    match (&request.card.kind, answer) {
        (Kind::Permission { request: permission }, _) => {
            if !screen.contains(&permission.summary) && !screen.contains(&request.tool) {
                return Err("The terminal dialog changed. Try again.".into());
            }
            let has = |choice: &Choice, word: &str| choice.label.to_lowercase().contains(word);
            let picked = match answer {
                Answer::DenyAndStop {} => return Ok("\x1b".into()),
                Answer::Allow {} | Answer::AllowWithNote { .. } => {
                    options.iter().find(|choice| choice.label.starts_with("Yes") && !has(choice, "always"))
                }
                Answer::AlwaysAllow {} => options
                    .iter()
                    .find(|choice| has(choice, "always") && has(choice, "conversation") && !has(choice, "persist")),
                Answer::Deny {} | Answer::DenyWithNote { .. } => options.iter().find(|choice| choice.label.starts_with("No")),
                _ => return Err(WRONG_ANSWER.into()),
            };
            let picked = picked.ok_or("This dialog doesn't offer that action.")?;
            let (Answer::AllowWithNote { note } | Answer::DenyWithNote { note }) = answer else { return Ok(key(picked)) };
            // Tab on the highlighted option opens its note field.
            let current = options.iter().find(|choice| choice.highlighted).ok_or("The highlighted option isn't available.")?;
            let arrow = if picked.key >= current.key { "\x1b[B" } else { "\x1b[A" };
            Ok(format!("{}\t{}\r", arrow.repeat(picked.key.abs_diff(current.key).into()), pasted(note)))
        }
        (Kind::Question { steps }, Answer::QuestionAnswers { answers }) => {
            let step = steps.first().filter(|step| screen.contains(&step.prompt)).ok_or("The question changed. Try again.")?;
            let value = answers.iter().find(|answer| answer.step == step.id).ok_or("The question changed. Try again.")?;
            let mut keys = String::new();
            for label in &value.selected {
                let shown = |choice: &&Choice| choice.label == *label || choice.label.starts_with(&format!("{label} "));
                keys += &key(options.iter().find(shown).ok_or("The question options changed.")?);
            }
            if let Some(other) = value.other.as_ref().filter(|other| !other.is_empty()) {
                let write_in = options.iter().find(|choice| choice.label.to_lowercase().contains("write-in"));
                keys += &format!("{}{}\r", key(write_in.ok_or("This question has no write-in option.")?), pasted(other));
            } else if step.allows_multiple {
                keys += "\r";
            }
            if keys.is_empty() { Err("Answer every question.".into()) } else { Ok(keys) }
        }
        _ => Err(WRONG_ANSWER.into()),
    }
}

impl Adapter for Antigravity {
    fn refresh(&self) -> Result<(), String> {
        let log = self.log();
        let known: Vec<_> = {
            let mut state = self.state.lock().unwrap();
            state.requests.retain(|request| request.is_plan() || is_open(&log, request.step, &request.conversation));
            state.requests.iter().map(|request| (request.step, request.conversation.clone())).collect()
        };
        let mut found: Vec<Request> = Vec::new();
        for line in self.recent_events().lines() {
            // Most lines can't hold a dialog, a plan or a failure.
            if !["\"Stop\"", "PreToolUse", "PostToolUse"].iter().any(|name| line.contains(name)) {
                continue;
            }
            let Ok(event) = serde_json::from_str::<Value>(line) else { continue };
            if event["event"] == "Stop" {
                if let Some(message) = failure_message(&event["payload"]) {
                    let mut state = self.state.lock().unwrap();
                    if state.reported_stops.insert(line.into()) {
                        state.live.push_failure(&message);
                    }
                }
                continue;
            }
            let Some(request) = self.request(&event, &log) else { continue };
            let is_known = known.iter().any(|(step, conversation)| (*step, conversation) == (request.step, &request.conversation));
            if !is_known && !found.iter().any(|other| (other.step, &other.conversation) == (request.step, &request.conversation)) {
                found.push(request);
            }
        }
        // A granted dialog can open and close within one pass.
        if found.iter().any(|request| !request.is_plan()) {
            std::thread::sleep(Duration::from_millis(300));
            let log = self.log();
            found.retain(|request| request.is_plan() || is_open(&log, request.step, &request.conversation));
        }
        let mut state = self.state.lock().unwrap();
        state.requests.extend(found);
        if let Some(retry) = log.lines().rev().find(|line| line.to_lowercase().contains("retry")) {
            let number = retry.rsplit(|c: char| !c.is_ascii_digit()).find(|digits| !digits.is_empty());
            state.live.retry = number.and_then(|digits| digits.parse().ok());
        }
        Ok(())
    }

    fn prompt(&self, text: &str) -> Result<(), String> {
        if self.pending().is_empty() { self.submit(text) } else { Err(DIALOG_OPEN.into()) }
    }

    fn stop(&self) -> Result<(), String> {
        self.ctx.send(b"\x1b")
    }

    fn answer(&self, card: &str, answer: &Answer) -> Result<Outcome, String> {
        let request = self.state.lock().unwrap().requests.iter().find(|request| request.card.id.eq_ignore_ascii_case(card)).cloned();
        let Some(request) = request else { return Ok(Outcome::AlreadyAnswered) };
        if let Kind::Plan { plan } = &request.card.kind {
            let message = match answer {
                Answer::ApprovePlan { .. } => format!("[Approved] {}", plan.title),
                Answer::RevisePlan { note } => note.clone(),
                _ => return Err(WRONG_ANSWER.into()),
            };
            self.submit(&message)?;
            self.forget(&request.card.id);
            return Ok(Outcome::Accepted);
        }
        let screen = self.ctx.screen().ok_or("The provider connection is unavailable.")?;
        let still_open = || is_open(&self.log(), request.step, &request.conversation);
        if !still_open() {
            self.forget(&request.card.id);
            return Ok(Outcome::AlreadyAnswered);
        }
        let keys = keys(&request, answer, &screen)?;
        // Checked right before typing: once answered at the computer, these
        // digits would land in the composer.
        if !still_open() {
            return Ok(Outcome::AlreadyAnswered);
        }
        self.ctx.send(keys.as_bytes())?;
        Ok(Outcome::Accepted)
    }

    fn pending(&self) -> Vec<Card> {
        self.state.lock().unwrap().requests.iter().map(|request| request.card.clone()).collect()
    }

    fn live(&self) -> Transcript {
        self.state.lock().unwrap().live.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialogs_open_and_close_with_the_log() {
        let open = "I Surfacing tool confirmation for step 12";
        assert!(is_open(open, 12, "c"));
        assert!(!is_open(open, 1, "c"), "step 1 is not step 12");
        assert!(!is_open(&format!("{open}\nresolved stepIdx=12, convID=c"), 12, "c"));
        assert!(is_open(&format!("{open}\nresolved stepIdx=12, convID=other"), 12, "c"));
        assert!(!is_open(&format!("{open}\nInterrupt cleared pending tool confirmation"), 12, "c"));
    }

    #[test]
    fn answers_become_the_keys_on_screen() {
        let screen = "1. Old\nrm -rf x\n❯ 1. Yes\n  2. Yes, and always allow in this conversation\n  3) No";
        let card = Card::new(Kind::Permission { request: Permission { tool: "run".into(), summary: "rm -rf x".into(), ..Default::default() } }, None);
        let request = Request { conversation: "c".into(), step: 1, tool: "run".into(), card };
        let press = |answer: Answer| keys(&request, &answer, screen).unwrap();
        assert_eq!(press(Answer::Allow {}), "1");
        assert_eq!(press(Answer::AlwaysAllow {}), "2");
        assert_eq!(press(Answer::Deny {}), "3");
        assert_eq!(press(Answer::DenyWithNote { note: "why".into() }), "\x1b[B\x1b[B\t\x1b[200~why\x1b[201~\r");
        assert!(keys(&request, &Answer::Allow {}, "something else").is_err());
        assert_eq!(options("1 [x] Tests\n2 [ ] Docs").len(), 2);
    }
}
