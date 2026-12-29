//! Claude Code transcripts under `~/.claude/projects`. Mirrors
//! `ClaudeTranscriptCodec`: one `parentUuid`-chained JSONL file per session,
//! named by the session id, in a directory named for the working directory.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Map, Value};

use super::*;

const SYNTHETIC_NO_OP_MODEL: &str = "<synthetic>";
/// Display metadata on written assistant turns; never replayed as a request.
const SYNTHETIC_MODEL: &str = "claude-sonnet-4-6";

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct ClaudeCodec {
    home: PathBuf,
    cli_version: String,
    permission_mode: String,
    git_branch: Option<String>,
    images: Images,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl ClaudeCodec {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn new(
        home: String,
        cli_version: String,
        permission_mode: String,
        git_branch: Option<String>,
        images: Arc<dyn ImageDownsampler>,
    ) -> Arc<Self> {
        Arc::new(Self { home: home.into(), cli_version, permission_mode, git_branch, images })
    }

    pub fn transcript_path(&self, session_id: String, working_directory: String) -> Option<String> {
        let file = format!("{session_id}.jsonl");
        let expected = self.projects().join(project_slug(&working_directory)).join(&file);
        if exists(&expected) {
            return Some(expected.to_string_lossy().into_owned());
        }
        // The slug is ambiguous (a dash in a path component); the filename is
        // the session id, so a scan still finds it exactly.
        visible_children(&self.projects())
            .into_iter()
            .map(|p| p.join(&file))
            .find(|p| exists(p))
            .map(|p| p.to_string_lossy().into_owned())
    }

    pub fn embedded_session_id(&self, path: String) -> Result<Option<String>> {
        let contents = read_string(Path::new(&path))?;
        Ok(crate::swift_compat::non_empty_lines(&contents).into_iter().find_map(|line| {
            let object = decode_object(line)?;
            as_str(object.get("sessionId")).filter(|s| !s.is_empty()).map(str::to_string)
        }))
    }

    pub fn read_native(&self, path: String) -> Result<Vec<CanonicalEntry>> {
        let contents = read_string(Path::new(&path))?;
        Ok(self.read(&crate::swift_compat::non_empty_lines(&contents)))
    }

    /// The records Claude itself loads after its last `/compact`: summary,
    /// then the preserved pre-boundary span, then everything after.
    pub fn read_for_resume(&self, path: String) -> Result<Vec<CanonicalEntry>> {
        let contents = read_string(Path::new(&path))?;
        Ok(self.read(&resumable_lines(&crate::swift_compat::non_empty_lines(&contents))))
    }

    pub fn read_records(&self, lines: Vec<String>) -> Vec<CanonicalEntry> {
        self.read(&lines.iter().map(String::as_str).collect::<Vec<_>>())
    }

    /// Claude carries every canonical case.
    pub fn sanitize(&self, entries: Vec<CanonicalEntry>) -> Vec<CanonicalEntry> {
        entries
    }

    pub fn write_native(&self, entries: Vec<CanonicalEntry>, working_directory: String, session_id: String) -> Result<ResumeHandle> {
        let directory = self.projects().join(project_slug(&working_directory));
        create_private_dir(&directory)?;
        let file = directory.join(format!("{session_id}.jsonl"));
        let lines = self.encode(&entries, &working_directory, &session_id);
        write_atomically(&file, lines.join("\n").as_bytes())?;
        Ok(ResumeHandle { native_session_id: session_id, transcript_path: Some(file.to_string_lossy().into_owned()) })
    }

    /// Claude spreads a session across several directories; all best-effort.
    pub fn remove_native_state(&self, session_id: String, working_directory: String) {
        let claude = self.home.join(".claude");
        let mut targets = vec![
            claude.join(format!("todos/{session_id}-agent-{session_id}.json")),
            claude.join(format!("debug/{session_id}.txt")),
            claude.join(format!("session-env/{session_id}")),
            claude.join(format!("tasks/{session_id}")),
            claude.join(format!("file-history/{session_id}")),
        ];
        if let Some(transcript) = self.transcript_path(session_id.clone(), working_directory) {
            targets.push(transcript.into());
        }
        let prefix = format!("1p_failed_events.{session_id}.");
        if let Ok(read) = std::fs::read_dir(claude.join("telemetry")) {
            targets.extend(
                read.filter_map(|e| e.ok())
                    .filter(|e| e.file_name().to_string_lossy().starts_with(&prefix))
                    .map(|e| e.path()),
            );
        }
        targets.iter().for_each(|t| remove_item(t));
    }
}

/// Claude's directory name for a working directory, measured on 2.1.291:
/// every UTF-16 unit outside `[A-Za-z0-9]` becomes `-`; past 200 units it is
/// cut and suffixed with the path's 32-bit djb2 hash in base 36. The raw path
/// is used, never a standardized one (see the Swift original).
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn claude_project_slug(working_directory: String) -> String {
    project_slug(&working_directory)
}

pub(crate) fn project_slug(path: &str) -> String {
    let units: Vec<u16> = path.encode_utf16().collect();
    let sanitized: String =
        units.iter().map(|&u| if (u as u8 as u16 == u) && (u as u8).is_ascii_alphanumeric() { u as u8 as char } else { '-' }).collect();
    if units.len() <= 200 {
        return sanitized;
    }
    let hash = units.iter().fold(0i32, |h, &u| (h << 5).wrapping_sub(h).wrapping_add(i32::from(u)));
    format!("{}-{}", &sanitized[..200], radix36(hash.unsigned_abs()))
}

fn radix36(mut n: u32) -> String {
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = vec![];
    loop {
        out.push(digits[(n % 36) as usize]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

impl ClaudeCodec {
    fn projects(&self) -> PathBuf {
        self.home.join(".claude").join("projects")
    }

    fn read(&self, lines: &[&str]) -> Vec<CanonicalEntry> {
        let now = SystemTime::now();
        let mut entries = vec![];
        for line in lines {
            let Some(record) = decode_object(line) else { continue };
            // A subagent's own conversation; splicing it in garbles the chain.
            if as_bool(record.get("isSidechain")) == Some(true) {
                continue;
            }
            // A prompt typed while the agent is mid-turn is recorded only as
            // an attachment, with no `user` record of its own.
            if let Some(prompt) = human_queued_prompt(&record) {
                let mut message = Map::new();
                message.insert("role".into(), "user".into());
                message.insert("content".into(), prompt.clone());
                let context = Context {
                    is_user: true,
                    is_meta: false,
                    is_turn_companion: false,
                    cwd: as_str(record.get("cwd")),
                    timestamp: parse_timestamp(as_str(record.get("timestamp")), now),
                };
                self.message_entries(&message, &context, &mut entries);
                continue;
            }
            let Some(kind) = as_str(record.get("type")).filter(|t| *t == "user" || *t == "assistant") else { continue };
            let Some(message) = as_obj(record.get("message")) else { continue };
            // The client-side answer to the `--resume` nudge, not a real turn.
            if as_str(message.get("model")) == Some(SYNTHETIC_NO_OP_MODEL) {
                continue;
            }
            let context = Context {
                is_user: kind == "user",
                is_meta: as_bool(record.get("isMeta")) == Some(true),
                is_turn_companion: as_bool(record.get("turnCompanion")) == Some(true),
                cwd: as_str(record.get("cwd")),
                timestamp: parse_timestamp(as_str(record.get("timestamp")), now),
            };
            self.message_entries(message, &context, &mut entries);
        }
        dedupe_images(entries)
    }

    fn message_entries(&self, message: &Map<String, Value>, c: &Context, out: &mut Vec<CanonicalEntry>) {
        let text_entry = |text: &str| {
            let trimmed = trim_ws_nl(text);
            if trimmed.is_empty() || (c.is_user && is_synthetic_user_text(trimmed, c.is_meta, c.is_turn_companion)) {
                return None;
            }
            Some(if c.is_user {
                CanonicalEntry::UserMessage { text: text.into(), timestamp: c.timestamp }
            } else {
                CanonicalEntry::AssistantMessage { text: text.into(), timestamp: c.timestamp }
            })
        };

        if let Some(text) = as_str(message.get("content")) {
            out.extend(text_entry(text));
            return;
        }
        let Some(blocks) = as_obj_array(message.get("content")) else { return };
        for block in blocks {
            match as_str(block.get("type")) {
                Some("text") => {
                    if let Some(entry) = as_str(block.get("text")).and_then(text_entry) {
                        out.push(entry);
                    }
                }
                Some("tool_use") => {
                    let (Some(id), Some(name)) = (as_str(block.get("id")), as_str(block.get("name"))) else { continue };
                    let empty = Value::Object(Map::new());
                    let input = block.get("input").unwrap_or(&empty);
                    out.push(CanonicalEntry::ToolUse {
                        id: id.into(),
                        tool: name.into(),
                        input: encode_container(Some(input)),
                        timestamp: c.timestamp,
                    });
                    if name == "SendUserFile" {
                        let files = as_obj(Some(input)).and_then(|d| as_str_array(d.get("files")));
                        for path in files.unwrap_or_default() {
                            out.extend(self.sent_file(path, c));
                        }
                    }
                }
                Some("tool_result") => {
                    let Some(tool_use_id) = as_str(block.get("tool_use_id")) else { continue };
                    out.push(CanonicalEntry::ToolResult {
                        tool_use_id: tool_use_id.into(),
                        output: flatten(block.get("content")),
                        is_error: as_bool(block.get("is_error")).unwrap_or(false),
                        timestamp: c.timestamp,
                    });
                    for inner in as_obj_array(block.get("content")).unwrap_or_default() {
                        if as_str(inner.get("type")) == Some("image") {
                            out.extend(self.inline_image(inner, c.timestamp));
                        }
                    }
                }
                Some("image") => out.extend(self.inline_image(block, c.timestamp)),
                // Thinking blocks and anything added upstream since.
                _ => {}
            }
        }
    }

    fn sent_file(&self, path: &str, c: &Context) -> Option<CanonicalEntry> {
        if !is_image_path(path) {
            return Some(CanonicalEntry::SystemNote { text: format!("File attachment: {path}"), timestamp: c.timestamp });
        }
        // Relative paths are relative to the agent's cwd, not ours.
        let resolved = if path.starts_with("file://") {
            file_url_path(path)?
        } else if path.starts_with('/') {
            path.to_string()
        } else {
            match c.cwd {
                Some(cwd) => join_path(&absolute_path(cwd), path),
                None => absolute_path(path),
            }
        };
        let shrunk = self.images.downsample_file(resolved)?;
        Some(CanonicalEntry::Image {
            mime_type: shrunk.mime_type,
            base64: shrunk.base64,
            filename: Some(last_path_component(path)),
            timestamp: c.timestamp,
        })
    }

    fn inline_image(&self, block: &Map<String, Value>, timestamp: SystemTime) -> Option<CanonicalEntry> {
        let source = as_obj(block.get("source"))?;
        let data = as_str(source.get("data"))?;
        let shrunk = base64_decode(data, false).and_then(|raw| self.images.downsample_data(raw));
        Some(match shrunk {
            Some(s) => CanonicalEntry::Image { mime_type: s.mime_type, base64: s.base64, filename: None, timestamp },
            None => CanonicalEntry::Image {
                mime_type: as_str(source.get("media_type")).unwrap_or("image/png").into(),
                base64: data.into(),
                filename: None,
                timestamp,
            },
        })
    }

    fn encode(&self, entries: &[CanonicalEntry], working_directory: &str, session_id: &str) -> Vec<String> {
        use CanonicalEntry::*;
        let mut envelope = json!({
            "cwd": working_directory,
            "sessionId": session_id,
            "version": self.cli_version,
            "userType": "external",
            "entrypoint": "cli",
            "permissionMode": self.permission_mode,
            "isSidechain": false,
        });
        if let Some(branch) = &self.git_branch {
            envelope["gitBranch"] = json!(branch);
        }
        let mut lines = vec![encode_line(&json!({
            "type": "permission-mode",
            "permissionMode": self.permission_mode,
            "sessionId": session_id,
        }))];
        let mut parent: Option<String> = None;
        let mut chained = |fields: Value, timestamp: SystemTime, lines: &mut Vec<String>| {
            let uuid = uuid_upper();
            let mut record = envelope.clone();
            record["uuid"] = json!(uuid);
            record["parentUuid"] = json!(parent);
            record["promptId"] = json!(uuid_upper());
            record["timestamp"] = json!(format_iso8601(timestamp));
            for (k, v) in fields.as_object().unwrap() {
                record[k] = v.clone();
            }
            lines.push(encode_line(&record));
            parent = Some(uuid);
        };

        let mut i = 0;
        while i < entries.len() {
            match &entries[i] {
                UserMessage { text, timestamp } => {
                    chained(json!({"type": "user", "message": {"role": "user", "content": text}}), *timestamp, &mut lines);
                    i += 1;
                }
                AssistantMessage { .. } | ToolUse { .. } => {
                    // One agent turn is one record of content blocks.
                    let timestamp = entries[i].timestamp();
                    let mut blocks = vec![];
                    let mut pending = String::new();
                    while i < entries.len() {
                        match &entries[i] {
                            AssistantMessage { text, .. } => {
                                if pending.is_empty() {
                                    pending.push_str(text);
                                } else {
                                    pending.push_str("\n\n");
                                    pending.push_str(text);
                                }
                            }
                            ToolUse { id, tool, input, .. } => {
                                if !pending.is_empty() {
                                    blocks.push(json!({"type": "text", "text": std::mem::take(&mut pending)}));
                                }
                                let input: Value = serde_json::from_slice(input).unwrap_or_else(|_| json!({}));
                                blocks.push(json!({"type": "tool_use", "id": id, "name": tool, "input": input}));
                            }
                            _ => break,
                        }
                        i += 1;
                    }
                    if !pending.is_empty() {
                        blocks.push(json!({"type": "text", "text": pending}));
                    }
                    if blocks.is_empty() {
                        continue;
                    }
                    chained(
                        json!({
                            "type": "assistant",
                            "requestId": uuid_upper(),
                            "message": {
                                "role": "assistant",
                                "content": blocks,
                                "model": SYNTHETIC_MODEL,
                                "stop_reason": "end_turn",
                                "usage": {
                                    "input_tokens": 0,
                                    "output_tokens": 0,
                                    "cache_read_input_tokens": 0,
                                    "cache_creation_input_tokens": 0,
                                },
                            },
                        }),
                        timestamp,
                        &mut lines,
                    );
                }
                ToolResult { .. } => {
                    let timestamp = entries[i].timestamp();
                    let mut blocks = vec![];
                    while let Some(ToolResult { tool_use_id, output, is_error, .. }) = entries.get(i) {
                        let mut block = json!({"type": "tool_result", "tool_use_id": tool_use_id, "content": output});
                        if *is_error {
                            block["is_error"] = json!(true);
                        }
                        blocks.push(block);
                        i += 1;
                    }
                    // The reply right after the results is the same user turn.
                    if let Some(UserMessage { text, .. }) = entries.get(i) {
                        blocks.push(json!({"type": "text", "text": text}));
                        i += 1;
                    }
                    chained(json!({"type": "user", "message": {"role": "user", "content": blocks}}), timestamp, &mut lines);
                }
                Image { mime_type, base64, timestamp, .. } => {
                    chained(
                        json!({"type": "user", "message": {"role": "user", "content": [{
                            "type": "image",
                            "source": {"type": "base64", "media_type": mime_type, "data": base64},
                        }]}}),
                        *timestamp,
                        &mut lines,
                    );
                    i += 1;
                }
                SystemNote { text, timestamp } => {
                    // Outside the chain: not a turn either party took.
                    let mut record = envelope.clone();
                    record["type"] = json!("system");
                    record["subtype"] = json!("local_command");
                    record["content"] = json!(text);
                    record["timestamp"] = json!(format_iso8601(*timestamp));
                    lines.push(encode_line(&record));
                    i += 1;
                }
                // Claude has no record for it and needs no replay hint.
                HandoffMarker { .. } => i += 1,
            }
        }
        lines
    }
}

struct Context<'a> {
    is_user: bool,
    is_meta: bool,
    is_turn_companion: bool,
    cwd: Option<&'a str>,
    timestamp: SystemTime,
}

/// Harness plumbing Claude Code injects on a user-role turn.
fn is_synthetic_user_text(trimmed: &str, is_meta: bool, is_turn_companion: bool) -> bool {
    trimmed.starts_with("<system-reminder")
        || trimmed.starts_with("<task-notification")
        || trimmed.starts_with("[SYSTEM NOTIFICATION")
        || (is_meta && trimmed == "Continue from where you left off.")
        || (is_turn_companion && trimmed.starts_with("[Image: original "))
}

/// A tool result's content: a string, text blocks, or occasionally neither.
fn flatten(content: Option<&Value>) -> String {
    if let Some(text) = as_str(content) {
        return text.into();
    }
    if let Some(blocks) = as_obj_array(content) {
        return blocks.iter().filter_map(|b| as_str(b.get("text"))).collect::<Vec<_>>().join("\n");
    }
    content.map(swift_describe).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_matches_claude() {
        assert_eq!(project_slug("/Users/me/Slug Test.v2_dir+x"), "-Users-me-Slug-Test-v2-dir-x");
        assert_eq!(project_slug("/tmp/é"), "-tmp--");
        let long = format!("/{}", "a".repeat(250));
        let slug = project_slug(&long);
        assert_eq!(slug.len() > 200, true);
        assert!(slug.starts_with(&format!("-{}", "a".repeat(199))));
    }

    #[test]
    fn round_trip_keeps_the_chain() {
        let dir = std::env::temp_dir().join(format!("claude-codec-{}", uuid_upper()));
        let codec = ClaudeCodec::new(dir.to_string_lossy().into(), "1".into(), "default".into(), None, Arc::new(NoImages));
        let t = from_unix(1_767_323_045.5);
        let entries = vec![
            CanonicalEntry::UserMessage { text: "hi".into(), timestamp: t },
            CanonicalEntry::AssistantMessage { text: "on it".into(), timestamp: t },
            CanonicalEntry::ToolUse { id: "c1".into(), tool: "Bash".into(), input: br#"{"command":"ls"}"#.to_vec(), timestamp: t },
            CanonicalEntry::ToolResult { tool_use_id: "c1".into(), output: "a b".into(), is_error: false, timestamp: t },
        ];
        let handle = codec.write_native(entries.clone(), "/w".into(), "S1".into()).unwrap();
        let path = handle.transcript_path.unwrap();
        assert_eq!(codec.embedded_session_id(path.clone()).unwrap(), Some("S1".into()));
        let read = codec.read_native(path).unwrap();
        assert_eq!(read.len(), 4);
        assert!(matches!(&read[2], CanonicalEntry::ToolUse { input, .. } if serde_json::from_slice::<Value>(input).unwrap() == json!({"command": "ls"})));
        let _ = std::fs::remove_dir_all(dir);
    }
}

fn human_queued_prompt(record: &Map<String, Value>) -> Option<&Value> {
    let attachment = as_obj(record.get("attachment")).filter(|_| as_str(record.get("type")) == Some("attachment"))?;
    (as_str(attachment.get("type")) == Some("queued_command")
        && as_str(attachment.get("commandMode")) == Some("prompt")
        && as_obj(attachment.get("origin")).and_then(|o| as_str(o.get("kind"))) == Some("human"))
    .then(|| attachment.get("prompt"))
    .flatten()
}

/// A compaction writes a `system`/`compact_boundary` record whose
/// `compactMetadata.preservedSegment` names the summary (`anchorUuid`, right
/// after the boundary) and `headUuid`…`tailUuid`, recent turns kept verbatim
/// *before* the boundary (measured on 2.1.x, 2026-11-07). No boundary → every
/// line; a boundary without a usable segment → the lines after it.
pub(crate) fn resumable_lines<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    let record_uuid = |line: &str, uuid: &str| {
        line.contains(uuid) && decode_object(line).is_some_and(|o| as_str(o.get("uuid")) == Some(uuid))
    };
    let Some(boundary) = lines.iter().rposition(|l| {
        l.contains("\"compact_boundary\"")
            && decode_object(l).is_some_and(|o| as_str(o.get("subtype")) == Some("compact_boundary"))
    }) else {
        return lines.to_vec();
    };
    let mut after = lines[boundary + 1..].to_vec();
    let record = decode_object(lines[boundary]);
    let segment = record.as_ref().and_then(|o| as_obj(o.get("compactMetadata"))).and_then(|m| as_obj(m.get("preservedSegment")));
    let (Some(head), Some(tail)) = (
        segment.and_then(|s| as_str(s.get("headUuid"))),
        segment.and_then(|s| as_str(s.get("tailUuid"))),
    ) else {
        return after;
    };
    let before = &lines[..boundary];
    let (Some(h), Some(t)) = (before.iter().position(|l| record_uuid(l, head)), before.iter().position(|l| record_uuid(l, tail))) else {
        return after;
    };
    if h > t {
        return after;
    }
    let mut out = Vec::new();
    // Summary first: it describes what came before the preserved turns.
    if let Some(anchor) = segment.and_then(|s| as_str(s.get("anchorUuid"))) {
        if let Some(i) = after.iter().position(|l| record_uuid(l, anchor)) {
            out.push(after.remove(i));
        }
    }
    out.extend_from_slice(&before[h..=t]);
    out.extend(after);
    out
}
