//! OpenCode: the TUI's own private HTTP server, on loopback with a password.

use std::io::{BufRead, BufReader};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::STANDARD};
use flotilla_core::session::companion::RuntimeDescriptor;
use flotilla_core::transcript::ImageDownsampler;
use serde_json::{Value, json};

use super::{Adapter, Ctx, DIALOG_OPEN, WRONG_ANSWER};
use crate::images::PhoneImages;
use crate::model::{Answer, Card, Kind, Outcome, Permission, Step, choices, list, text};
use crate::transcript::{Transcript, event, scalar_arguments};

const MAXIMUM_RESPONSE: u64 = 256 * 1024 * 1024;

struct Request {
    native: String,
    question: bool,
    card: Card,
}

struct State {
    native: Option<String>,
    requests: Vec<Request>,
    live: Transcript,
    fetched: Option<Instant>,
    /// Attachments never change, but the conversation is re-read often.
    images: HashMap<String, Arc<Value>>,
}

pub struct OpenCode {
    ctx: Arc<Ctx>,
    descriptor: RuntimeDescriptor,
    client: ureq::Agent,
    state: Mutex<State>,
    listening: AtomicBool,
    closed: AtomicBool,
    this: Weak<Self>,
}

fn agent(timeout: Option<Duration>) -> ureq::Agent {
    // Never through a proxy: the server is on this machine.
    ureq::Agent::config_builder().timeout_global(timeout).proxy(None).build().into()
}

/// Header values are ASCII; OpenCode percent-decodes this one.
fn header_path(path: &str) -> String {
    path.bytes()
        .map(|byte| if byte.is_ascii_graphic() && byte != b'%' { char::from(byte).to_string() } else { format!("%{byte:02X}") })
        .collect()
}

fn failure(error: &Value) -> &str {
    error["data"]["message"].as_str().unwrap_or("OpenCode turn failed.")
}

fn image(url: &str) -> Option<Value> {
    let shrunk = if let Some(data) = url.strip_prefix("data:") {
        PhoneImages.downsample_data(STANDARD.decode(data.split_once(',')?.1).ok()?)
    } else {
        PhoneImages.downsample_file(url.strip_prefix("file://")?.into())
    }?;
    Some(json!({"mimeType": shrunk.mime_type, "base64": shrunk.base64}))
}

fn conversation(rows: &Value, images: &mut HashMap<String, Arc<Value>>) -> Vec<Arc<Value>> {
    let mut events = Vec::new();
    for row in list(rows) {
        let info = &row["info"];
        let Some(id) = info["id"].as_str() else { continue };
        let timestamp = info["time"]["created"].as_f64().unwrap_or(0.0) as i64;
        for part in list(&row["parts"]) {
            let part_id = part["id"].as_str().unwrap_or(id).to_owned();
            match part["type"].as_str().unwrap_or("") {
                "text" => {
                    let kind = if info["role"] == "user" { "userMessage" } else { "assistantMessage" };
                    events.push(event(part_id, json!({kind: {"text": text(&part["text"]), "timestamp": timestamp}})));
                }
                "tool" => {
                    let state = &part["state"];
                    let input = scalar_arguments(state["input"].clone());
                    let tool = part["tool"].as_str().unwrap_or("Tool");
                    events.push(event(part_id.clone(), json!({"toolUse": {"id": part_id, "tool": tool, "input": input, "timestamp": timestamp}})));
                    // A failed or rejected call has no output, only its error.
                    if let Some(output) = state["output"].as_str().or(state["error"].as_str()) {
                        let result = json!({"toolUseID": part_id, "output": output, "isError": state["output"].is_null(), "timestamp": timestamp});
                        events.push(event(format!("{part_id}:result"), json!({"toolResult": result})));
                    }
                }
                "file" if part["mime"].as_str().is_some_and(|mime| mime.starts_with("image/")) => {
                    let known = images.get(&part_id).cloned().or_else(|| {
                        let mut image = image(part["url"].as_str()?)?;
                        image["timestamp"] = timestamp.into();
                        Some(event(part_id.clone(), json!({"image": image})))
                    });
                    if let Some(image) = known {
                        images.insert(part_id, image.clone());
                        events.push(image);
                    }
                }
                _ => {}
            }
        }
        if info["error"].is_object() {
            events.push(event(format!("{id}:error"), json!({"turnFailed": {"message": failure(&info["error"])}})));
        }
    }
    events
}

fn request(value: &Value, main: &str) -> Option<Request> {
    let native = value["id"].as_str()?.to_owned();
    let question = value["questions"].is_array();
    let kind = if question {
        let steps = list(&value["questions"]).iter().enumerate().map(|(index, question)| Step {
            id: index.to_string(),
            header: question["header"].as_str().unwrap_or("Question").into(),
            prompt: text(&question["question"]),
            options: choices(&question["options"]),
            allows_multiple: question["multiple"].as_bool().unwrap_or(false),
            allows_free_text: None,
        });
        Kind::Question { steps: steps.collect() }
    } else {
        let joined = |patterns: &Value| list(patterns).iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
        let always = if value["always"].is_array() { &value["always"] } else { &value["patterns"] };
        Kind::Permission {
            request: Permission {
                tool: value["permission"].as_str().unwrap_or("Tool").into(),
                summary: joined(&value["patterns"]),
                detail: value["metadata"].is_object().then(|| value["metadata"].to_string()),
                pattern: Some(joined(always)),
                ..Permission::default()
            },
        }
    };
    let subagent = (value["sessionID"] != main).then(|| "OpenCode subagent".into());
    Some(Request { native, question, card: Card::new(kind, subagent) })
}

impl OpenCode {
    pub fn new(ctx: Arc<Ctx>, descriptor: RuntimeDescriptor) -> Arc<Self> {
        let state = State {
            native: ctx.session().agent_session_id,
            requests: vec![],
            live: Transcript::default(),
            fetched: None,
            images: HashMap::new(),
        };
        Arc::new_cyclic(|this| Self {
            ctx,
            descriptor,
            client: agent(Some(Duration::from_secs(10))),
            state: Mutex::new(state),
            listening: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            this: this.clone(),
        })
    }

    fn headers(&self) -> [(&'static str, String); 2] {
        let password = self.descriptor.password.as_deref().unwrap_or("");
        [
            ("Authorization", format!("Basic {}", STANDARD.encode(format!("opencode:{password}")))),
            ("x-opencode-directory", header_path(&self.ctx.session().working_directory)),
        ]
    }

    fn get(&self, path: &str) -> Result<Value, String> {
        let mut request = self.client.get(format!("{}/{path}", self.descriptor.endpoint));
        for (name, value) in self.headers() {
            request = request.header(name, value);
        }
        Self::decode(request.call())
    }

    fn post(&self, path: &str, body: Value) -> Result<Value, String> {
        let mut request = self.client.post(format!("{}/{path}", self.descriptor.endpoint));
        for (name, value) in self.headers() {
            request = request.header(name, value);
        }
        Self::decode(request.header("Content-Type", "application/json").send(body.to_string()))
    }

    fn decode(response: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Value, String> {
        let mut response = response.map_err(|error| match error {
            ureq::Error::StatusCode(_) => "OpenCode rejected the request.".to_owned(),
            _ => "The provider connection is unavailable.".to_owned(),
        })?;
        let body = response.body_mut().with_config().limit(MAXIMUM_RESPONSE).read_to_vec();
        let body = body.map_err(|_| "The provider returned an invalid response.")?;
        if body.is_empty() { Ok(Value::Null) } else { serde_json::from_slice(&body).map_err(|error| error.to_string()) }
    }

    /// Follows the event stream until closed; `refresh` restarts a lost one.
    fn listen(self: Arc<Self>) {
        let mut request = agent(None).get(format!("{}/event", self.descriptor.endpoint));
        for (name, value) in self.headers() {
            request = request.header(name, value);
        }
        // Weak, so this thread doesn't keep a closed session alive.
        let this = self.this.clone();
        drop(self);
        if let Ok(response) = request.call() {
            for line in BufReader::new(response.into_body().into_reader()).lines() {
                let (Ok(line), Some(this)) = (line, this.upgrade()) else { break };
                if this.closed.load(Ordering::Acquire) {
                    break;
                }
                if let Some(event) = line.strip_prefix("data: ").and_then(|data| serde_json::from_str(data).ok()) {
                    this.receive(&event);
                }
            }
        }
        if let Some(this) = this.upgrade() {
            this.listening.store(false, Ordering::Release);
        }
    }

    fn receive(&self, event: &Value) {
        let properties = &event["properties"];
        {
            let mut state = self.state.lock().unwrap();
            if state.native.is_none() || properties["sessionID"].as_str() != state.native.as_deref() {
                return;
            }
            match event["type"].as_str().unwrap_or("") {
                "message.updated" | "message.removed" => state.fetched = None,
                "message.part.delta" if properties["field"] == "text" => {
                    state.live.streaming.get_or_insert_default().push_str(properties["delta"].as_str().unwrap_or(""));
                }
                "session.idle" => {
                    state.fetched = None;
                    state.live.streaming = None;
                    state.live.stopping = false;
                }
                "session.error" => state.live.push_failure(failure(&properties["error"])),
                "session.status" => state.live.retry = properties["status"]["attempt"].as_i64(),
                _ => return,
            }
        }
        (self.ctx.on_change)();
    }

    /// The conversation this session's TUI shows, started if there is none.
    fn native(&self, sessions: &Value) -> Result<Option<String>, String> {
        if let Some(native) = self.state.lock().unwrap().native.clone() {
            return Ok(Some(native));
        }
        let session = self.ctx.session();
        let created = |value: &Value| value["time"]["created"].as_f64().unwrap_or(0.0) as i64;
        let started = self.descriptor.created_at_unix_ms;
        let newest = list(sessions)
            .iter()
            .filter(|value| value["parentID"].is_null() && value["directory"] == session.working_directory.as_str())
            .filter(|value| created(value) >= started - 2_000)
            .max_by_key(|value| created(value));
        let mut native = newest.and_then(|value| value["id"].as_str()).map(String::from);
        if native.is_none() && crate::now_ms() - started > 3_000 {
            native = self.post("session", json!({"title": session.title}))?["id"].as_str().map(Into::into);
            if let Some(native) = &native {
                self.post("tui/select-session", json!({"sessionID": native}))?;
            }
        }
        self.state.lock().unwrap().native.clone_from(&native);
        Ok(native)
    }

    fn reconcile(&self, open: Vec<Value>, main: &str) {
        let mut state = self.state.lock().unwrap();
        state.requests.retain(|request| open.iter().any(|value| value["id"] == request.native.as_str()));
        for value in &open {
            if !state.requests.iter().any(|request| value["id"] == request.native.as_str()) {
                state.requests.extend(request(value, main));
            }
        }
    }
}

impl Adapter for OpenCode {
    fn refresh(&self) -> Result<(), String> {
        if !self.listening.swap(true, Ordering::AcqRel) {
            let this = self.this.clone();
            std::thread::spawn(move || this.upgrade().map(Self::listen));
        }
        let sessions = self.get("session")?;
        let Some(main) = self.native(&sessions)? else { return Ok(()) };
        // This conversation and everything its subagents started.
        let mut related = vec![main.clone()];
        let mut next = 0;
        while next < related.len() {
            let parent = related[next].clone();
            for value in list(&sessions).iter().filter(|value| value["parentID"] == parent.as_str()) {
                let id = text(&value["id"]);
                if !related.contains(&id) {
                    related.push(id);
                }
            }
            next += 1;
        }
        let (permissions, questions) = (self.get("permission")?, self.get("question")?);
        let open = list(&permissions).iter().chain(list(&questions));
        let open = open.filter(|value| related.iter().any(|id| value["sessionID"] == id.as_str()));
        self.reconcile(open.cloned().collect(), &main);

        // Recovers retry state from a missed event.
        let retry = self.get("session/status")?[&main]["attempt"].as_i64();
        let fetched = {
            let mut state = self.state.lock().unwrap();
            state.live.retry = retry;
            state.fetched
        };
        // Events carry live text; the whole conversation is only re-read after
        // a change, and now and then in case an event was missed.
        if fetched.is_some_and(|at| at.elapsed() < Duration::from_secs(5)) {
            return Ok(());
        }
        let started = Instant::now();
        self.state.lock().unwrap().fetched = Some(started);
        let rows = self.get(&format!("session/{main}/message"))?;
        let mut state = self.state.lock().unwrap();
        state.live.events = conversation(&rows, &mut state.images);
        Ok(())
    }

    fn prompt(&self, text: &str) -> Result<(), String> {
        if !self.pending().is_empty() {
            return Err(DIALOG_OPEN.into());
        }
        self.refresh()?;
        if self.state.lock().unwrap().native.is_none() {
            return Err("OpenCode is still starting.".into());
        }
        self.post("tui/append-prompt", json!({"text": text}))?;
        self.post("tui/submit-prompt", json!({})).map(drop)
    }

    fn stop(&self) -> Result<(), String> {
        let native = self.state.lock().unwrap().native.clone();
        native.map_or(Ok(()), |native| self.post(&format!("session/{native}/abort"), json!({})).map(drop))
    }

    fn answer(&self, card: &str, answer: &Answer) -> Result<Outcome, String> {
        // It may have been answered at the computer since the last look.
        self.refresh()?;
        let found = self.state.lock().unwrap().requests.iter().find(|request| request.card.id.eq_ignore_ascii_case(card)).map(|request| {
            (request.native.clone(), request.question, request.card.clone())
        });
        let Some((native, question, card)) = found else { return Ok(Outcome::AlreadyAnswered) };
        if question {
            let (Kind::Question { steps }, Answer::QuestionAnswers { answers }) = (&card.kind, answer) else {
                return Err(WRONG_ANSWER.into());
            };
            let values: Option<Vec<_>> =
                steps.iter().map(|step| Some(answers.iter().find(|answer| answer.step == step.id)?.values())).collect();
            self.post(&format!("question/{native}/reply"), json!({"answers": values.ok_or("Answer every question.")?}))?;
        } else {
            let body = match answer {
                Answer::Allow {} => json!({"reply": "once"}),
                Answer::AlwaysAllow {} => json!({"reply": "always"}),
                Answer::Deny {} | Answer::DenyAndStop {} => json!({"reply": "reject"}),
                Answer::DenyWithNote { note } => json!({"reply": "reject", "message": note}),
                Answer::AllowWithNote { note } => json!({"reply": "once", "message": note}),
                _ => return Err(WRONG_ANSWER.into()),
            };
            self.post(&format!("permission/{native}/reply"), body)?;
            if matches!(answer, Answer::DenyAndStop {}) {
                self.stop()?;
            }
        }
        self.state.lock().unwrap().requests.retain(|request| request.native != native);
        Ok(Outcome::Accepted)
    }

    fn pending(&self) -> Vec<Card> {
        self.state.lock().unwrap().requests.iter().map(|request| request.card.clone()).collect()
    }

    fn live(&self) -> Transcript {
        self.state.lock().unwrap().live.clone()
    }

    fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }
}
