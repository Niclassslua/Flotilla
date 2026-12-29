//! Claude Code: hooks report the turn and its live text, the permission bridge
//! carries dialogs, and prompts are pasted into the composer.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use flotilla_core::hooks::config::{display_file_path, event_file_path};
use serde_json::Value;

use super::{Adapter, Ctx, DIALOG_OPEN, TERMINAL_DIALOG_OPEN, pasted};
use crate::model::{Answer, Card, Outcome, text};
use crate::transcript::Transcript;

#[derive(Default)]
struct State {
    events_read: u64,
    display_read: u64,
    /// The streaming message's chunks by index: async hooks land out of order.
    streaming: Option<(String, BTreeMap<i64, String>)>,
    /// A straggling chunk must not bring a finished message back.
    finished: Vec<String>,
    live: Transcript,
}

pub struct Claude {
    ctx: Arc<Ctx>,
    events: PathBuf,
    display: PathBuf,
    state: Mutex<State>,
}

/// Complete JSONL records appended since `read`. A file that shrank was
/// truncated by a relaunch and is read from the start.
fn new_records(path: &Path, read: &mut u64) -> Vec<Value> {
    let Ok(mut file) = File::open(path) else { return vec![] };
    if file.metadata().is_ok_and(|metadata| metadata.len() < *read) {
        *read = 0;
    }
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(*read)).is_err() || file.read_to_end(&mut bytes).is_err() {
        return vec![];
    }
    let Some(end) = bytes.iter().rposition(|byte| *byte == b'\n') else { return vec![] };
    *read += end as u64 + 1;
    bytes[..end].split(|byte| *byte == b'\n').filter_map(|line| serde_json::from_slice(line).ok()).collect()
}

fn failure_message(event: &Value) -> String {
    let details = event["error_details"].as_str().or(event["last_assistant_message"].as_str());
    let kind = event["error"].as_str().map(|kind| kind.replace('_', " "));
    match (kind, details) {
        (Some(kind), Some(details)) => format!("Claude stopped ({kind}): {details}"),
        (None, Some(details)) => format!("Claude stopped: {details}"),
        (Some(kind), None) => format!("Claude stopped ({kind})."),
        (None, None) => "Claude turn failed.".into(),
    }
}

/// Submitting into a dialog confirms whatever is selected, which in the folder
/// trust question is "No, exit". Claude's capitalization varies.
fn shows_dialog(screen: &str) -> bool {
    let screen = screen.to_lowercase();
    ["esc to cancel", "enter to select", "enter to confirm", "would you like to"].iter().any(|marker| screen.contains(marker))
}

impl State {
    fn display(&mut self, event: &Value) {
        let Some(id) = event["message_id"].as_str().filter(|_| event["hook_event_name"] == "MessageDisplay") else { return };
        if self.finished.iter().any(|finished| finished == id) {
            return;
        }
        if event["final"] == true {
            self.finish(id.into());
            return self.end_streaming();
        }
        if self.streaming.as_ref().is_none_or(|(streaming, _)| streaming != id) {
            self.streaming = Some((id.into(), BTreeMap::new()));
        }
        let chunks = &mut self.streaming.as_mut().unwrap().1;
        chunks.insert(event["index"].as_i64().unwrap_or(chunks.len() as i64), text(&event["delta"]));
        self.live.streaming = Some(chunks.values().cloned().collect());
    }

    fn end_streaming(&mut self) {
        if let Some((id, _)) = self.streaming.take() {
            self.finish(id);
        }
        self.live.streaming = None;
    }

    fn finish(&mut self, id: String) {
        if !self.finished.contains(&id) {
            self.finished.push(id);
            let surplus = self.finished.len().saturating_sub(32);
            self.finished.drain(..surplus);
        }
    }
}

impl Claude {
    pub fn new(ctx: Arc<Ctx>) -> Self {
        let (events, display) = (event_file_path(&ctx.id, &ctx.support), display_file_path(&ctx.id, &ctx.support));
        Self { ctx, events, display, state: Mutex::default() }
    }
}

impl Adapter for Claude {
    fn refresh(&self) -> Result<(), String> {
        let mut completed = Vec::new();
        let mut state = self.state.lock().unwrap();
        // Text first: a `Stop` read in the same pass ends what was streaming.
        for event in new_records(&self.display, &mut state.display_read) {
            state.display(&event);
        }
        for event in new_records(&self.events, &mut state.events_read) {
            match event["hook_event_name"].as_str().unwrap_or("") {
                "StopFailure" => {
                    state.live.push_failure(&failure_message(&event));
                    state.end_streaming();
                }
                "PostToolUse" | "PostToolUseFailure" | "PermissionDenied" => {
                    completed.extend(event["tool_use_id"].as_str().map(String::from));
                }
                // Failures show below the conversation until the next turn.
                "UserPromptSubmit" => {
                    state.live.events.clear();
                    state.end_streaming();
                }
                "Stop" => state.end_streaming(),
                _ => {}
            }
        }
        drop(state);
        completed.iter().for_each(|id| self.ctx.bridge.retract_completed(&self.ctx.id, id));
        Ok(())
    }

    fn prompt(&self, text: &str) -> Result<(), String> {
        if self.ctx.bridge.has_pending(&self.ctx.id) {
            return Err(DIALOG_OPEN.into());
        }
        let screen = self.ctx.screen().ok_or(TERMINAL_DIALOG_OPEN)?;
        if shows_dialog(&screen) {
            return Err(TERMINAL_DIALOG_OPEN.into());
        }
        // Ctrl-S stashes a draft typed at the computer. Claude queues prompts
        // submitted mid-turn by itself.
        self.ctx.send(format!("\x13{}\r", pasted(text)).as_bytes())
    }

    fn stop(&self) -> Result<(), String> {
        if self.ctx.bridge.deny_and_stop(&self.ctx.id) { Ok(()) } else { self.ctx.send(b"\x1b") }
    }

    fn answer(&self, card: &str, answer: &Answer) -> Result<Outcome, String> {
        self.refresh()?;
        Ok(self.ctx.bridge.answer(&self.ctx.id, card, answer))
    }

    /// The host adds the bridge's cards for every agent.
    fn pending(&self) -> Vec<Card> {
        vec![]
    }

    fn live(&self) -> Transcript {
        self.state.lock().unwrap().live.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn chunks_are_placed_by_index_and_a_straggler_stays_finished() {
        let mut state = State::default();
        let chunk = |index: i64, delta: &str| json!({"hook_event_name": "MessageDisplay", "message_id": "m", "index": index, "delta": delta});
        state.display(&chunk(1, "b"));
        state.display(&chunk(0, "a"));
        assert_eq!(state.live.streaming.as_deref(), Some("ab"));
        state.display(&json!({"hook_event_name": "MessageDisplay", "message_id": "m", "final": true}));
        state.display(&chunk(2, "c"));
        assert_eq!(state.live.streaming, None);
    }

    #[test]
    fn a_prompt_is_never_typed_into_a_dialog() {
        assert!(shows_dialog("❯ No, exit\n  Yes, I trust this folder\nenter to confirm · esc to cancel"));
        assert!(shows_dialog("Enter to select · Esc to cancel"));
        assert!(!shows_dialog("> \n  esc to interrupt"));
    }
}
