//! Cursor Agent CLI conversations. Mirrors `CursorTranscriptCodec`: the
//! display transcript is `~/.cursor/projects/<slug>/agent-transcripts/<id>/<id>.jsonl`,
//! chat state `~/.cursor/chats/<md5(cwd)>/<id>/`. Seeding `store.db` (by
//! running `agent --resume`) stays with the caller.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use md5::{Digest, Md5};
use serde_json::{json, Map, Value};

use super::*;
use crate::swift_compat::non_empty_lines;

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct CursorCodec {
    home: PathBuf,
    fixed_now: Option<SystemTime>,
    images: Images,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl CursorCodec {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn new(home: String, fixed_now: Option<SystemTime>, images: Arc<dyn ImageDownsampler>) -> Arc<Self> {
        Arc::new(Self { home: home.into(), fixed_now, images })
    }

    pub fn transcript_path(&self, session_id: String, working_directory: String) -> Option<String> {
        let candidates = cursor_project_slugs(working_directory).into_iter().map(|slug| self.projects().join(slug));
        candidates
            .chain(visible_children(&self.projects()))
            .map(|project| transcript_in(&project, &session_id))
            .find(|p| exists(p))
            .map(|p| p.to_string_lossy().into_owned())
    }

    /// Records carry no id; the file and directory names are the chat id.
    pub fn embedded_session_id(&self, path: String) -> Option<String> {
        let name = last_path_component(&path);
        let stem = match name.rfind('.') {
            Some(i) if i > 0 => name[..i].to_string(),
            _ => name,
        };
        if is_uuid(&stem) {
            return Some(stem);
        }
        let parent = path.trim_end_matches('/').rsplit_once('/').map_or("", |(p, _)| p);
        Some(last_path_component(parent))
    }

    pub fn read_native(&self, path: String) -> Result<Vec<CanonicalEntry>> {
        let contents = read_string(Path::new(&path))?;
        Ok(self.read(&non_empty_lines(&contents)))
    }

    pub fn read_records(&self, lines: Vec<String>) -> Vec<CanonicalEntry> {
        self.read(&lines.iter().map(String::as_str).collect::<Vec<_>>())
    }

    /// The chat this launch started: `createdAtMs` (or the directory's
    /// creation date) at or after `since`, earliest first.
    pub fn discover_session(&self, working_directory: String, since: SystemTime) -> Option<DiscoveredSession> {
        let bucket = self.chats().join(cursor_chat_bucket_hash(working_directory.clone()));
        let mut best: Option<(String, String, SystemTime)> = None;
        for dir in visible_children(&bucket) {
            let meta_path = dir.join("meta.json");
            let Some(meta) = std::fs::read_to_string(&meta_path).ok().and_then(|s| decode_object(&s)) else { continue };
            let metadata = std::fs::metadata(&dir).ok();
            let created = as_f64(meta.get("createdAtMs"))
                .map(|ms| from_unix(ms / 1000.0))
                .or_else(|| metadata.as_ref().and_then(|m| m.created().ok()))
                .or_else(|| metadata.as_ref().and_then(|m| m.modified().ok()))
                .unwrap_or_else(distant_past);
            if created < since {
                continue;
            }
            let id = last_path_component(&dir.to_string_lossy());
            let path = self
                .transcript_path(id.clone(), working_directory.clone())
                .unwrap_or_else(|| meta_path.to_string_lossy().into_owned());
            if best.as_ref().is_none_or(|b| created < b.2) {
                best = Some((id, path, created));
            }
        }
        best.map(|(session_id, path, _)| DiscoveredSession { session_id, path })
    }

    pub fn sanitize(&self, entries: Vec<CanonicalEntry>) -> Vec<CanonicalEntry> {
        fold_tools_into_text(entries)
    }

    /// Writes the display transcript and `meta.json`. The caller seeds
    /// `store.db` afterwards.
    pub fn write_native(&self, entries: Vec<CanonicalEntry>, working_directory: String, session_id: String) -> Result<ResumeHandle> {
        use CanonicalEntry::*;
        if !is_uuid(&session_id) {
            return Err(TranscriptError::InvalidSessionId { id: session_id });
        }
        let slug = cursor_project_slugs(working_directory.clone()).remove(0);
        let transcript = transcript_in(&self.projects().join(slug), &session_id);
        let transcript_dir = transcript.parent().unwrap();
        std::fs::create_dir_all(transcript_dir).map_err(|e| io_error(transcript_dir, e))?;

        let mut lines = vec![];
        for entry in &entries {
            let line = match entry {
                UserMessage { text, .. } | SystemNote { text, .. } => encode_record("user", &wrap_user_query(text)),
                AssistantMessage { text, .. } => encode_record("assistant", text),
                HandoffMarker { from, to, reason, .. } => encode_record(
                    "user",
                    &wrap_user_query(&format!("Handed off from {} to {}: {reason}", from.display_name(), to.display_name())),
                ),
                _ => continue,
            };
            lines.push(line);
        }
        let body = if lines.is_empty() { String::new() } else { lines.join("\n") + "\n" };
        write_atomically(&transcript, body.as_bytes())?;

        let chat = self.chat_directory(&session_id, &working_directory);
        std::fs::create_dir_all(&chat).map_err(|e| io_error(&chat, e))?;
        let now_ms = (unix_seconds(self.now()) * 1000.0) as i64;
        let meta = json!({
            "schemaVersion": 1,
            "createdAtMs": now_ms,
            "updatedAtMs": now_ms,
            "hasConversation": !lines.is_empty(),
            "cwd": working_directory,
            "title": "Flotilla handoff",
        });
        write_atomically(&chat.join("meta.json"), encode_line(&meta).as_bytes())?;
        Ok(ResumeHandle { native_session_id: session_id, transcript_path: Some(transcript.to_string_lossy().into_owned()) })
    }

    pub fn remove_native_state(&self, session_id: String, working_directory: String) {
        remove_item(&self.chat_directory(&session_id, &working_directory));
        let slugs = cursor_project_slugs(working_directory).into_iter().map(|slug| self.projects().join(slug));
        // Also every project, for when the slug drifted.
        for project in slugs.chain(visible_children(&self.projects())) {
            remove_item(&project.join("agent-transcripts").join(&session_id));
        }
    }
}

/// Cursor's project directory candidates: the path with `/` → `-`, with and
/// without a `private` prefix.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn cursor_project_slugs(working_directory: String) -> Vec<String> {
    let path = working_directory.as_str();
    let without_private = path.strip_prefix("/private").unwrap_or(path);
    let dashed = |s: &str| s.replace('/', "-");
    vec![
        dashed(path).trim_matches('-').to_string(),
        dashed(without_private).trim_matches('-').to_string(),
        format!("private{}", dashed(path)),
        format!("private-{}", dashed(without_private).trim_matches('-')),
    ]
}

/// Chat bucket directories are `md5(cwd)` in hex.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn cursor_chat_bucket_hash(cwd: String) -> String {
    Md5::digest(cwd.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn transcript_in(project: &Path, session_id: &str) -> PathBuf {
    project.join("agent-transcripts").join(session_id).join(format!("{session_id}.jsonl"))
}

impl CursorCodec {
    fn projects(&self) -> PathBuf {
        self.home.join(".cursor").join("projects")
    }

    fn chats(&self) -> PathBuf {
        self.home.join(".cursor").join("chats")
    }

    fn chat_directory(&self, session_id: &str, working_directory: &str) -> PathBuf {
        self.chats().join(cursor_chat_bucket_hash(working_directory.into())).join(session_id)
    }

    fn now(&self) -> SystemTime {
        self.fixed_now.unwrap_or_else(SystemTime::now)
    }

    fn read(&self, lines: &[&str]) -> Vec<CanonicalEntry> {
        let stamp = self.now();
        let mut entries = vec![];
        let mut synthesized_tool_id = 0;
        let text_entry = |role: Option<&str>, texts: &[&str]| -> Option<CanonicalEntry> {
            let text = texts
                .iter()
                .map(|t| strip_harness_wrappers(t))
                // Some models' end-of-sequence token leaks into the reply.
                .map(|t| trim_ws_nl(&t.replace("<|eos|>", "")).to_string())
                .filter(|t| !t.is_empty() && t != "[REDACTED]")
                .collect::<Vec<_>>()
                .join("\n");
            if text.is_empty() {
                return None;
            }
            match role? {
                "user" => Some(CanonicalEntry::UserMessage { text, timestamp: stamp }),
                "assistant" => Some(CanonicalEntry::AssistantMessage { text, timestamp: stamp }),
                _ => None,
            }
        };

        for line in lines {
            let Some(record) = decode_object(line) else { continue };
            // Cursor keeps only the latest `turn_ended`, so this note lasts
            // until the user goes on.
            if as_str(record.get("type")) == Some("turn_ended") && as_str(record.get("status")) == Some("error") {
                let reason = as_str(record.get("error")).map_or(".".to_string(), |r| format!(": {r}"));
                entries.push(CanonicalEntry::SystemNote { text: format!("Cursor stopped with an error{reason}"), timestamp: stamp });
                continue;
            }
            let role = as_str(record.get("role"));
            let message = as_obj(record.get("message")).unwrap_or(&record);
            let content = message.get("content");

            // Tool calls but never results, and no inline image bytes:
            // screenshots arrive as image paths in a `Read` or in markdown.
            if let Some(blocks) = as_obj_array(content) {
                let mut texts: Vec<&str> = vec![];
                let mut record_entries = vec![];
                for block in blocks {
                    match as_str(block.get("type")) {
                        Some("text") => texts.extend(as_str(block.get("text"))),
                        Some("tool_use") => {
                            let Some(name) = as_str(block.get("name")) else { continue };
                            let empty = Map::new();
                            let input = as_obj(block.get("input")).unwrap_or(&empty);
                            synthesized_tool_id += 1;
                            let id = as_str(block.get("id"))
                                .filter(|id| !id.is_empty())
                                .map_or_else(|| format!("cursor-tool-{synthesized_tool_id}"), str::to_string);
                            record_entries.push(CanonicalEntry::ToolUse {
                                id,
                                tool: name.into(),
                                input: encode_line(&Value::Object(input.clone())).into_bytes(),
                                timestamp: stamp,
                            });
                            if let Some(path) = image_path_from_tool_input(input) {
                                record_entries.extend(self.image_entry(path, stamp));
                            }
                        }
                        _ => {}
                    }
                }
                if role.is_some() {
                    entries.extend(text_entry(role, &texts));
                    if matches!(role, Some("assistant" | "user")) {
                        for raw in &texts {
                            for path in markdown_image_paths(raw) {
                                record_entries.extend(self.image_entry(&path, stamp));
                            }
                        }
                    }
                }
                entries.extend(record_entries);
                continue;
            }

            let Some(text) = as_str(content) else { continue };
            if role.is_some() {
                entries.extend(text_entry(role, &[text]));
            }
        }
        dedupe_images(entries)
    }

    fn image_entry(&self, raw: &str, timestamp: SystemTime) -> Option<CanonicalEntry> {
        let path = if raw.starts_with("file://") {
            file_url_path(raw)?
        } else if let Some(rest) = raw.strip_prefix("~/") {
            join_path(&self.home_for_tilde(), rest)
        } else {
            absolute_path(raw)
        };
        let shrunk = self.images.downsample_file(path.clone())?;
        // The full path, so the screenshot panel's path heuristics still apply.
        Some(CanonicalEntry::Image { mime_type: shrunk.mime_type, base64: shrunk.base64, filename: Some(path), timestamp })
    }

    /// `expandingTildeInPath` uses the real home, not the injected one.
    fn home_for_tilde(&self) -> String {
        std::env::var("HOME").unwrap_or_else(|_| self.home.to_string_lossy().into_owned())
    }
}

/// The first image path among a tool call's path-like inputs.
fn image_path_from_tool_input(input: &Map<String, Value>) -> Option<&str> {
    ["path", "file_path", "filePath", "url"].iter().filter_map(|k| as_str(input.get(*k))).find(|p| is_image_path(p))
}

/// ICU's `\s`: `[\t\n\f\r\p{Z}]`.
fn is_icu_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{0C}' | '\r') || (c.is_whitespace() && !c.is_control())
}

/// Paths from `![alt](/abs/path.png "title")` links; remote URLs skipped.
/// Hand-written equivalent of the Swift regex
/// `!\[(?:[^\]]*)\]\(([^)\s]+)(?:\s+\"[^\"]*\")?\)`.
fn markdown_image_paths(text: &str) -> Vec<String> {
    let mut paths = vec![];
    let mut from = 0;
    while let Some(offset) = text[from..].find("![") {
        let start = from + offset;
        match match_image_link(&text[start..]) {
            Some((path, length)) => {
                paths.push(path);
                from = start + length;
            }
            None => from = start + 1,
        }
    }
    paths
        .into_iter()
        .filter_map(|mut path| {
            if path.starts_with('<') && path.ends_with('>') && path.len() >= 2 {
                path = path[1..path.len() - 1].to_string();
            }
            if path.starts_with("http://") || path.starts_with("https://") || !is_image_path(&path) {
                return None;
            }
            Some(path)
        })
        .collect()
}

/// Matches one link at the start of `s`: (captured path, match length).
fn match_image_link(s: &str) -> Option<(String, usize)> {
    let rest = s.strip_prefix("![")?;
    let close = rest.find(']')?;
    let after = rest[close + 1..].strip_prefix('(')?;
    let path_len = after.find(|c: char| c == ')' || is_icu_space(c)).unwrap_or(after.len());
    if path_len == 0 {
        return None;
    }
    let path = &after[..path_len];
    let mut tail = &after[path_len..];
    if !tail.starts_with(')') {
        // Optional ` "title"`.
        let spaces = tail.len() - tail.trim_start_matches(is_icu_space).len();
        if spaces == 0 {
            return None;
        }
        let quoted = tail[spaces..].strip_prefix('"')?;
        let end = quoted.find('"')?;
        tail = &quoted[end + 1..];
        if !tail.starts_with(')') {
            return None;
        }
    }
    let length = s.len() - tail.len() + 1;
    Some((path.to_string(), length))
}

/// ICU line terminators, which `.` does not match.
fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\u{0B}' | '\u{0C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// Cursor wraps user turns in `<user_query>` and often a `<timestamp>`.
pub(crate) fn strip_harness_wrappers(text: &str) -> String {
    let mut result = text.to_string();
    if let (Some(start), Some(end)) = (result.find("<user_query>"), result.find("</user_query>")) {
        let inner_start = start + "<user_query>".len();
        // Swift traps when the close tag comes first; keep the text instead.
        if end >= inner_start {
            result = result[inner_start..end].to_string();
        }
    }
    // First `<timestamp>.*?</timestamp>`, `.` not crossing a line break.
    let mut from = 0;
    while let Some(offset) = result[from..].find("<timestamp>") {
        let start = from + offset;
        let body = &result[start + "<timestamp>".len()..];
        let line = &body[..body.find(is_line_terminator).unwrap_or(body.len())];
        if let Some(end) = line.find("</timestamp>") {
            let stop = start + "<timestamp>".len() + end + "</timestamp>".len();
            result.replace_range(start..stop, "");
            break;
        }
        from = start + 1;
    }
    trim_ws_nl(&result).to_string()
}

fn wrap_user_query(text: &str) -> String {
    format!("<user_query>\n{text}\n</user_query>")
}

fn encode_record(role: &str, text: &str) -> String {
    encode_line(&json!({"role": role, "message": {"content": [{"type": "text", "text": text}]}}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_links() {
        assert_eq!(markdown_image_paths("see ![shot](/tmp/a.png) and ![x](<\"/b.jpg\">)"), vec!["/tmp/a.png"]);
        assert_eq!(markdown_image_paths(r#"![a](/c.png "title")"#), vec!["/c.png"]);
        assert!(markdown_image_paths("![a](https://x/y.png)").is_empty());
        assert!(markdown_image_paths("![a](/c.png \"t\" x)").is_empty());
        assert_eq!(markdown_image_paths("![![a](/d.png)"), vec!["/d.png"]);
    }

    #[test]
    fn wrappers() {
        assert_eq!(strip_harness_wrappers("<user_query>\n<timestamp>now</timestamp> hi\n</user_query>"), "hi");
        assert_eq!(strip_harness_wrappers("<timestamp>a\nb</timestamp> x"), "<timestamp>a\nb</timestamp> x");
        assert_eq!(cursor_chat_bucket_hash("".into()), "d41d8cd98f00b204e9800998ecf8427e");
    }
}
