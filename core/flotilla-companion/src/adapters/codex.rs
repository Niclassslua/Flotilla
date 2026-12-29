//! Codex: a second client of the app-server that the session's TUI uses.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, Weak};

use flotilla_core::domain::SessionStatus;
use serde_json::{Value, json};

use super::rpc::{Rpc, RpcError};
use super::{Adapter, Ctx, DIALOG_OPEN, WRONG_ANSWER};
use crate::model::{Answer, Card, Kind, Outcome, Permission, Plan, QuestionAnswer, Step, choices, effort_name, list, new_id, text};
use crate::transcript::Transcript;

const ASYNC_QUESTION: &str = "asyncQuestion";
const PLAN: &str = "plan";
const FILE_APPROVAL: &str = "item/fileChange/requestApproval";
const COMMAND_APPROVAL: &str = "item/commandExecution/requestApproval";
const USER_INPUT: &str = "item/tool/requestUserInput";

#[derive(Clone)]
struct Request {
    /// The server's request id, or the item id for questions and plans.
    id: Value,
    method: String,
    thread: String,
    item: Option<String>,
    card: Card,
}

impl Request {
    /// Not a server request: answered by the user's next message.
    fn is_turn_interaction(&self) -> bool {
        [ASYNC_QUESTION, PLAN].contains(&self.method.as_str())
    }
}

struct State {
    thread: Option<String>,
    subscribed: Option<String>,
    turn: Option<String>,
    model: String,
    effort: Option<String>,
    requests: Vec<Request>,
    edits: HashMap<(String, String), Permission>,
    /// Codex drops a request once it accepts the answer; the session's stored
    /// status follows a moment later.
    suppress: bool,
    live: Transcript,
}

pub struct Codex {
    ctx: Arc<Ctx>,
    endpoint: String,
    rpc: Mutex<Option<Arc<Rpc>>>,
    state: Mutex<State>,
    this: Weak<Self>,
}

fn string(value: &Value) -> Option<String> {
    value.as_str().map(Into::into)
}

fn message(error: RpcError) -> String {
    error.message
}

fn input(text: &str) -> Value {
    json!([{"type": "text", "text": text, "text_elements": []}])
}

impl State {
    fn subagent(&self, thread: &str) -> Option<String> {
        self.thread.as_deref().filter(|main| *main != thread).map(|_| "Codex subagent".into())
    }

    fn remember_edit(&mut self, item: &Value, thread: &str) {
        let changes = list(&item["changes"]);
        let Some(id) = item["id"].as_str().filter(|_| item["type"] == "fileChange" && item["status"] == "inProgress") else { return };
        if changes.is_empty() {
            return;
        }
        let paths: Vec<_> = changes.iter().filter_map(|change| change["path"].as_str()).collect();
        let detail: Vec<_> = changes.iter().map(|change| format!("{}\n{}", text(&change["path"]), text(&change["diff"]))).collect();
        let preview = Permission { tool: "Edit".into(), summary: paths.join(", "), detail: Some(detail.join("\n\n")), ..Permission::default() };
        // Resuming can replay an open request before its item arrives.
        for request in &mut self.requests {
            if request.method == FILE_APPROVAL && request.thread == thread && request.item.as_deref() == Some(id) {
                request.card.kind = Kind::Permission { request: preview.clone() };
            }
        }
        self.edits.insert((thread.into(), id.into()), preview);
    }

    /// Cards for questions and plans that arrive as ordinary items.
    fn restore(&mut self, item: &Value, thread: &str) {
        let known = |state: &Self, method: &str| state.requests.iter().any(|request| request.method == method && request.id == item["id"]);
        let questions = list(&item["questions"]);
        if item["type"] == "agentMessage" && item["delivery"] == "async" && !questions.is_empty() && !known(self, ASYNC_QUESTION) {
            let steps = questions.iter().enumerate().map(|(index, question)| Step {
                id: index.to_string(),
                header: "Question".into(),
                prompt: text(&question["title"]),
                options: choices(&question["options"]),
                allows_multiple: false,
                allows_free_text: Some(true),
            });
            self.push(item["id"].clone(), ASYNC_QUESTION, thread, None, Kind::Question { steps: steps.collect() });
        }
        let markdown = text(&item["text"]);
        if item["type"] == "plan" && !markdown.trim().is_empty() && !known(self, PLAN) {
            self.requests.retain(|request| request.method != PLAN);
            let plan = Plan { title: "Implement this plan?".into(), markdown };
            self.push(item["id"].clone(), PLAN, thread, None, Kind::Plan { plan });
        }
    }

    fn push(&mut self, id: Value, method: &str, thread: &str, item: Option<String>, kind: Kind) {
        let card = Card::new(kind, self.subagent(thread));
        self.requests.push(Request { id, method: method.into(), thread: thread.into(), item, card });
    }

    fn approval(&self, method: &str, params: &Value, thread: &str) -> Kind {
        let reason = string(&params["reason"]);
        let permission = |tool: &str, summary: Option<String>, fallback: &str, detail: Option<String>| Kind::Permission {
            // Codex accepts "for this session" even when it doesn't list it.
            request: Permission { tool: tool.into(), summary: summary.or(reason.clone()).unwrap_or(fallback.into()), detail: detail.or(reason.clone()), ..Permission::default() },
        };
        match method {
            USER_INPUT => {
                let steps: Vec<_> = list(&params["questions"])
                    .iter()
                    .map(|question| Step {
                        id: string(&question["id"]).unwrap_or_else(new_id),
                        header: question["header"].as_str().unwrap_or("Question").into(),
                        prompt: text(&question["question"]),
                        options: choices(&question["options"]),
                        allows_multiple: question["isMultiple"].as_bool().unwrap_or(false),
                        allows_free_text: Some(question["isOther"] == true || list(&question["options"]).is_empty()),
                    })
                    .collect();
                if steps.is_empty() { Kind::NeedsTerminal { dialog_title: "Question".into() } } else { Kind::Question { steps } }
            }
            COMMAND_APPROVAL | FILE_APPROVAL => {
                let edit = params["itemId"].as_str().and_then(|item| self.edits.get(&(thread.into(), item.into())));
                let summary = string(&params["command"]).or(edit.map(|edit| edit.summary.clone()));
                let tool = if method == COMMAND_APPROVAL { "Command" } else { "Edit" };
                permission(tool, summary, "File changes", edit.and_then(|edit| edit.detail.clone()))
            }
            // The older protocol's dialogs, which some paths still use.
            "applyPatchApproval" => {
                let changes = params["fileChanges"].as_object().cloned().unwrap_or_default();
                let paths: Vec<_> = changes.keys().cloned().collect();
                let detail = changes.iter().filter_map(|(path, change)| Some(format!("{path}\n{}", change["unified_diff"].as_str()?)));
                let detail = detail.collect::<Vec<_>>().join("\n\n");
                permission("Edit", (!paths.is_empty()).then(|| paths.join(", ")), "File changes", (!detail.is_empty()).then_some(detail))
            }
            "execCommandApproval" => {
                let command = params["command"].as_array().map(|words| words.iter().map(text).collect::<Vec<_>>().join(" "));
                permission("Command", command, "Command", None)
            }
            // Others reply in another shape; a wrong reply is worse than none.
            _ => Kind::NeedsTerminal { dialog_title: reason.unwrap_or("Codex permission".into()) },
        }
    }

    fn receive(&mut self, message: &Value) {
        let (Some(method), params) = (message["method"].as_str(), &message["params"]) else { return };
        let thread = params["threadId"].as_str().unwrap_or("");
        let item = &params["item"];
        if method == "item/started" {
            return self.remember_edit(item, thread);
        }
        if let Some(id) = item["id"].as_str().filter(|_| method == "item/completed") {
            self.edits.remove(&(thread.into(), id.into()));
        }
        let is_request = method.ends_with("requestApproval") || [USER_INPUT, "applyPatchApproval", "execCommandApproval"].contains(&method);
        if is_request && !message["id"].is_null() {
            // This server belongs to this session, so a subagent's requests do too.
            if !self.requests.iter().any(|request| request.method == method && request.id == message["id"]) {
                let kind = self.approval(method, params, thread);
                self.push(message["id"].clone(), method, thread, string(&params["itemId"]), kind);
                self.thread.get_or_insert_with(|| thread.into());
                if let Some(turn) = string(&params["turnId"]).filter(|_| self.thread.as_deref() == Some(thread)) {
                    self.turn = Some(turn);
                }
            }
            return;
        }
        if method == "serverRequest/resolved" {
            return self.requests.retain(|request| request.is_turn_interaction() || request.id != params["requestId"]);
        }
        if !thread.is_empty() && *self.thread.get_or_insert_with(|| thread.into()) != thread {
            return;
        }
        match method {
            "thread/settings/updated" => {
                let settings = &params["threadSettings"];
                self.model = string(&settings["model"]).unwrap_or(std::mem::take(&mut self.model));
                self.effort = string(&settings["effort"]).or(self.effort.take());
            }
            "turn/started" => {
                self.turn = string(&params["turn"]["id"]);
                // Whoever started it answered or passed over what was open,
                // and an earlier failure is over.
                self.requests.retain(|request| !request.is_turn_interaction());
                self.live.events.clear();
            }
            "turn/completed" => {
                let completed = string(&params["turn"]["id"]);
                if completed.is_some() && self.turn.is_some() && completed != self.turn {
                    return;
                }
                self.turn = None;
                (self.live.streaming, self.live.retry, self.live.stopping) = (None, None, false);
                let error = &params["turn"]["error"];
                if error.is_object() {
                    self.live.push_failure(error["message"].as_str().unwrap_or("Codex turn failed."));
                }
            }
            "item/agentMessage/delta" => {
                self.live.streaming.get_or_insert_default().push_str(params["delta"].as_str().unwrap_or(""));
            }
            "item/completed" => {
                if item["type"] == "agentMessage" {
                    self.live.streaming = None;
                }
                self.restore(item, thread);
            }
            // Repeated as a failed `turn/completed` unless Codex retries.
            "error" if params["willRetry"] == true => self.live.retry = Some(self.live.retry.unwrap_or(0) + 1),
            _ => {}
        }
    }
}

/// `{stepID: {"answers": […]}}`, checked against what was asked.
fn mapped_answers(steps: &[Step], answers: &[QuestionAnswer]) -> Result<Vec<(String, Vec<String>)>, String> {
    steps
        .iter()
        .map(|step| {
            let answer = answers.iter().find(|answer| answer.step == step.id).ok_or("Answer every question.")?;
            let values = answer.values();
            if values.is_empty() {
                return Err("Answer every question.".into());
            }
            let offered = answer.selected.iter().all(|label| step.options.iter().any(|option| option.label == *label));
            let wrote = values.len() > answer.selected.len();
            if !offered || (values.len() > 1 && !step.allows_multiple) || (wrote && step.allows_free_text == Some(false)) {
                return Err(WRONG_ANSWER.into());
            }
            Ok((step.id.clone(), values))
        })
        .collect()
}

/// The reply to an approval, and a note to send after it.
fn decision(method: &str, answer: &Answer) -> Result<(Value, Option<String>), String> {
    if ["applyPatchApproval", "execCommandApproval"].contains(&method) {
        let denied = |reason: &str| json!({"denied": {"rejection": reason}});
        return Ok(match answer {
            Answer::Allow {} => ("approved".into(), None),
            Answer::AlwaysAllow {} => ("approved_for_session".into(), None),
            Answer::Deny {} => (denied(""), None),
            Answer::DenyAndStop {} => ("abort".into(), None),
            Answer::AllowWithNote { note } => ("approved".into(), Some(note.clone())),
            Answer::DenyWithNote { note } => (denied(note), None),
            _ => return Err(WRONG_ANSWER.into()),
        });
    }
    Ok(match answer {
        Answer::Allow {} => ("accept".into(), None),
        Answer::AlwaysAllow {} => ("acceptForSession".into(), None),
        Answer::Deny {} => ("decline".into(), None),
        Answer::DenyAndStop {} => ("cancel".into(), None),
        Answer::AllowWithNote { note } => ("accept".into(), Some(note.clone())),
        Answer::DenyWithNote { note } => ("decline".into(), Some(note.clone())),
        _ => return Err(WRONG_ANSWER.into()),
    })
}

impl Codex {
    pub fn new(ctx: Arc<Ctx>, endpoint: String) -> Arc<Self> {
        let session = ctx.session();
        let state = State {
            thread: session.agent_session_id,
            subscribed: None,
            turn: None,
            model: session.model.unwrap_or("gpt-5.6".into()),
            effort: session.effort.map(|effort| effort_name(effort).into()),
            requests: vec![],
            edits: HashMap::new(),
            suppress: false,
            live: Transcript::default(),
        };
        Arc::new_cyclic(|this| Self { ctx, endpoint, rpc: Mutex::default(), state: Mutex::new(state), this: this.clone() })
    }

    fn rpc(&self) -> Result<Arc<Rpc>, String> {
        let mut slot = self.rpc.lock().unwrap();
        if let Some(rpc) = slot.as_ref().filter(|rpc| !rpc.is_closed()) {
            return Ok(rpc.clone());
        }
        {
            // Open requests belong to the lost connection and are replayed.
            let mut state = self.state.lock().unwrap();
            state.subscribed = None;
            state.requests.retain(Request::is_turn_interaction);
        }
        let this = self.this.clone();
        let rpc = Rpc::connect(&self.endpoint, move |message| {
            if let Some(this) = this.upgrade() {
                this.state.lock().unwrap().receive(&message);
                (this.ctx.on_change)();
            }
        })?;
        *slot = Some(rpc.clone());
        Ok(rpc)
    }

    /// The conversation in this session's directory that isn't a subagent's.
    fn find_thread(&self, rpc: &Rpc) -> Result<Option<String>, String> {
        let real = |path: &str| Path::new(path).canonicalize().ok();
        let directory = real(&self.ctx.session().working_directory);
        let loaded = rpc.request("thread/loaded/list", json!({})).map_err(message)?;
        Ok(list(&loaded["data"]).iter().filter_map(Value::as_str).find_map(|id| {
            let result = rpc.request("thread/read", json!({"threadId": id, "includeTurns": false})).ok()?;
            let thread = &result["thread"];
            (real(thread["cwd"].as_str()?) == directory && !thread["source"].is_object()).then(|| id.into())
        }))
    }

    /// Resuming subscribes this client. A blank thread can't be resumed yet;
    /// the next refresh tries again.
    fn subscribe(&self, rpc: &Rpc, thread: &str) {
        let page = json!({"limit": 1, "sortDirection": "desc", "itemsView": "full"});
        let Ok(result) = rpc.request("thread/resume", json!({"threadId": thread, "excludeTurns": true, "initialTurnsPage": page})) else { return };
        let mut state = self.state.lock().unwrap();
        state.subscribed = Some(thread.into());
        state.model = string(&result["model"]).unwrap_or(std::mem::take(&mut state.model));
        state.effort = string(&result["reasoningEffort"]).or(state.effort.take());
        let latest = list(&result["initialTurnsPage"]["data"]).first().or(list(&result["thread"]["turns"]).last());
        let Some(latest) = latest else { return };
        state.turn = string(&latest["id"]).filter(|_| latest["status"] == "inProgress");
        // Only the latest turn can still be waiting for an answer.
        let items = list(&latest["items"]);
        state.requests.retain(|request| !request.is_turn_interaction() || items.iter().any(|item| item["id"] == request.id));
        for item in items {
            state.remember_edit(item, thread);
            state.restore(item, thread);
        }
    }

    fn submit(&self, text: &str, thread: &str) -> Result<(), String> {
        let rpc = self.rpc()?;
        let (main, turn) = {
            let state = self.state.lock().unwrap();
            (state.thread.as_deref() == Some(thread), state.turn.clone())
        };
        if let Some(turn) = turn.filter(|_| main) {
            match rpc.request("turn/steer", json!({"threadId": thread, "expectedTurnId": turn, "input": input(text)})) {
                Ok(_) => return Ok(()),
                // The turn ended meanwhile. Only a refusal may be retried: after
                // a timeout the text might already have arrived.
                Err(error) if error.code == Some(-32600) => {}
                Err(error) => return Err(error.message),
            }
        }
        let started = rpc.request("turn/start", json!({"threadId": thread, "input": input(text)})).map_err(message)?;
        if main {
            self.state.lock().unwrap().turn = string(&started["turn"]["id"]);
        }
        Ok(())
    }

    fn answer_plan(&self, request: &Request, answer: &Answer) -> Result<Outcome, String> {
        let text = match answer {
            Answer::ApprovePlan { .. } => "Implement the plan.",
            Answer::RevisePlan { note } => note,
            _ => return Err(WRONG_ANSWER.into()),
        };
        if self.state.lock().unwrap().turn.is_some() {
            return Err("Codex is still finishing the plan. Try again shortly.".into());
        }
        let screen = self.ctx.screen().unwrap_or_default();
        let markers = ["Implement this plan?", "Yes, implement this plan", "No, stay in Plan mode", "esc to go back"];
        if markers.iter().all(|marker| screen.contains(marker)) {
            // The TUI's own menu. Closed before the turn starts: afterwards
            // Escape would interrupt it.
            self.ctx.send(b"\x1b")?;
        }
        let mut params = json!({"threadId": request.thread, "input": input(text)});
        {
            let state = self.state.lock().unwrap();
            if !state.requests.iter().any(|open| open.card.id == request.card.id) {
                return Ok(Outcome::AlreadyAnswered);
            }
            if matches!(answer, Answer::ApprovePlan { .. }) {
                let effort = state.effort.as_deref().unwrap_or("medium");
                params["collaborationMode"] = json!({"mode": "default", "settings": {
                    "model": state.model, "reasoning_effort": effort, "developer_instructions": null,
                }});
            }
        }
        let started = self.rpc()?.request("turn/start", params).map_err(message)?;
        self.state.lock().unwrap().turn = string(&started["turn"]["id"]);
        Ok(Outcome::Accepted)
    }
}

impl Adapter for Codex {
    fn refresh(&self) -> Result<(), String> {
        let rpc = self.rpc()?;
        let thread = {
            let mut state = self.state.lock().unwrap();
            if state.thread.is_none() {
                state.thread = self.ctx.session().agent_session_id;
            }
            state.thread.clone()
        };
        let Some(thread) = thread.map_or_else(|| self.find_thread(&rpc), |thread| Ok(Some(thread)))? else { return Ok(()) };
        let subscribed = {
            let mut state = self.state.lock().unwrap();
            state.thread = Some(thread.clone());
            state.subscribed.as_ref() == Some(&thread)
        };
        if !subscribed {
            self.subscribe(&rpc, &thread);
        }
        Ok(())
    }

    fn prompt(&self, text: &str) -> Result<(), String> {
        self.refresh()?;
        if !self.pending().is_empty() {
            return Err(DIALOG_OPEN.into());
        }
        let thread = self.state.lock().unwrap().thread.clone().ok_or("Codex is still starting.")?;
        self.submit(text, &thread)
    }

    fn stop(&self) -> Result<(), String> {
        self.refresh()?;
        let (thread, turn) = {
            let state = self.state.lock().unwrap();
            (state.thread.clone(), state.turn.clone())
        };
        let (Some(thread), Some(turn)) = (thread, turn) else { return Ok(()) };
        self.rpc()?.request("turn/interrupt", json!({"threadId": thread, "turnId": turn})).map(drop).map_err(message)
    }

    fn answer(&self, card: &str, answer: &Answer) -> Result<Outcome, String> {
        let request = self.state.lock().unwrap().requests.iter().find(|request| request.card.id.eq_ignore_ascii_case(card)).cloned();
        let Some(request) = request else { return Ok(Outcome::AlreadyAnswered) };
        let mut follow_up = None;
        match &request.card.kind {
            Kind::Permission { .. } => {
                let (decision, note) = decision(&request.method, answer)?;
                self.rpc()?.reply(&request.id, json!({"decision": decision})).map_err(message)?;
                follow_up = note.filter(|note| !note.is_empty());
                self.state.lock().unwrap().suppress = true;
            }
            Kind::Question { steps } => {
                let Answer::QuestionAnswers { answers } = answer else { return Err(WRONG_ANSWER.into()) };
                let mapped = mapped_answers(steps, answers)?;
                if request.method == ASYNC_QUESTION {
                    // No reply channel: the answer is the user's next message.
                    let lines = steps.iter().zip(&mapped).map(|(step, (_, values))| {
                        if steps.len() == 1 { values.join(", ") } else { format!("{} {}", step.prompt, values.join(", ")) }
                    });
                    self.submit(&lines.collect::<Vec<_>>().join("\n"), &request.thread)?;
                } else {
                    let answers: serde_json::Map<_, _> = mapped.into_iter().map(|(id, values)| (id, json!({"answers": values}))).collect();
                    self.rpc()?.reply(&request.id, json!({"answers": answers})).map_err(message)?;
                    self.state.lock().unwrap().suppress = true;
                }
            }
            Kind::Plan { .. } => {
                if self.answer_plan(&request, answer)? == Outcome::AlreadyAnswered {
                    return Ok(Outcome::AlreadyAnswered);
                }
            }
            Kind::NeedsTerminal { .. } => return Err(WRONG_ANSWER.into()),
        }
        self.state.lock().unwrap().requests.retain(|open| open.card.id != request.card.id);
        // The decision already counts, whatever happens to the note.
        if let Some(note) = follow_up {
            self.submit(&note, &request.thread)?;
        }
        Ok(Outcome::Accepted)
    }

    fn pending(&self) -> Vec<Card> {
        self.state.lock().unwrap().requests.iter().map(|request| request.card.clone()).collect()
    }

    fn live(&self) -> Transcript {
        self.state.lock().unwrap().live.clone()
    }

    fn suppresses_fallback(&self) -> bool {
        let waiting = self.ctx.session().status == Some(SessionStatus::WaitingForInput);
        let mut state = self.state.lock().unwrap();
        state.suppress &= waiting;
        state.suppress
    }

    fn close(&self) {
        if let Some(rpc) = self.rpc.lock().unwrap().take() {
            rpc.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        State {
            thread: Some("t".into()), subscribed: None, turn: None, model: "m".into(), effort: None,
            requests: vec![], edits: HashMap::new(), suppress: false, live: Transcript::default(),
        }
    }

    #[test]
    fn requests_become_cards_and_leave_when_resolved() {
        let mut state = state();
        let changes = json!([{"path": "a.rs", "diff": "+x"}]);
        state.receive(&json!({"method": "item/started", "params": {"threadId": "t", "item": {"type": "fileChange", "id": "i", "status": "inProgress", "changes": changes}}}));
        let ask = json!({"id": 4, "method": FILE_APPROVAL, "params": {"threadId": "t", "itemId": "i", "turnId": "u"}});
        state.receive(&ask);
        state.receive(&ask);
        assert_eq!(state.requests.len(), 1);
        assert_eq!(state.requests[0].card.attention_summary(), "Allow a.rs?");
        assert_eq!(state.turn.as_deref(), Some("u"));
        state.receive(&json!({"id": 5, "method": COMMAND_APPROVAL, "params": {"threadId": "child", "command": "ls"}}));
        assert_eq!(state.requests[1].card.subagent.as_deref(), Some("Codex subagent"));
        state.receive(&json!({"method": "serverRequest/resolved", "params": {"threadId": "t", "requestId": 4}}));
        assert_eq!(state.requests.len(), 1);
        state.receive(&json!({"method": "item/completed", "params": {"threadId": "t", "item": {"type": "plan", "id": "p", "text": "# Do"}}}));
        assert_eq!(state.requests.len(), 2);
        state.receive(&json!({"method": "turn/started", "params": {"threadId": "t", "turn": {"id": "v"}}}));
        assert_eq!(state.requests.len(), 1, "a new turn passes a plan over, not an approval");
    }

    #[test]
    fn answers_are_checked_against_the_question() {
        let step = Step { id: "q".into(), header: String::new(), prompt: String::new(), options: choices(&json!(["A"])), allows_multiple: false, allows_free_text: Some(false) };
        let check = |selected: &[&str], other: Option<&str>| {
            let answer = QuestionAnswer { step: "q".into(), selected: selected.iter().map(|s| s.to_string()).collect(), other: other.map(Into::into) };
            mapped_answers(std::slice::from_ref(&step), &[answer])
        };
        assert_eq!(check(&["A"], Some("  ")).unwrap(), [("q".to_owned(), vec!["A".to_owned()])]);
        assert!(check(&["B"], None).is_err());
        assert!(check(&[], Some("mine")).is_err());
        assert!(check(&[], None).is_err());
        assert_eq!(decision("execCommandApproval", &Answer::Deny {}).unwrap().0, json!({"denied": {"rejection": ""}}));
        assert_eq!(decision(FILE_APPROVAL, &Answer::AlwaysAllow {}).unwrap().0, "acceptForSession");
    }
}
