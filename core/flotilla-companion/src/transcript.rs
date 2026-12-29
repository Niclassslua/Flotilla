//! A session's conversation as the phone renders it; twin of
//! `CompanionTranscriptReader` and `TranscriptDelta`.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flotilla_core::domain::AgentKind;
use flotilla_core::store::CoreSessionRecord;
use flotilla_core::transcript::CanonicalEntry;
use flotilla_core::transcript::{antigravity::AntigravityCodec, claude::ClaudeCodec, codex::CodexCodec, cursor::CursorCodec};
use serde_json::{Map, Value, json};

use crate::images::PhoneImages;
use crate::model::{list, new_id, object};

/// `CompanionProtocol.transcriptEventLimit`.
const EVENT_LIMIT: usize = 400;
const TAIL_CHECK: usize = 512;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Transcript {
    pub events: Vec<Arc<Value>>,
    pub streaming: Option<String>,
    pub retry: Option<i64>,
    pub stopping: bool,
    pub unavailable: Option<String>,
}

impl Transcript {
    pub fn unavailable(reason: &str) -> Self {
        Self { unavailable: Some(reason.into()), ..Self::default() }
    }

    pub fn push_failure(&mut self, message: &str) {
        self.events.push(event(new_id(), json!({"turnFailed": {"message": message}})));
    }

    pub fn snapshot(&self) -> Value {
        object(json!({
            "events": values(&self.events), "queuedPrompts": [], "isStopping": self.stopping,
            "streamingText": self.streaming, "retryAttempt": self.retry, "unavailableReason": self.unavailable,
        }))
    }

    /// The change from `old`, or `None` when an earlier event was edited and
    /// only a new snapshot is correct.
    pub fn delta(&self, old: &Self, base: u64) -> Option<Value> {
        let first_id = self.events.first().map(|event| &event["id"]);
        let dropped = old.events.iter().position(|event| Some(&event["id"]) == first_id).unwrap_or(old.events.len());
        let retained = old.events[dropped..].iter().zip(&self.events).take_while(|(old, new)| old == new).count();
        if retained == 0 && !old.events.is_empty() && !self.events.is_empty() {
            return None;
        }
        Some(object(json!({
            "baseRevision": base, "revision": base + 1, "dropCount": dropped, "retainCount": retained,
            "events": values(&self.events[retained..]), "isStopping": self.stopping,
            "streamingText": self.streaming, "retryAttempt": self.retry, "unavailableReason": self.unavailable,
        })))
    }
}

fn values(events: &[Arc<Value>]) -> Vec<Value> {
    events.iter().map(|event| Value::clone(event)).collect()
}

pub fn event(id: String, content: Value) -> Arc<Value> {
    Arc::new(json!({"id": id, "content": content}))
}

fn milliseconds(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// A tool call's top-level scalar arguments as strings.
pub fn scalar_arguments(input: Value) -> Map<String, Value> {
    // Codex stores its arguments as a JSON string inside the JSON.
    let input = match &input {
        Value::String(text) => serde_json::from_str(text).unwrap_or(Value::Null),
        _ => input,
    };
    let Value::Object(map) = input else { return Map::new() };
    map.into_iter()
        .filter_map(|(key, value)| match value {
            Value::String(_) => Some((key, value)),
            Value::Null | Value::Object(_) => None,
            other => Some((key, other.to_string().into())),
        })
        .collect()
}

fn content(entry: CanonicalEntry) -> Value {
    let timestamp = milliseconds(entry.timestamp());
    match entry {
        CanonicalEntry::UserMessage { text, .. } => json!({"userMessage": {"text": text, "timestamp": timestamp}}),
        CanonicalEntry::AssistantMessage { text, .. } => json!({"assistantMessage": {"text": text, "timestamp": timestamp}}),
        CanonicalEntry::ToolUse { id, tool, input, .. } => {
            let input = scalar_arguments(serde_json::from_slice(&input).unwrap_or(Value::Null));
            json!({"toolUse": {"id": id, "tool": tool, "input": input, "timestamp": timestamp}})
        }
        CanonicalEntry::ToolResult { tool_use_id, output, is_error, .. } => {
            json!({"toolResult": {"toolUseID": tool_use_id, "output": output, "isError": is_error, "timestamp": timestamp}})
        }
        CanonicalEntry::Image { mime_type, base64, filename, .. } => {
            json!({"image": object(json!({"mimeType": mime_type, "base64": base64, "filename": filename, "timestamp": timestamp}))})
        }
        CanonicalEntry::HandoffMarker { from, to, .. } => {
            json!({"handoff": {"from": from.case_name(), "to": to.case_name(), "timestamp": timestamp}})
        }
        CanonicalEntry::SystemNote { text, .. } => json!({"systemNote": {"text": text, "timestamp": timestamp}}),
    }
}

/// Codex keeps harness instructions in the same file as the conversation.
fn is_visible_codex_record(line: &str) -> bool {
    let Ok(record) = serde_json::from_str::<Value>(line) else { return true };
    let payload = &record["payload"];
    if record["type"] != "response_item" || payload["type"] != "message" {
        return true;
    }
    if payload["role"] != "user" {
        return payload["role"] == "assistant";
    }
    let text = list(&payload["content"]).iter().filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join("\n");
    let text = text.trim();
    !(text.starts_with("# AGENTS.md instructions for ") && text.contains("<INSTRUCTIONS>"))
        && !(text.starts_with("<environment_context>") && text.ends_with("</environment_context>"))
}

struct Cached {
    path: PathBuf,
    modified: SystemTime,
    size: u64,
    parsed: u64,
    lines: usize,
    /// The last parsed bytes: Cursor rewrites its file, so one that grew may
    /// still have changed before `parsed`.
    tail: Vec<u8>,
    events: Vec<Arc<Value>>,
}

struct Codecs {
    claude: Arc<ClaudeCodec>,
    codex: Arc<CodexCodec>,
    cursor: Arc<CursorCodec>,
    antigravity: Arc<AntigravityCodec>,
}

impl Codecs {
    fn locate(&self, session: &CoreSessionRecord) -> Option<PathBuf> {
        if let Some(path) = session.native_transcript_path.as_ref().filter(|path| Path::new(path).is_file()) {
            return Some(path.into());
        }
        let directory = || session.working_directory.clone();
        if let Some(id) = session.agent_session_id.clone().filter(|id| !id.is_empty()) {
            return match session.agent {
                AgentKind::ClaudeCode => self.claude.transcript_path(id, directory()),
                AgentKind::CodexCli => self.codex.transcript_path(id, directory()),
                AgentKind::CursorAgent => self.cursor.transcript_path(id, directory()),
                AgentKind::Antigravity => self.antigravity.transcript_path(id, directory()),
                AgentKind::OpenCode | AgentKind::Pi => None,
            }
            .map(Into::into);
        }
        let since = UNIX_EPOCH + Duration::from_millis((session.created_at_unix_ms - 30_000).max(0) as u64);
        match session.agent {
            AgentKind::CodexCli => self.codex.discover_session(directory(), since),
            AgentKind::CursorAgent => self.cursor.discover_session(directory(), since),
            AgentKind::Antigravity => self.antigravity.discover_session(directory(), since),
            AgentKind::ClaudeCode | AgentKind::OpenCode | AgentKind::Pi => None,
        }
        .map(|found| found.path.into())
    }

    fn line_events(&self, agent: AgentKind, line: &str, number: usize) -> Vec<Arc<Value>> {
        let lines = vec![line.to_owned()];
        let entries = match agent {
            AgentKind::ClaudeCode => self.claude.read_records(lines),
            AgentKind::CodexCli if is_visible_codex_record(line) => self.codex.read_records(lines),
            AgentKind::CursorAgent => self.cursor.read_records(lines),
            _ => vec![],
        };
        entries.into_iter().enumerate().map(|(index, entry)| event(format!("{number}:{index}"), content(entry))).collect()
    }

    /// The newest events. Ids come from the absolute line, so a growing file
    /// keeps every earlier event's identity.
    fn tail_events(&self, agent: AgentKind, bytes: &[u8]) -> (Vec<Arc<Value>>, usize) {
        let total = bytes.iter().filter(|byte| **byte == b'\n').count();
        let mut newest = Vec::new();
        for (back, line) in bytes[..bytes.len().saturating_sub(1)].rsplit(|byte| *byte == b'\n').take(total).enumerate() {
            newest.extend(self.line_events(agent, &String::from_utf8_lossy(line), total - 1 - back).into_iter().rev());
            if newest.len() >= EVENT_LIMIT {
                break;
            }
        }
        newest.truncate(EVENT_LIMIT);
        newest.reverse();
        (newest, total)
    }
}

pub struct TranscriptReader {
    codecs: Codecs,
    cache: HashMap<String, Cached>,
}

/// Up to and including the last newline; the rest is still being written.
fn complete(bytes: &[u8]) -> &[u8] {
    &bytes[..bytes.iter().rposition(|byte| *byte == b'\n').map_or(0, |end| end + 1)]
}

fn tail(bytes: &[u8]) -> Vec<u8> {
    bytes[bytes.len().saturating_sub(TAIL_CHECK)..].to_vec()
}

/// Includes SQLite's write-ahead log: while Antigravity runs, new steps are
/// only there and the database file itself doesn't change.
fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let metadata = fs::metadata(path).ok()?;
    let file = (metadata.modified().ok()?, metadata.len());
    let mut log = path.as_os_str().to_owned();
    log.push("-wal");
    let Some(log) = fs::metadata(log).ok().and_then(|log| Some((log.modified().ok()?, log.len()))) else { return Some(file) };
    Some((file.0.max(log.0), file.1 + log.1))
}

impl TranscriptReader {
    pub fn new(home: &str) -> Self {
        let images = Arc::new(PhoneImages);
        let none = String::new;
        let brain = Path::new(home).join(".gemini/antigravity-cli/brain").to_string_lossy().into_owned();
        Self {
            codecs: Codecs {
                claude: ClaudeCodec::new(home.into(), none(), "default".into(), None, images.clone()),
                codex: CodexCodec::new(home.into(), none(), none(), none(), None, images.clone()),
                cursor: CursorCodec::new(home.into(), None, images),
                antigravity: AntigravityCodec::new(brain, None),
            },
            cache: HashMap::new(),
        }
    }

    /// Whether the file last read for this session has changed; one `stat`.
    pub fn has_changed(&self, session: &str) -> bool {
        self.cache.get(session).is_some_and(|cached| stamp(&cached.path) != Some((cached.modified, cached.size)))
    }

    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.cache.retain(|session, _| keep(session));
    }

    pub fn read(&mut self, session: &CoreSessionRecord) -> Transcript {
        if session.agent == AgentKind::Pi {
            return Transcript::unavailable("No transcript is available for this session.");
        }
        let events = self.codecs.locate(session).and_then(|path| self.load(session, path));
        Transcript { events: events.unwrap_or_default(), ..Transcript::default() }
    }

    fn load(&mut self, session: &CoreSessionRecord, path: PathBuf) -> Option<Vec<Arc<Value>>> {
        let (modified, size) = stamp(&path)?;
        let cached = self.cache.get_mut(&session.id).filter(|cached| cached.path == path);
        if let Some(cached) = cached {
            if (cached.modified, cached.size) == (modified, size) {
                return Some(cached.events.clone());
            }
            if session.agent != AgentKind::Antigravity && size > cached.size {
                if let Some(added) = appended(cached) {
                    let new = complete(&added);
                    for line in new.split_inclusive(|byte| *byte == b'\n') {
                        let line = String::from_utf8_lossy(&line[..line.len() - 1]);
                        cached.events.extend(self.codecs.line_events(session.agent, &line, cached.lines));
                        cached.lines += 1;
                    }
                    let surplus = cached.events.len().saturating_sub(EVENT_LIMIT);
                    cached.events.drain(..surplus);
                    cached.tail = tail(&[&cached.tail[..], new].concat());
                    cached.parsed += new.len() as u64;
                    (cached.modified, cached.size) = (modified, size);
                    return Some(cached.events.clone());
                }
            }
        }
        let cached = if session.agent == AgentKind::Antigravity {
            let Ok(entries) = self.codecs.antigravity.read_native(path.to_string_lossy().into_owned()) else {
                return self.cache.get(&session.id).map(|cached| cached.events.clone());
            };
            let skipped = entries.len().saturating_sub(EVENT_LIMIT);
            let events = entries.into_iter().enumerate().skip(skipped);
            let events = events.map(|(index, entry)| event(index.to_string(), content(entry))).collect();
            Cached { path, modified, size, parsed: size, lines: 0, tail: vec![], events }
        } else {
            let bytes = fs::read(&path).ok()?;
            let records = complete(&bytes);
            let (events, lines) = self.codecs.tail_events(session.agent, records);
            Cached { path, modified, size, parsed: records.len() as u64, lines, tail: tail(records), events }
        };
        let events = cached.events.clone();
        self.cache.insert(session.id.clone(), cached);
        Some(events)
    }
}

/// The bytes after `parsed`, unless what came before them was rewritten.
fn appended(cached: &Cached) -> Option<Vec<u8>> {
    let mut file = File::open(&cached.path).ok()?;
    file.seek(SeekFrom::Start(cached.parsed - cached.tail.len() as u64)).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    bytes.starts_with(&cached.tail).then(|| bytes.split_off(cached.tail.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::golden;
    use std::io::Write;

    fn transcript(snapshot: &Value) -> Transcript {
        Transcript {
            events: list(&snapshot["events"]).iter().cloned().map(Arc::new).collect(),
            streaming: snapshot["streamingText"].as_str().map(Into::into),
            retry: snapshot["retryAttempt"].as_i64(),
            stopping: snapshot["isStopping"].as_bool().unwrap(),
            unavailable: snapshot["unavailableReason"].as_str().map(Into::into),
        }
    }

    #[test]
    fn a_growing_write_ahead_log_counts_as_a_change() {
        let database = std::env::temp_dir().join(format!("{}.db", crate::model::new_id()));
        fs::write(&database, "db").unwrap();
        let before = stamp(&database);
        let log = PathBuf::from(format!("{}-wal", database.display()));
        fs::write(&log, "a step").unwrap();
        assert_ne!(stamp(&database), before);
        fs::remove_file(log).unwrap();
        fs::remove_file(database).unwrap();
    }

    #[test]
    fn snapshots_and_deltas_match_the_mac() {
        let snapshot = &golden("snapshot")[0]["transcriptSnapshot"]["_2"];
        let new = transcript(snapshot);
        assert_eq!(&new.snapshot(), snapshot);
        let old = Transcript { events: new.events[..2].to_vec(), ..Transcript::default() };
        assert_eq!(new.delta(&old, 1).unwrap(), golden("transcriptDelta")[0]["transcriptDelta"]["_1"]);
        let mut edited = new.clone();
        edited.events[0] = event("0:0".into(), json!({"userMessage": {"text": "edited", "timestamp": 0}}));
        assert_eq!(new.delta(&edited, 1), None);
    }

    #[test]
    fn a_growing_file_reads_the_same_as_a_fresh_one() {
        let path = std::env::temp_dir().join(format!("companion-{}.jsonl", new_id()));
        let mut file = File::create(&path).unwrap();
        let mut line = |text: &str| {
            let record = json!({"type": "assistant", "timestamp": "2026-01-01T00:00:00.000Z", "message": {"role": "assistant", "content": [{"type": "text", "text": text}]}});
            writeln!(file, "{record}").unwrap();
        };
        let mut reader = TranscriptReader::new("/nowhere");
        let load = |reader: &mut TranscriptReader| {
            let session = session(&path);
            reader.read(&session).events
        };
        (0..450).for_each(|index| line(&index.to_string()));
        assert_eq!(load(&mut reader).len(), EVENT_LIMIT);
        (450..460).for_each(|index| line(&index.to_string()));
        assert!(reader.has_changed("S"));
        let grown = load(&mut reader);
        assert_eq!(grown.last().unwrap()["id"], "459:0");
        assert_eq!(grown, load(&mut TranscriptReader::new("/nowhere")));
        // Rewritten and longer: the old events must not survive.
        fs::write(&path, fs::read_to_string(&path).unwrap().replace("\"459\"", "\"rewritten\"")).unwrap();
        assert_eq!(load(&mut reader).last().unwrap()["content"]["assistantMessage"]["text"], "rewritten");
        fs::remove_file(path).unwrap();
    }

    fn session(path: &Path) -> CoreSessionRecord {
        CoreSessionRecord {
            native_transcript_path: Some(path.to_string_lossy().into_owned()),
            ..crate::snapshot::tests::session("S", AgentKind::ClaudeCode)
        }
    }
}
