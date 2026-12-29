//! Codex CLI rollouts under `~/.codex/sessions/YYYY/MM/DD/rollout-<UTC>-<uuid>.jsonl`.
//! Mirrors `CodexTranscriptCodec`. Codex builds the model's context from
//! `response_item` records but draws its TUI from `event_msg` records, so a
//! handed-off transcript writes every visible turn for both audiences.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Map, Value};

use super::*;
use crate::swift_compat::{char_count, char_prefix, non_empty_lines, trim_ws};

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct CodexCodec {
    home: PathBuf,
    cli_version: String,
    model_provider: String,
    model: String,
    fixed_now: Option<SystemTime>,
    images: Images,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl CodexCodec {
    /// `fixed_now` pins the clock for tests; `None` reads the real one.
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn new(
        home: String,
        cli_version: String,
        model_provider: String,
        model: String,
        fixed_now: Option<SystemTime>,
        images: Arc<dyn ImageDownsampler>,
    ) -> Arc<Self> {
        Arc::new(Self { home: home.into(), cli_version, model_provider, model, fixed_now, images })
    }

    pub fn transcript_path(&self, session_id: String, _working_directory: String) -> Option<String> {
        let suffix = format!("-{session_id}.jsonl");
        walk(&self.sessions())
            .into_iter()
            .find(|p| last_path_component(&p.to_string_lossy()).ends_with(&suffix))
            .map(|p| p.to_string_lossy().into_owned())
    }

    pub fn embedded_session_id(&self, path: String) -> Result<Option<String>> {
        let contents = read_string(Path::new(&path))?;
        for line in non_empty_lines(&contents) {
            let Some(record) = decode_object(line) else { continue };
            if as_str(record.get("type")) != Some("session_meta") {
                continue;
            }
            let Some(payload) = as_obj(record.get("payload")) else { continue };
            // Codex has used both spellings across versions.
            return Ok(as_str(payload.get("id")).or(as_str(payload.get("session_id"))).map(str::to_string));
        }
        Ok(None)
    }

    pub fn read_native(&self, path: String) -> Result<Vec<CanonicalEntry>> {
        let contents = read_string(Path::new(&path))?;
        Ok(self.read(&non_empty_lines(&contents)))
    }

    /// What Codex resumes from: the retained context of the last
    /// compaction, then everything after it.
    pub fn read_for_resume(&self, path: String) -> Result<Vec<CanonicalEntry>> {
        let contents = read_string(Path::new(&path))?;
        let lines = non_empty_lines(&contents);
        let found = lines.iter().rposition(|l| {
            l.contains("\"compacted\"") && decode_object(l).is_some_and(|o| as_str(o.get("type")) == Some("compacted"))
        });
        let Some((index, record)) = found.and_then(|i| Some((i, decode_object(lines[i])?))) else {
            return Ok(self.read(&lines));
        };
        let Some(payload) = as_obj(record.get("payload")) else { return Ok(self.read(&lines)) };
        let timestamp = parse_timestamp(as_str(record.get("timestamp")), SystemTime::now());
        let mut entries = self.retained_entries(payload, timestamp);
        entries.extend(self.read(&lines[index + 1..]));
        Ok(entries)
    }

    pub fn read_records(&self, lines: Vec<String>) -> Vec<CanonicalEntry> {
        self.read(&lines.iter().map(String::as_str).collect::<Vec<_>>())
    }

    /// Codex cannot carry an inline image in a rollout.
    pub fn sanitize(&self, entries: Vec<CanonicalEntry>) -> Vec<CanonicalEntry> {
        entries.into_iter().filter(|e| !matches!(e, CanonicalEntry::Image { .. })).collect()
    }

    pub fn write_native(&self, entries: Vec<CanonicalEntry>, working_directory: String, session_id: String) -> Result<ResumeHandle> {
        if !is_uuid(&session_id) {
            return Err(TranscriptError::InvalidSessionId { id: session_id });
        }
        let now = self.now();
        let (y, mo, d, h, mi, s) = utc_fields(now);
        let directory = self.sessions().join(y.to_string()).join(format!("{mo:02}")).join(format!("{d:02}"));
        create_private_dir(&directory)?;
        let file = directory.join(format!("rollout-{y}-{mo:02}-{d:02}T{h:02}-{mi:02}-{s:02}-{session_id}.jsonl"));
        let lines = self.encode(&entries, &working_directory, &session_id, now);
        write_atomically(&file, lines.join("\n").as_bytes())?;
        Ok(ResumeHandle { native_session_id: session_id, transcript_path: Some(file.to_string_lossy().into_owned()) })
    }

    pub fn remove_native_state(&self, session_id: String, working_directory: String) {
        if let Some(path) = self.transcript_path(session_id, working_directory) {
            remove_item(Path::new(&path));
        }
    }

    /// The rollout this launch started: recorded `cwd` matches and created at
    /// or after `since`, earliest first (never latest mtime — a weeks-old
    /// rollout touched today must not win).
    pub fn discover_session(&self, working_directory: String, since: SystemTime) -> Option<DiscoveredSession> {
        let mut best: Option<(String, PathBuf, SystemTime)> = None;
        for path in walk(&self.sessions()) {
            let name = last_path_component(&path.to_string_lossy());
            if path_extension(&name) != "jsonl" || !name.starts_with("rollout-") {
                continue;
            }
            let metadata = std::fs::metadata(&path).ok();
            let created = rollout_creation_date(&name)
                .or_else(|| metadata.as_ref().and_then(|m| m.created().ok()))
                .or_else(|| metadata.as_ref().and_then(|m| m.modified().ok()));
            let Some(created) = created.filter(|c| *c >= since) else { continue };
            let path_string = path.to_string_lossy().into_owned();
            let Some(session_id) = self.embedded_session_id(path_string.clone()).ok().flatten() else { continue };
            if recorded_working_directory(&path).as_deref() != Some(working_directory.as_str()) {
                continue;
            }
            if best.as_ref().is_none_or(|b| created < b.2) {
                best = Some((session_id, path, created));
            }
        }
        best.map(|(session_id, path, _)| DiscoveredSession { session_id, path: path.to_string_lossy().into_owned() })
    }
}

/// Every file under `dir`, depth first, skipping hidden entries
/// (`FileManager.enumerator(options: .skipsHiddenFiles)`).
fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for child in visible_children(dir) {
        if child.is_dir() {
            out.extend(walk(&child));
        } else {
            out.push(child);
        }
    }
    out
}

/// `rollout-2026-09-08T01-18-36-<uuid>.jsonl` → the UTC stamp in the name.
pub(crate) fn rollout_creation_date(name: &str) -> Option<SystemTime> {
    let base = match name.rfind('.') {
        Some(i) if i > 0 => &name[..i],
        _ => name,
    };
    let rest = base.strip_prefix("rollout-")?;
    if char_count(rest) <= 37 {
        return None;
    }
    let stamp = char_prefix(rest, char_count(rest) - 37);
    let parts: Vec<&str> = stamp.split('T').filter(|p| !p.is_empty()).collect();
    let [day, time] = parts.as_slice() else { return None };
    let numbers = |s: &str| -> Vec<i64> {
        s.split('-').filter(|p| !p.is_empty()).filter_map(crate::swift_compat::int).collect()
    };
    let (day, time) = (numbers(day), numbers(time));
    if day.len() != 3 || time.len() != 3 {
        return None;
    }
    Some(from_unix(unix_from_fields(day[0], day[1], day[2], time[0], time[1], time[2]) as f64))
}

/// The `cwd` a rollout's `session_meta` claims, from its first four lines.
fn recorded_working_directory(path: &Path) -> Option<String> {
    let contents = std::fs::read_to_string(path).ok()?;
    for line in non_empty_lines(&contents).into_iter().take(4) {
        let Some(record) = decode_object(line) else { continue };
        if as_str(record.get("type")) != Some("session_meta") {
            continue;
        }
        let Some(payload) = as_obj(record.get("payload")) else { continue };
        return as_str(payload.get("cwd")).map(str::to_string);
    }
    None
}

impl CodexCodec {
    fn sessions(&self) -> PathBuf {
        self.home.join(".codex").join("sessions")
    }

    fn now(&self) -> SystemTime {
        self.fixed_now.unwrap_or_else(SystemTime::now)
    }

    fn read(&self, lines: &[&str]) -> Vec<CanonicalEntry> {
        let now = SystemTime::now();
        let mut entries = vec![];
        for line in lines {
            let Some(record) = decode_object(line) else { continue };
            let Some(payload) = as_obj(record.get("payload")) else { continue };
            let timestamp = parse_timestamp(as_str(record.get("timestamp")), now);
            match as_str(record.get("type")) {
                Some("response_item") => self.response_item(payload, timestamp, &mut entries),
                Some("compacted") => {
                    if let Some(message) = as_str(payload.get("message")) {
                        entries.push(CanonicalEntry::SystemNote { text: message.into(), timestamp });
                    }
                }
                // Mostly mirrors of response_items, except a viewed image,
                // whose path exists only here.
                Some("event_msg") => entries.extend(self.viewed_image(payload, timestamp)),
                _ => {}
            }
        }
        entries
    }

    fn response_item(&self, payload: &Map<String, Value>, timestamp: SystemTime, out: &mut Vec<CanonicalEntry>) {
        match as_str(payload.get("type")) {
            Some("message") => {
                let text = flatten_content(payload.get("content"));
                if is_blank(&text) {
                    return;
                }
                out.push(if let Some(note) = system_note_text(&text) {
                    CanonicalEntry::SystemNote { text: note, timestamp }
                } else if as_str(payload.get("role")) == Some("user") {
                    CanonicalEntry::UserMessage { text, timestamp }
                } else {
                    CanonicalEntry::AssistantMessage { text, timestamp }
                });
            }
            Some(kind @ ("function_call" | "custom_tool_call")) => {
                let (Some(id), Some(name)) = (as_str(payload.get("call_id")), as_str(payload.get("name"))) else { return };
                // Codex stores arguments as a JSON *string*.
                let key = if kind == "function_call" { "arguments" } else { "input" };
                let input = as_str(payload.get(key)).unwrap_or("{}");
                out.push(CanonicalEntry::ToolUse { id: id.into(), tool: name.into(), input: input.as_bytes().to_vec(), timestamp });
            }
            Some("function_call_output" | "custom_tool_call_output") => {
                let Some(id) = as_str(payload.get("call_id")) else { return };
                out.push(CanonicalEntry::ToolResult {
                    tool_use_id: id.into(),
                    output: flatten_content(payload.get("output")),
                    is_error: false,
                    timestamp,
                });
                self.inspect_images(payload.get("output"), timestamp, out);
            }
            // `reasoning` is bound to the turn that produced it.
            _ => {}
        }
    }

    fn inspect_images(&self, item: Option<&Value>, timestamp: SystemTime, out: &mut Vec<CanonicalEntry>) {
        let append = |mime: String, data: Vec<u8>, out: &mut Vec<CanonicalEntry>| {
            let base64 = base64_encode(&data);
            out.push(match self.images.downsample_data(data) {
                Some(s) => CanonicalEntry::Image { mime_type: s.mime_type, base64: s.base64, filename: None, timestamp },
                None => CanonicalEntry::Image { mime_type: mime, base64, filename: None, timestamp },
            });
        };
        match item {
            Some(Value::Object(dict)) => match as_str(dict.get("type")) {
                Some("input_image") => {
                    let parsed = match dict.get("image_url") {
                        Some(Value::String(url)) => parse_data_uri(url),
                        Some(Value::Object(inner)) => as_str(inner.get("url")).and_then(parse_data_uri),
                        _ => None,
                    };
                    if let Some((mime, data)) = parsed {
                        append(mime, data, out);
                    }
                }
                Some("image") => {
                    let from_source = as_obj(dict.get("source")).and_then(|source| {
                        let data = base64_decode(as_str(source.get("data"))?, false)?;
                        Some((as_str(source.get("media_type")).unwrap_or("image/jpeg").to_string(), data))
                    });
                    let parsed = from_source.or_else(|| {
                        let data = base64_decode(as_str(dict.get("data"))?, false)?;
                        let mime = as_str(dict.get("mime_type")).or(as_str(dict.get("media_type"))).unwrap_or("image/jpeg");
                        Some((mime.to_string(), data))
                    });
                    if let Some((mime, data)) = parsed {
                        append(mime, data, out);
                    }
                }
                _ => {}
            },
            Some(Value::Array(list)) => {
                for element in list {
                    self.inspect_images(Some(element), timestamp, out);
                }
            }
            Some(Value::String(s)) if s.contains("data:image/") => match serde_json::from_str::<Value>(s) {
                Ok(parsed @ (Value::Object(_) | Value::Array(_))) => self.inspect_images(Some(&parsed), timestamp, out),
                _ => {
                    if let Some((mime, data)) = parse_data_uri(s) {
                        append(mime, data, out);
                    }
                }
            },
            _ => {}
        }
    }

    fn viewed_image(&self, payload: &Map<String, Value>, timestamp: SystemTime) -> Option<CanonicalEntry> {
        if as_str(payload.get("type")) != Some("item_completed") {
            return None;
        }
        let item = as_obj(payload.get("item"))?;
        if as_str(item.get("type")) != Some("ImageView") {
            return None;
        }
        let raw = as_str(item.get("path"))?;
        let path = if raw.starts_with("file://") { file_url_path(raw)? } else { absolute_path(raw) };
        let shrunk = self.images.downsample_file(path.clone())?;
        Some(CanonicalEntry::Image {
            mime_type: shrunk.mime_type,
            base64: shrunk.base64,
            filename: Some(last_path_component(&path)),
            timestamp,
        })
    }

    fn encode(&self, entries: &[CanonicalEntry], cwd: &str, session_id: &str, now: SystemTime) -> Vec<String> {
        use CanonicalEntry::*;
        let iso = format_iso8601(now);
        let mut lines = vec![
            encode_line(&json!({
                "timestamp": iso,
                "type": "session_meta",
                "payload": {
                    "id": session_id,
                    "timestamp": iso,
                    "cwd": cwd,
                    "originator": "codex-tui",
                    "cli_version": self.cli_version,
                    "source": "cli",
                    "model_provider": self.model_provider,
                },
            })),
            encode_line(&json!({
                "timestamp": iso,
                "type": "turn_context",
                "payload": {"turn_id": uuid::Uuid::new_v4().to_string(), "model": self.model, "cwd": cwd},
            })),
        ];
        // Written for an agent that did not witness it: mirror for the TUI.
        let mirror = entries.iter().any(|e| matches!(e, HandoffMarker { .. }));
        let record = |stamp: &str, kind: &str, payload: Value| encode_line(&json!({"timestamp": stamp, "type": kind, "payload": payload}));

        for entry in entries {
            let stamp = format_iso8601(entry.timestamp());
            match entry {
                UserMessage { text, .. } => {
                    if mirror {
                        lines.push(record(&stamp, "event_msg", json!({
                            "type": "user_message",
                            "message": text,
                            "images": [], "local_images": [],
                            "audio": [], "local_audio": [],
                            "text_elements": [],
                        })));
                    }
                    lines.push(record(&stamp, "response_item", json!({
                        "type": "message",
                        "role": "user",
                        "content": [{"type": "input_text", "text": text}],
                    })));
                }
                AssistantMessage { text, .. } => {
                    if mirror {
                        lines.push(record(&stamp, "event_msg", json!({
                            "type": "agent_message",
                            "message": text,
                            "phase": "final_answer",
                            "memory_citation": null,
                        })));
                    }
                    lines.push(record(&stamp, "response_item", json!({
                        "type": "message",
                        "role": "assistant",
                        "content": [{"type": "output_text", "text": text}],
                    })));
                }
                ToolUse { id, tool, input, .. } => {
                    if mirror {
                        lines.push(commentary(&tool_call_summary(tool, input), &stamp));
                    }
                    lines.push(record(&stamp, "response_item", json!({
                        "type": "function_call",
                        "call_id": id,
                        "name": tool,
                        "arguments": String::from_utf8(input.clone()).unwrap_or_else(|_| "{}".into()),
                    })));
                }
                ToolResult { tool_use_id, output, is_error, .. } => {
                    // A failure is worth showing; a large success is not.
                    if mirror && *is_error {
                        lines.push(commentary(&format!("\u{26A0} {}", truncate(output, 200)), &stamp));
                    }
                    // No error field exists; the failure lives in the output text.
                    lines.push(record(&stamp, "response_item", json!({
                        "type": "function_call_output",
                        "call_id": tool_use_id,
                        "output": output,
                    })));
                }
                SystemNote { text, .. } => lines.push(record(&stamp, "compacted", json!({"message": text}))),
                Image { .. } | HandoffMarker { .. } => {}
            }
        }
        lines
    }
}

/// Carried-over tool activity, shown as commentary: Codex's own tool records
/// need live process state a transcode does not have.
fn commentary(message: &str, stamp: &str) -> String {
    encode_line(&json!({
        "timestamp": stamp,
        "type": "event_msg",
        "payload": {"type": "agent_message", "message": message, "phase": "commentary", "memory_citation": null},
    }))
}

/// One line per tool call, preferring a recognisable argument over JSON.
pub(crate) fn tool_call_summary(tool: &str, input: &[u8]) -> String {
    let arguments = serde_json::from_slice::<Value>(input).ok().and_then(|v| v.as_object().cloned());
    let mut detail: Option<String> = None;
    if let Some(arguments) = &arguments {
        for key in ["command", "cmd", "path", "file_path", "pattern", "query", "url"] {
            let Some(value) = arguments.get(key) else { continue };
            if let Some(list) = as_str_array(Some(value)) {
                detail = Some(list.join(" "));
            } else if let Some(text) = value.as_str() {
                detail = Some(text.into());
            }
            if detail.is_some() {
                break;
            }
        }
        if detail.is_none() && !arguments.is_empty() {
            // Foundation escapes `/`; key order is unspecified there.
            detail = Some(encode_line(&Value::Object(arguments.clone())).replace('/', "\\/"));
        }
    }
    match detail.filter(|d| !d.is_empty()) {
        Some(d) => format!("\u{2699} {tool}  {}", truncate(&d, 160)),
        None => format!("\u{2699} {tool}"),
    }
}

pub(crate) fn truncate(text: &str, limit: usize) -> String {
    let joined = non_empty_lines(text).join(" ");
    let flattened = trim_ws(&joined);
    if char_count(flattened) <= limit {
        return flattened.into();
    }
    format!("{}\u{2026}", char_prefix(flattened, limit))
}

/// Codex's control messages (`<turn_aborted>…</turn_aborted>`) as a note.
fn system_note_text(text: &str) -> Option<String> {
    let trimmed = trim_ws_nl(text);
    let inner = trimmed.strip_prefix("<turn_aborted>")?.strip_suffix("</turn_aborted>")?;
    Some(trim_ws_nl(inner).into())
}

/// Codex content: typed parts, a plain string, or `{text}`.
fn flatten_content(content: Option<&Value>) -> String {
    if let Some(text) = as_str(content) {
        return text.into();
    }
    if let Some(parts) = as_obj_array(content) {
        return parts.iter().filter_map(|p| as_str(p.get("text"))).collect::<Vec<_>>().join("\n");
    }
    as_obj(content).and_then(|d| as_str(d.get("text"))).unwrap_or_default().into()
}

fn parse_data_uri(s: &str) -> Option<(String, Vec<u8>)> {
    if !s.starts_with("data:") {
        return None;
    }
    let comma = s.find(',')?;
    let (header, data) = (&s[..comma], &s[comma + 1..]);
    if !header.contains(";base64") {
        return None;
    }
    let mime = header.replace("data:", "").replace(";base64", "");
    let mime = trim_ws(&mime);
    let data = base64_decode(data, true)?;
    Some((if mime.is_empty() { "image/jpeg".into() } else { mime.into() }, data))
}

impl CodexCodec {
    /// What survives a compaction in plain text (Codex 0.164, 2026-11-07):
    /// the summary item is encrypted, but `retained_context` keeps user and
    /// assistant messages with an `order`. Older rollouts carry a plain
    /// `message` summary instead. Developer items are harness instructions.
    fn retained_entries(&self, payload: &Map<String, Value>, timestamp: SystemTime) -> Vec<CanonicalEntry> {
        let mut entries = vec![];
        if let Some(message) = as_str(payload.get("message")).filter(|m| !is_blank(m)) {
            entries.push(CanonicalEntry::UserMessage { text: message.into(), timestamp });
        }
        if let Some(retained) = as_obj(payload.get("retained_context")) {
            let mut ordered = vec![];
            for (key, is_user) in [("user_messages", true), ("assistant_messages", false)] {
                for message in as_obj_array(retained.get(key)).unwrap_or_default() {
                    let Some(text) = as_str(message.get("text")).filter(|t| !is_blank(t)) else { continue };
                    let order = message.get("order").and_then(Value::as_i64).unwrap_or(i64::MAX);
                    let text = text.to_string();
                    ordered.push((order, if is_user {
                        CanonicalEntry::UserMessage { text, timestamp }
                    } else {
                        CanonicalEntry::AssistantMessage { text, timestamp }
                    }));
                }
            }
            // Stable: user messages first on equal order.
            ordered.sort_by_key(|(order, _)| *order);
            entries.extend(ordered.into_iter().map(|(_, e)| e));
        } else if let Some(history) = as_obj_array(payload.get("replacement_history")) {
            for item in history {
                if as_str(item.get("type")) == Some("message")
                    && matches!(as_str(item.get("role")), Some("user" | "assistant"))
                {
                    self.response_item(item, timestamp, &mut entries);
                }
            }
        }
        entries
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollout_name_dates() {
        let name = "rollout-2026-09-08T01-18-36-0199a213-81c0-7800-8aa1-bbab2a035a53.jsonl";
        let date = rollout_creation_date(name).unwrap();
        assert_eq!(format_iso8601(date), "2026-09-08T01:18:36.000Z");
        assert!(rollout_creation_date("rollout-x.jsonl").is_none());
    }

    #[test]
    fn summaries() {
        assert_eq!(tool_call_summary("shell", br#"{"command":["ls","-la"]}"#), "\u{2699} shell  ls -la");
        assert_eq!(tool_call_summary("x", b"{}"), "\u{2699} x");
        assert_eq!(truncate("a\n\nb ", 10), "a b");
        assert_eq!(truncate("abcdef", 3), "abc\u{2026}");
        assert_eq!(system_note_text(" <turn_aborted> why </turn_aborted>\n"), Some("why".into()));
    }
}

#[cfg(test)]
mod discover_tests {
    use super::*;

    #[test]
    fn discovers_what_it_wrote() {
        let home = std::env::temp_dir().join(format!("codex-{}", uuid_upper()));
        let now = from_unix(1_767_323_045.5004);
        let codec = CodexCodec::new(home.to_string_lossy().into(), "1".into(), "p".into(), "m".into(), Some(now), Arc::new(NoImages));
        let id = uuid::Uuid::new_v4().to_string();
        let handle = codec.write_native(vec![], "/w".into(), id.clone()).unwrap();
        let found = codec.discover_session("/w".into(), from_unix(1_767_323_045.5004 - 60.0));
        assert_eq!(found.map(|f| f.path), handle.transcript_path, "{:?}", walk(&codec.sessions()));
        let _ = std::fs::remove_dir_all(home);
    }
}
