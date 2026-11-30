//! Antigravity CLI (`agy`) conversations: one SQLite database per
//! conversation at `~/.gemini/antigravity-cli/conversations/<id>.db`, table
//! `steps`, each payload a schema-less protobuf blob. Mirrors
//! `AntigravityTranscriptCodec`; the field map is in
//! `Packages/TranscriptKit/Sources/TranscriptKit/Codecs/Antigravity/FORMAT.md`.
//!
//! Writing folds the whole history into one synthetic user step, the one
//! mechanism proven to work.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use rusqlite::{Connection, OpenFlags};

use super::*;

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct AntigravityCodec {
    brain: PathBuf,
    fixed_now: Option<SystemTime>,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl AntigravityCodec {
    /// `brain` is `~/.gemini/antigravity-cli/brain`; databases sit in its
    /// sibling `conversations/`.
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn new(brain: String, fixed_now: Option<SystemTime>) -> Arc<Self> {
        Arc::new(Self { brain: brain.into(), fixed_now })
    }

    pub fn transcript_path(&self, session_id: String, _working_directory: String) -> Option<String> {
        let file = self.database(&session_id);
        exists(&file).then(|| file.to_string_lossy().into_owned())
    }

    /// The database's filename is the conversation id.
    pub fn embedded_session_id(&self, path: String) -> Option<String> {
        let name = last_path_component(&path);
        Some(match name.rfind('.') {
            Some(i) if i > 0 => name[..i].to_string(),
            _ => name,
        })
    }

    pub fn read_native(&self, path: String) -> Result<Vec<CanonicalEntry>> {
        let db = open(Path::new(&path), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let Ok(mut statement) = db.prepare("SELECT step_type, step_payload FROM steps ORDER BY idx") else { return Ok(vec![]) };
        let now = SystemTime::now();
        let rows = statement.query_map([], |row| {
            let step_type: i64 = row.get(0).unwrap_or(0);
            let payload = match row.get_ref(1)? {
                rusqlite::types::ValueRef::Blob(b) | rusqlite::types::ValueRef::Text(b) => b.to_vec(),
                _ => vec![],
            };
            Ok((step_type as i32, payload))
        });
        let Ok(rows) = rows else { return Ok(vec![]) };
        Ok(rows
            .filter_map(|r| r.ok())
            // sqlite3_column_blob is NULL for an empty blob; the Swift reader skipped those.
            .filter(|(_, payload)| !payload.is_empty())
            .flat_map(|(step_type, payload)| decode_step(step_type, &payload, now))
            .collect())
    }

    /// The earliest conversation created at or after `since` that has a
    /// conversation in it and was not started in another workspace. The
    /// databases record no workspace, so it comes from Antigravity's summary
    /// index or log; when neither has it yet (they lag), the conversation
    /// is still accepted.
    pub fn discover_session(&self, working_directory: String, since: SystemTime) -> Option<DiscoveredSession> {
        let mut started: Vec<(String, PathBuf, SystemTime)> = visible_children(&self.brain)
            .into_iter()
            .filter_map(|dir| {
                let id = last_path_component(&dir.to_string_lossy());
                let database = self.database(&id);
                if !exists(&database) {
                    return None;
                }
                let created = std::fs::metadata(&dir).ok()?.created().ok()?;
                (created >= since).then_some((id, database, created))
            })
            .collect();
        started.sort_by_key(|c| c.2);
        started.into_iter().find_map(|(id, database, _)| {
            if self.recorded_workspace(&id).is_some_and(|w| !same_directory(&w, &working_directory)) {
                return None;
            }
            let entries = self.read_native(database.to_string_lossy().into_owned()).ok()?;
            entries.iter().any(CanonicalEntry::is_conversational).then(|| DiscoveredSession {
                session_id: id,
                path: database.to_string_lossy().into_owned(),
            })
        })
    }

    pub fn sanitize(&self, entries: Vec<CanonicalEntry>) -> Vec<CanonicalEntry> {
        fold_tools_into_text(entries)
    }

    /// A new `conversations/<id>.db` holding one synthetic user step.
    pub fn write_native(&self, entries: Vec<CanonicalEntry>, _working_directory: String, session_id: String) -> Result<ResumeHandle> {
        let conversations = self.conversations();
        create_private_dir(&conversations)?;
        let file = self.database(&session_id);
        let (payload, metadata) = synthetic_user_step(&session_id, &format_transcript(&entries), self.now());
        let db = open(&file, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE)?;
        let malformed = |detail: &str| TranscriptError::Malformed { path: file.to_string_lossy().into_owned(), detail: detail.into() };
        db.execute_batch(CREATE_STEPS_TABLE).map_err(|_| malformed("could not create the conversation database"))?;
        db.execute(
            "INSERT INTO steps (idx, step_type, status, has_subtrajectory, metadata, step_payload, step_format) VALUES (0, 14, 3, 0, ?, ?, 0)",
            (metadata, payload),
        )
        .map_err(|_| malformed("could not write the synthetic step"))?;
        Ok(ResumeHandle { native_session_id: session_id, transcript_path: Some(file.to_string_lossy().into_owned()) })
    }

    /// The database and SQLite's sidecars.
    pub fn remove_native_state(&self, session_id: String, _working_directory: String) {
        let file = self.database(&session_id);
        let base = file.to_string_lossy().into_owned();
        // The Swift codec appended `.-wal`/`.-shm` (appendingPathExtension) and
        // so never matched SQLite's real `<db>-wal`; these are the real names.
        for candidate in [base.clone(), format!("{base}-wal"), format!("{base}-shm")] {
            remove_item(Path::new(&candidate));
        }
    }
}

const CREATE_STEPS_TABLE: &str = "CREATE TABLE IF NOT EXISTS `steps` (
  `idx` integer,
  `step_type` integer NOT NULL DEFAULT 0,
  `status` integer NOT NULL DEFAULT 0,
  `has_subtrajectory` numeric NOT NULL DEFAULT false,
  `metadata` blob,
  `error_details` blob,
  `permissions` blob,
  `task_details` blob,
  `render_info` blob,
  `step_payload` blob,
  `step_format` integer NOT NULL DEFAULT 0,
  PRIMARY KEY (`idx`)
)";

fn open(path: &Path, flags: OpenFlags) -> Result<Connection> {
    Connection::open_with_flags(path, flags).map_err(|_| TranscriptError::Malformed {
        path: path.to_string_lossy().into_owned(),
        detail: "could not open the Antigravity conversation database".into(),
    })
}

impl AntigravityCodec {
    fn conversations(&self) -> PathBuf {
        let parent = self.brain.parent().map(Path::to_path_buf).unwrap_or_default();
        parent.join("conversations")
    }

    fn database(&self, id: &str) -> PathBuf {
        self.conversations().join(format!("{id}.db"))
    }

    fn now(&self) -> SystemTime {
        self.fixed_now.unwrap_or_else(SystemTime::now)
    }

    /// Where Antigravity says a conversation runs: the summary index's first
    /// workspace URI, else the `<path> -> <path>` or `"Cwd"` line early in
    /// its log.
    fn recorded_workspace(&self, id: &str) -> Option<String> {
        let parent = self.brain.parent()?;
        let from_index = Connection::open_with_flags(parent.join("conversation_summaries.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)
            .ok()
            .and_then(|db| {
                db.query_row(
                    "SELECT workspace_uris FROM conversation_summaries WHERE conversation_id = ?1",
                    [id],
                    |row| row.get::<_, Option<String>>(0),
                )
                .ok()
                .flatten()
            })
            .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
            .and_then(|uris| uris.into_iter().next())
            .and_then(|uri| if uri.starts_with('/') { Some(uri) } else { file_url_path(&uri) });
        from_index.or_else(|| {
            let log = std::fs::read_to_string(self.brain.join(id).join(".system_generated/logs/transcript.jsonl")).ok()?;
            log.lines().take(35).find_map(workspace_in_log_line)
        })
    }
}

fn workspace_in_log_line(line: &str) -> Option<String> {
    if let Some((_, after)) = line.split_once("\"Cwd\":") {
        let path = after.trim_start().strip_prefix('"')?.split('"').next()?.replace("\\/", "/");
        return path.starts_with('/').then_some(path);
    }
    // The first user step ends with `<workspace> -> <workspace>`.
    let content = serde_json::from_str::<serde_json::Value>(line)
        .ok()
        .and_then(|v| v.get("content")?.as_str().map(str::to_string))
        .unwrap_or_else(|| line.replace("\\n", "\n"));
    content.lines().find_map(|l| {
        let (_, path) = l.rsplit_once(" -> ")?;
        let path = path.trim();
        (path.starts_with('/') && path.len() > 1).then(|| path.to_string())
    })
}

/// Equal after resolving symlinks (`/tmp` is `/private/tmp` on macOS).
fn same_directory(a: &str, b: &str) -> bool {
    let resolve = |p: &str| std::fs::canonicalize(p).map(|c| c.to_string_lossy().into_owned()).unwrap_or_else(|_| p.trim_end_matches('/').to_string());
    resolve(a) == resolve(b)
}

fn decode_step(step_type: i32, payload: &[u8], now: SystemTime) -> Vec<CanonicalEntry> {
    let Ok(top) = wire::parse(payload) else { return vec![] };
    let envelope = wire::message(&top, 5);
    let timestamp = step_timestamp(&envelope, now);
    let entry = match step_type {
        14 => wire::string(&wire::message(&top, 19), 2)
            .filter(|t| !t.is_empty())
            .map(|text| CanonicalEntry::UserMessage { text, timestamp }),
        // 20.8 is the visible reply; 20.1 can be the full reasoning trace.
        15 => {
            let content = wire::message(&top, 20);
            wire::string(&content, 8)
                .or_else(|| wire::string(&content, 1))
                .filter(|t| !t.is_empty())
                .map(|text| CanonicalEntry::AssistantMessage { text, timestamp })
        }
        101 => wire::string(&wire::message(&top, 114), 1)
            .filter(|t| !t.is_empty())
            .map(|text| CanonicalEntry::SystemNote { text, timestamp }),
        // Tool call (138 is `ask_question`); results are not mapped, so
        // pairing synthesizes them.
        132 | 138 => {
            let call = wire::message(&envelope, 4);
            match (wire::string(&call, 1), wire::string(&call, 2)) {
                (Some(id), Some(tool)) => Some(CanonicalEntry::ToolUse {
                    id,
                    tool,
                    input: wire::string(&call, 3).unwrap_or_else(|| "{}".into()).into_bytes(),
                    timestamp,
                }),
                _ => None,
            }
        }
        _ => None,
    };
    entry.into_iter().collect()
}

fn step_timestamp(envelope: &[wire::Field], now: SystemTime) -> SystemTime {
    let stamp = wire::message(envelope, 1);
    let Some(seconds) = wire::varint(&stamp, 1) else { return now };
    let nanos = wire::varint(&stamp, 2).unwrap_or(0);
    from_unix(seconds as f64 + nanos as f64 / 1_000_000_000.0)
}

/// The handed-off history as one block of prior context.
fn format_transcript(entries: &[CanonicalEntry]) -> String {
    use CanonicalEntry::*;
    let mut lines = vec![
        "The following is the full prior transcript of a conversation handed off from another coding agent. \
         Treat it as real conversation history that already happened, not as an instruction to act on right now."
            .to_string(),
    ];
    for entry in entries {
        lines.push(match entry {
            UserMessage { text, .. } => format!("User: {text}"),
            AssistantMessage { text, .. } => format!("Assistant: {text}"),
            SystemNote { text, .. } => format!("[note] {text}"),
            HandoffMarker { from, to, reason, .. } => format!("[handed off from {} to {}: {reason}]", from.case_name(), to.case_name()),
            ToolUse { .. } | ToolResult { .. } | Image { .. } => continue,
        });
    }
    lines.join("\n\n")
}

fn timestamp_field(number: u64, t: SystemTime) -> wire::Field {
    let interval = unix_seconds(t);
    let seconds = interval.max(0.0) as u64;
    let nanos = ((interval - seconds as f64).max(0.0) * 1_000_000_000.0) as u64;
    wire::message_field(number, &[wire::varint_field(1, seconds), wire::varint_field(2, nanos)])
}

/// `idx == 0` of a fresh conversation: one completed user step. Field 19.12
/// (the permission/config snapshot real clients send) is deliberately absent.
fn synthetic_user_step(conversation_id: &str, text: &str, at: SystemTime) -> (Vec<u8>, Vec<u8>) {
    use wire::*;
    let session_context = message_field(20, &[string_field(1, &uuid_upper()), string_field(4, conversation_id)]);
    let lifecycle = message_field(1, &[varint_field(1, 3), timestamp_field(2, at)]);
    let envelope = vec![timestamp_field(1, at), varint_field(3, 4), session_context, message_field(26, &[lifecycle])];
    let metadata = serialize(&envelope);
    let user_content =
        message_field(19, &[string_field(2, text), message_field(3, &[string_field(1, text)]), string_field(4, "")]);
    let payload = serialize(&[varint_field(1, 14), varint_field(4, 3), message_field(5, &envelope), user_content]);
    (payload, metadata)
}

/// A schema-free protobuf wire-format reader/writer. Parsing then
/// serializing reproduces the input byte for byte.
pub mod wire {
    #[derive(Debug, Clone, PartialEq)]
    pub struct Field {
        pub number: u64,
        pub wire_type: u8,
        /// Inner bytes for length-delimited fields, the encoded value otherwise.
        pub payload: Vec<u8>,
    }

    #[derive(Debug, PartialEq)]
    pub enum WireError {
        Truncated,
        UnsupportedWireType(u8),
    }

    pub fn parse(data: &[u8]) -> Result<Vec<Field>, WireError> {
        let mut fields = vec![];
        let mut i = 0;
        while i < data.len() {
            let tag = read_varint(data, &mut i)?;
            let wire_type = (tag & 7) as u8;
            let payload = match wire_type {
                0 => {
                    let start = i;
                    read_varint(data, &mut i)?;
                    data[start..i].to_vec()
                }
                1 => read_fixed(data, &mut i, 8)?,
                2 => {
                    let length = read_varint(data, &mut i)? as usize;
                    read_fixed(data, &mut i, length)?
                }
                5 => read_fixed(data, &mut i, 4)?,
                other => return Err(WireError::UnsupportedWireType(other)),
            };
            fields.push(Field { number: tag >> 3, wire_type, payload });
        }
        Ok(fields)
    }

    pub fn serialize(fields: &[Field]) -> Vec<u8> {
        let mut out = vec![];
        for field in fields {
            out.extend(encode_varint(field.number << 3 | u64::from(field.wire_type)));
            if field.wire_type == 2 {
                out.extend(encode_varint(field.payload.len() as u64));
            }
            out.extend(&field.payload);
        }
        out
    }

    fn first(fields: &[Field], number: u64) -> Option<&Field> {
        fields.iter().find(|f| f.number == number)
    }

    pub fn string(fields: &[Field], number: u64) -> Option<String> {
        String::from_utf8(first(fields, number)?.payload.clone()).ok()
    }

    pub fn varint(fields: &[Field], number: u64) -> Option<u64> {
        read_varint(&first(fields, number)?.payload, &mut 0).ok()
    }

    pub fn message(fields: &[Field], number: u64) -> Vec<Field> {
        first(fields, number).and_then(|f| parse(&f.payload).ok()).unwrap_or_default()
    }

    pub fn string_field(number: u64, value: &str) -> Field {
        Field { number, wire_type: 2, payload: value.as_bytes().to_vec() }
    }

    pub fn varint_field(number: u64, value: u64) -> Field {
        Field { number, wire_type: 0, payload: encode_varint(value) }
    }

    pub fn message_field(number: u64, fields: &[Field]) -> Field {
        Field { number, wire_type: 2, payload: serialize(fields) }
    }

    pub fn encode_varint(mut value: u64) -> Vec<u8> {
        let mut out = vec![];
        loop {
            let byte = (value & 0x7F) as u8;
            value >>= 7;
            if value == 0 {
                out.push(byte);
                return out;
            }
            out.push(byte | 0x80);
        }
    }

    fn read_varint(data: &[u8], i: &mut usize) -> Result<u64, WireError> {
        let (mut result, mut shift) = (0u64, 0u32);
        loop {
            let byte = *data.get(*i).ok_or(WireError::Truncated)?;
            *i += 1;
            if shift < 64 {
                result |= u64::from(byte & 0x7F) << shift;
            }
            if byte & 0x80 == 0 {
                return Ok(result);
            }
            shift += 7;
        }
    }

    fn read_fixed(data: &[u8], i: &mut usize, count: usize) -> Result<Vec<u8>, WireError> {
        let end = i.checked_add(count).filter(|&e| e <= data.len()).ok_or(WireError::Truncated)?;
        let value = data[*i..end].to_vec();
        *i = end;
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_round_trips() {
        let (payload, metadata) = synthetic_user_step("conv", "hello", from_unix(1_767_323_045.25));
        assert_eq!(wire::serialize(&wire::parse(&payload).unwrap()), payload);
        assert_eq!(wire::serialize(&wire::parse(&metadata).unwrap()), metadata);
        assert_eq!(wire::parse(&[0x0A, 0x05, 0x01]), Err(wire::WireError::Truncated));
        assert_eq!(wire::parse(&[0x0B]), Err(wire::WireError::UnsupportedWireType(3)));
    }

    #[test]
    fn discovery_skips_conversations_from_other_workspaces() {
        let root = std::env::temp_dir().join(format!("agy-ws-{}", uuid_upper()));
        let brain = root.join("brain");
        let codec = AntigravityCodec::new(brain.to_string_lossy().into(), Some(from_unix(1_767_323_045.0)));
        let entries = vec![CanonicalEntry::UserMessage { text: "hi".into(), timestamp: from_unix(1.0) }];
        for (id, line) in [
            ("other", r#"{"content":"<USER_REQUEST>\nx\n</USER_REQUEST>\n/w/other -> /w/other\n"}"#),
            ("mine", r#"{"content":"/w/mine -> /w/mine"}"#),
        ] {
            let logs = brain.join(id).join(".system_generated/logs");
            std::fs::create_dir_all(&logs).unwrap();
            std::fs::write(logs.join("transcript.jsonl"), line).unwrap();
            codec.write_native(entries.clone(), "/w".into(), id.into()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let since = std::time::UNIX_EPOCH;
        assert_eq!(codec.discover_session("/w/mine".into(), since).map(|d| d.session_id), Some("mine".into()));
        assert_eq!(codec.discover_session("/w/other".into(), since).map(|d| d.session_id), Some("other".into()));
        // No recorded workspace: accepted (the log lags the conversation).
        std::fs::remove_dir_all(brain.join("other/.system_generated")).unwrap();
        assert_eq!(codec.discover_session("/w/mine".into(), since).map(|d| d.session_id), Some("other".into()));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn write_then_read() {
        let root = std::env::temp_dir().join(format!("agy-{}", uuid_upper()));
        let codec = AntigravityCodec::new(root.join("brain").to_string_lossy().into(), Some(from_unix(1_767_323_045.0)));
        let entries = vec![
            CanonicalEntry::UserMessage { text: "hi".into(), timestamp: from_unix(1.0) },
            CanonicalEntry::HandoffMarker {
                from: crate::domain::AgentKind::ClaudeCode,
                to: crate::domain::AgentKind::Antigravity,
                reason: "user-requested".into(),
                timestamp: from_unix(2.0),
            },
        ];
        let handle = codec.write_native(entries, "/w".into(), "conv-1".into()).unwrap();
        let read = codec.read_native(handle.transcript_path.unwrap()).unwrap();
        let [CanonicalEntry::UserMessage { text, timestamp }] = read.as_slice() else { panic!("{read:?}") };
        assert!(text.ends_with("User: hi\n\n[handed off from claudeCode to antigravity: user-requested]"));
        assert_eq!(*timestamp, from_unix(1_767_323_045.0));
        codec.remove_native_state("conv-1".into(), "/w".into());
        assert!(codec.transcript_path("conv-1".into(), "/w".into()).is_none());
        let _ = std::fs::remove_dir_all(root);
    }
}
