//! Consolidated session ID discovery (via transcript codecs) and
//! title-by-ID lookups per agent.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use super::descriptor::{agent_descriptor, SessionDiscoveryFormat};
use super::fetch::{AgentCommandRunner, SystemCommandRunner};
use super::title::synthesize_title;
use crate::domain::AgentKind;
use crate::transcript::antigravity::AntigravityCodec;
use crate::transcript::claude::ClaudeCodec;
use crate::transcript::codex::CodexCodec;
use crate::transcript::cursor::{cursor_chat_bucket_hash, CursorCodec};
use crate::transcript::NoImages;

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct DiscoveredSessionMeta {
    pub id: String,
    pub title: Option<String>,
    pub is_custom_title: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SessionTitleLookup {
    pub title: String,
    pub is_custom_title: bool,
}

fn default_home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

fn default_antigravity_brain() -> PathBuf {
    if let Ok(custom) = std::env::var("JETSKI_APP_DATA_DIR") {
        if !custom.is_empty() {
            return PathBuf::from(custom).join("brain");
        }
    }
    PathBuf::from(default_home()).join(".gemini/antigravity-cli/brain")
}

/// Discovers a session's native ID (if not already known) using the transcript
/// codecs' creation-time + exact-cwd rule, and looks up its title by ID.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn discover_session_metadata(
    agent: AgentKind,
    known_session_id: Option<String>,
    working_directory: String,
    since_unix_seconds: f64,
) -> Option<DiscoveredSessionMeta> {
    discover_session_metadata_with_home(
        agent,
        known_session_id,
        working_directory,
        since_unix_seconds,
        default_home(),
        None,
        true,
    )
}

/// Looks up a session's title by its known native ID.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn session_title_for_id(
    agent: AgentKind,
    session_id: String,
    working_directory: String,
) -> Option<SessionTitleLookup> {
    session_title_for_id_with_home(agent, session_id, working_directory, default_home(), None, true)
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn discover_session_metadata_in_home(
    agent: AgentKind,
    known_session_id: Option<String>,
    working_directory: String,
    since_unix_seconds: f64,
    home: String,
    antigravity_brain_override: Option<String>,
    allow_cli: bool,
) -> Option<DiscoveredSessionMeta> {
    discover_session_metadata_with_home(
        agent,
        known_session_id,
        working_directory,
        since_unix_seconds,
        home,
        antigravity_brain_override.map(PathBuf::from),
        allow_cli,
    )
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn session_title_for_id_in_home(
    agent: AgentKind,
    session_id: String,
    working_directory: String,
    home: String,
    antigravity_brain_override: Option<String>,
    allow_cli: bool,
) -> Option<SessionTitleLookup> {
    session_title_for_id_with_home(
        agent,
        session_id,
        working_directory,
        home,
        antigravity_brain_override.map(PathBuf::from),
        allow_cli,
    )
}

pub fn discover_session_metadata_with_home(
    agent: AgentKind,
    known_session_id: Option<String>,
    working_directory: String,
    since_unix_seconds: f64,
    home: String,
    antigravity_brain_override: Option<PathBuf>,
    allow_cli: bool,
) -> Option<DiscoveredSessionMeta> {
    let since = if since_unix_seconds > 0.0 {
        UNIX_EPOCH + Duration::from_secs_f64(since_unix_seconds)
    } else {
        UNIX_EPOCH
    };

    let known = known_session_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let id = match known {
        Some(id) => id,
        None => discover_id_via_transcript(
            agent,
            &working_directory,
            since,
            &home,
            antigravity_brain_override.as_deref(),
            allow_cli,
        )?,
    };

    let title_lookup = session_title_for_id_with_home(
        agent,
        id.clone(),
        working_directory,
        home,
        antigravity_brain_override,
        allow_cli,
    );

    Some(DiscoveredSessionMeta {
        id,
        title: title_lookup.as_ref().map(|t| t.title.clone()),
        is_custom_title: title_lookup.is_some_and(|t| t.is_custom_title),
    })
}

fn discover_id_via_transcript(
    agent: AgentKind,
    working_directory: &str,
    since: SystemTime,
    home: &str,
    antigravity_brain_override: Option<&Path>,
    allow_cli: bool,
) -> Option<String> {
    let format = agent_descriptor(agent).session_discovery_format;
    match format {
        SessionDiscoveryFormat::ClaudeJsonl => None,
        SessionDiscoveryFormat::CodexSqliteAndIndex => {
            let codec = CodexCodec::new(
                home.to_string(),
                String::new(),
                String::new(),
                String::new(),
                None,
                Arc::new(NoImages),
            );
            if let Some(found) = codec.discover_session(working_directory.to_string(), since) {
                return Some(found.session_id);
            }
            if let Ok(canon) = fs::canonicalize(working_directory) {
                let canon_str = canon.to_string_lossy().into_owned();
                if canon_str != working_directory {
                    return codec.discover_session(canon_str, since).map(|d| d.session_id);
                }
            }
            None
        }
        SessionDiscoveryFormat::AntigravityTranscriptAndDb => {
            let brain = antigravity_brain_override
                .map(PathBuf::from)
                .unwrap_or_else(default_antigravity_brain);
            let codec = AntigravityCodec::new(brain.to_string_lossy().into_owned(), None);
            codec
                .discover_session(working_directory.to_string(), since)
                .map(|d| d.session_id)
        }
        SessionDiscoveryFormat::CursorMetaJson => {
            let codec = CursorCodec::new(home.to_string(), None, Arc::new(NoImages));
            if let Some(found) = codec.discover_session(working_directory.to_string(), since) {
                return Some(found.session_id);
            }
            if let Ok(canon) = fs::canonicalize(working_directory) {
                let canon_str = canon.to_string_lossy().into_owned();
                if canon_str != working_directory {
                    return codec.discover_session(canon_str, since).map(|d| d.session_id);
                }
            }
            None
        }
        SessionDiscoveryFormat::OpenCodeCliAndDb => {
            discover_opencode_id(working_directory, since, home, allow_cli)
        }
    }
}

pub fn session_title_for_id_with_home(
    agent: AgentKind,
    session_id: String,
    working_directory: String,
    home: String,
    antigravity_brain_override: Option<PathBuf>,
    allow_cli: bool,
) -> Option<SessionTitleLookup> {
    let format = agent_descriptor(agent).session_discovery_format;
    match format {
        SessionDiscoveryFormat::ClaudeJsonl => {
            claude_title_for_id(&session_id, &working_directory, &home)
        }
        SessionDiscoveryFormat::CodexSqliteAndIndex => codex_title_for_id(&session_id, &home),
        SessionDiscoveryFormat::OpenCodeCliAndDb => {
            opencode_title_for_id(&session_id, &home, allow_cli)
        }
        SessionDiscoveryFormat::AntigravityTranscriptAndDb => {
            let brain = antigravity_brain_override.unwrap_or_else(default_antigravity_brain);
            antigravity_title_for_id(&session_id, &brain)
        }
        SessionDiscoveryFormat::CursorMetaJson => {
            cursor_title_for_id(&session_id, &working_directory, &home)
        }
    }
}

fn valid_title(raw: &str, max_chars: usize) -> Option<String> {
    let clean = raw.trim();
    if clean.is_empty() || clean.contains('\n') || clean.chars().count() > max_chars {
        return None;
    }
    Some(clean.to_string())
}

// MARK: - Claude

fn claude_title_for_id(session_id: &str, working_directory: &str, home: &str) -> Option<SessionTitleLookup> {
    let codec = ClaudeCodec::new(
        home.to_string(),
        String::new(),
        String::new(),
        None,
        Arc::new(NoImages),
    );
    let path_str = codec.transcript_path(session_id.to_string(), working_directory.to_string())?;
    let path = Path::new(&path_str);
    let mut file = File::open(path).ok()?;
    let file_len = file.metadata().ok()?.len();

    let mut head_buf = vec![0u8; (256 * 1024).min(file_len as usize)];
    let n = file.read(&mut head_buf).ok()?;
    head_buf.truncate(n);
    let head = String::from_utf8_lossy(&head_buf);

    let mut ai_title: Option<String> = None;
    let mut custom_title: Option<String> = None;
    let mut prompt_title: Option<String> = None;

    for line in head.split('\n') {
        if !line.contains("title") && !line.contains("\"user\"") {
            continue;
        }
        let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        match obj.get("type").and_then(Value::as_str) {
            Some("custom-title") => {
                if let Some(t) = obj.get("customTitle").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                    custom_title = Some(t.to_string());
                }
            }
            Some("ai-title") => {
                if let Some(t) = obj.get("aiTitle").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                    ai_title = Some(t.to_string());
                }
            }
            Some("user") if prompt_title.is_none() => {
                if let Some(content) = obj
                    .get("message")
                    .and_then(Value::as_object)
                    .and_then(|m| m.get("content"))
                    .and_then(Value::as_str)
                {
                    let first = content.lines().next().unwrap_or(content).trim();
                    if !first.is_empty() {
                        prompt_title = Some(first.chars().take(60).collect());
                    }
                }
            }
            _ => {}
        }
    }

    if file_len > 256 * 1024 {
        let tail_offset = file_len.saturating_sub(32 * 1024);
        if file.seek(SeekFrom::Start(tail_offset)).is_ok() {
            let mut tail_buf = Vec::new();
            if file.read_to_end(&mut tail_buf).is_ok() {
                let tail = String::from_utf8_lossy(&tail_buf);
                for line in tail.split('\n') {
                    if !line.contains("custom-title") {
                        continue;
                    }
                    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(line) else {
                        continue;
                    };
                    if obj.get("type").and_then(Value::as_str) == Some("custom-title") {
                        if let Some(t) = obj.get("customTitle").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                            custom_title = Some(t.to_string());
                        }
                    }
                }
            }
        }
    }

    let is_custom = custom_title.is_some();
    let resolved = custom_title.or(ai_title).or(prompt_title)?;
    let title = valid_title(&resolved, 120)?;
    Some(SessionTitleLookup {
        title,
        is_custom_title: is_custom,
    })
}

// MARK: - Codex

fn codex_title_for_id(session_id: &str, home: &str) -> Option<SessionTitleLookup> {
    let codex_dir = Path::new(home).join(".codex");
    let mut found: Option<SessionTitleLookup> = None;

    let db_path = codex_dir.join("state_5.sqlite");
    if db_path.exists() {
        if let Ok(conn) = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY) {
            if let Ok(mut stmt) = conn.prepare("SELECT name, title FROM threads WHERE id = ?1 LIMIT 1;") {
                if let Ok(mut rows) = stmt.query([session_id]) {
                    if let Ok(Some(row)) = rows.next() {
                        let raw_name: Option<String> = row.get(0).ok();
                        let raw_title: Option<String> = row.get(1).ok();
                        if let Some(t) = raw_name.as_deref().and_then(|s| valid_title(s, 100)) {
                            found = Some(SessionTitleLookup {
                                title: t,
                                is_custom_title: true,
                            });
                        } else if let Some(synth) = raw_title
                            .as_deref()
                            .and_then(|p| synthesize_title(p.to_string(), 48))
                        {
                            found = Some(SessionTitleLookup {
                                title: synth,
                                is_custom_title: false,
                            });
                        }
                    }
                }
            }
        }
    }

    let index_path = codex_dir.join("session_index.jsonl");
    if let Ok(text) = fs::read_to_string(&index_path) {
        for line in text.split('\n') {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            if obj.get("id").and_then(Value::as_str) != Some(session_id) {
                continue;
            }
            let candidate = obj
                .get("thread_name")
                .and_then(Value::as_str)
                .or_else(|| obj.get("name").and_then(Value::as_str));
            if let Some(t) = candidate.and_then(|s| valid_title(s, 100)) {
                found = Some(SessionTitleLookup {
                    title: t,
                    is_custom_title: true,
                });
            } else if let Some(synth) = obj
                .get("title")
                .and_then(Value::as_str)
                .and_then(|p| synthesize_title(p.to_string(), 48))
            {
                found = Some(SessionTitleLookup {
                    title: synth,
                    is_custom_title: false,
                });
            }
        }
    }

    found
}

// MARK: - OpenCode

fn parse_opencode_timestamp(val: f64) -> SystemTime {
    let secs = if val > 1_000_000_000_000.0 {
        val / 1000.0
    } else {
        val
    };
    UNIX_EPOCH + Duration::from_secs_f64(secs.max(0.0))
}

fn opencode_cli_sessions() -> Option<Vec<Value>> {
    let runner = SystemCommandRunner;
    let exe = runner.locate("opencode".into())?;
    let res = runner.run(
        exe,
        vec!["session".into(), "list".into(), "--format".into(), "json".into()],
        None,
        5_000,
    )?;
    if res.exit_code != 0 {
        return None;
    }
    let start = res.stdout.find('[')?;
    serde_json::from_str::<Vec<Value>>(&res.stdout[start..]).ok()
}

fn discover_opencode_id(
    working_directory: &str,
    since: SystemTime,
    home: &str,
    allow_cli: bool,
) -> Option<String> {
    if allow_cli {
        if let Some(rows) = opencode_cli_sessions() {
            let mut best: Option<(String, SystemTime)> = None;
            for row in rows {
                let Some(id) = row.get("id").and_then(Value::as_str) else { continue };
                let Some(dir) = row.get("directory").and_then(Value::as_str) else { continue };
                if dir != working_directory {
                    continue;
                }
                let Some(created) = row.get("created").and_then(Value::as_f64).map(parse_opencode_timestamp) else {
                    continue;
                };
                if created < since {
                    continue;
                }
                if best.as_ref().is_none_or(|b| created < b.1) {
                    best = Some((id.to_string(), created));
                }
            }
            if let Some((id, _)) = best {
                return Some(id);
            }
        }
    }

    let db_path = Path::new(home).join(".local/share/opencode/opencode.db");
    let conn = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let has_time_created = {
        let mut stmt = conn.prepare("PRAGMA table_info(session);").ok()?;
        let mut rows = stmt.query([]).ok()?;
        let mut found = false;
        while let Ok(Some(row)) = rows.next() {
            if row.get::<_, String>(1).ok().as_deref() == Some("time_created") {
                found = true;
                break;
            }
        }
        found
    };
    let time_col = if has_time_created { "time_created" } else { "time_updated" };
    let query = format!("SELECT id, {time_col} FROM session WHERE directory = ?1 ORDER BY {time_col} ASC;");
    let mut stmt = conn.prepare(&query).ok()?;
    let mut rows = stmt.query([working_directory]).ok()?;
    while let Ok(Some(row)) = rows.next() {
        let Ok(id) = row.get::<_, String>(0) else { continue };
        let Ok(ts) = row.get::<_, i64>(1) else { continue };
        let stamp = parse_opencode_timestamp(ts as f64);
        if stamp >= since {
            return Some(id);
        }
    }
    None
}

fn opencode_title_for_id(session_id: &str, home: &str, allow_cli: bool) -> Option<SessionTitleLookup> {
    if allow_cli {
        if let Some(rows) = opencode_cli_sessions() {
            for row in rows {
                if row.get("id").and_then(Value::as_str) != Some(session_id) {
                    continue;
                }
                if let Some(raw) = row.get("title").and_then(Value::as_str) {
                    if let Some(title) = valid_title(raw, 120) {
                        if !title.starts_with("New session - ") {
                            return Some(SessionTitleLookup {
                                title,
                                is_custom_title: true,
                            });
                        }
                    }
                }
            }
        }
    }

    let db_path = Path::new(home).join(".local/share/opencode/opencode.db");
    let conn = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let query = "SELECT s.title, (SELECT p.data FROM part p WHERE p.session_id = s.id AND p.data LIKE '%\"type\":\"text\"%' ORDER BY p.time_created ASC LIMIT 1) FROM session s WHERE s.id = ?1 LIMIT 1;";
    let mut stmt = conn.prepare(query).ok()?;
    let mut rows = stmt.query([session_id]).ok()?;
    let row = rows.next().ok()??;
    let raw_title: String = row.get(0).unwrap_or_default();
    let part_json: Option<String> = row.get(1).ok();

    let trimmed = raw_title.trim();
    if !trimmed.is_empty() && !trimmed.starts_with("New session - ") {
        if let Some(t) = valid_title(trimmed, 120) {
            return Some(SessionTitleLookup {
                title: t,
                is_custom_title: true,
            });
        }
        if let Some(synth) = synthesize_title(trimmed.to_string(), 48) {
            return Some(SessionTitleLookup {
                title: synth,
                is_custom_title: false,
            });
        }
    }

    if let Some(part) = part_json {
        if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(&part) {
            if let Some(text) = obj.get("text").and_then(Value::as_str) {
                if let Some(synth) = synthesize_title(text.to_string(), 48) {
                    return Some(SessionTitleLookup {
                        title: synth,
                        is_custom_title: false,
                    });
                }
            }
        }
    }

    None
}

// MARK: - Antigravity

fn antigravity_title_for_id(session_id: &str, brain: &Path) -> Option<SessionTitleLookup> {
    let log_file = brain.join(session_id).join(".system_generated/logs/transcript.jsonl");
    if let Ok(text) = fs::read_to_string(&log_file) {
        for line in text.split('\n') {
            if !line.contains("USER Objective:") {
                continue;
            }
            let content = serde_json::from_str::<Value>(line)
                .ok()
                .and_then(|v| v.get("content").and_then(Value::as_str).map(str::to_string))
                .unwrap_or_else(|| line.replace("\\n", "\n").replace("\\r", ""));
            if let Some(pos) = content.find("USER Objective:") {
                let after = content[pos + "USER Objective:".len()..].trim();
                if let Some(first) = after.lines().map(str::trim).find(|l| !l.is_empty()) {
                    if let Some(title) = valid_title(first, 100) {
                        return Some(SessionTitleLookup {
                            title,
                            is_custom_title: true,
                        });
                    }
                }
            }
        }
    }

    let db_path = brain.parent()?.join("conversation_summaries.db");
    let conn = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let mut stmt = conn
        .prepare("SELECT title FROM conversation_summaries WHERE conversation_id = ?1 LIMIT 1;")
        .ok()?;
    let mut rows = stmt.query([session_id]).ok()?;
    let row = rows.next().ok()??;
    let raw: String = row.get(0).ok()?;
    let title = valid_title(&raw, 120)?;
    Some(SessionTitleLookup {
        title,
        is_custom_title: true,
    })
}

// MARK: - Cursor

fn cursor_title_for_id(session_id: &str, working_directory: &str, home: &str) -> Option<SessionTitleLookup> {
    let chats = Path::new(home).join(".cursor/chats");
    let real_cwd = fs::canonicalize(working_directory)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| working_directory.to_string());

    let mut candidates = vec![
        chats.join(cursor_chat_bucket_hash(real_cwd)).join(session_id).join("meta.json"),
        chats.join(cursor_chat_bucket_hash(working_directory.to_string())).join(session_id).join("meta.json"),
    ];
    if let Ok(buckets) = fs::read_dir(&chats) {
        for entry in buckets.flatten() {
            candidates.push(entry.path().join(session_id).join("meta.json"));
        }
    }

    for meta_path in candidates {
        let Ok(text) = fs::read_to_string(&meta_path) else {
            continue;
        };
        let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if let Some(raw) = obj.get("title").and_then(Value::as_str) {
            if let Some(title) = valid_title(raw, 120) {
                return Some(SessionTitleLookup {
                    title,
                    is_custom_title: true,
                });
            }
        }
        return None;
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flotilla-disc-{label}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn two_sessions_in_one_worktree_picks_correct_session_and_title() {
        let root = temp_dir("two-sessions");
        let worktree = root.join("app");
        let sibling = root.join("my-app-2");
        fs::create_dir_all(&worktree).unwrap();
        fs::create_dir_all(&sibling).unwrap();
        let ws = worktree.to_string_lossy().into_owned();
        let sib = sibling.to_string_lossy().into_owned();
        let launch_unix = 1_780_000_000.0;

        // 1. Claude: known_session_id resolves exact title without sibling pollution.
        let claude_proj = root.join(".claude/projects/-tmp-app");
        let claude_sib = root.join(".claude/projects/-tmp-my-app-2");
        fs::create_dir_all(&claude_proj).unwrap();
        fs::create_dir_all(&claude_sib).unwrap();
        fs::write(
            claude_proj.join("real-id.jsonl"),
            "{\"type\":\"ai-title\",\"aiTitle\":\"Real App Title\"}\n",
        )
        .unwrap();
        fs::write(
            claude_sib.join("sib-id.jsonl"),
            "{\"type\":\"ai-title\",\"aiTitle\":\"Wrong Sibling Title\"}\n",
        )
        .unwrap();
        let claude = discover_session_metadata_with_home(
            AgentKind::ClaudeCode,
            Some("real-id".into()),
            ws.clone(),
            launch_unix,
            root.to_string_lossy().into_owned(),
            None,
            false,
        )
        .unwrap();
        assert_eq!(claude.id, "real-id");
        assert_eq!(claude.title.as_deref(), Some("Real App Title"));

        // 2. Codex: two rollout files in same worktree; picks earliest created >= since,
        // ignoring older thread and looking up title by ID.
        let codex_dir = root.join(".codex/sessions/2026/11/30");
        fs::create_dir_all(&codex_dir).unwrap();
        fs::write(
            codex_dir.join("rollout-2026-11-30T10-00-00-11111111-1111-1111-1111-111111111111.jsonl"),
            format!("{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"11111111-1111-1111-1111-111111111111\",\"cwd\":\"{ws}\"}}}}\n"),
        )
        .unwrap();
        fs::write(
            codex_dir.join("rollout-2026-11-30T10-05-00-22222222-2222-2222-2222-222222222222.jsonl"),
            format!("{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"22222222-2222-2222-2222-222222222222\",\"cwd\":\"{ws}\"}}}}\n"),
        )
        .unwrap();
        fs::write(
            root.join(".codex/session_index.jsonl"),
            "{\"id\":\"11111111-1111-1111-1111-111111111111\",\"thread_name\":\"Old Thread\"}\n\
             {\"id\":\"22222222-2222-2222-2222-222222222222\",\"thread_name\":\"New Codex Thread\"}\n",
        )
        .unwrap();
        // 2026-11-30T10:02:00Z = 1796032920
        let codex = discover_session_metadata_with_home(
            AgentKind::CodexCli,
            None,
            ws.clone(),
            1_796_032_920.0,
            root.to_string_lossy().into_owned(),
            None,
            false,
        )
        .unwrap();
        assert_eq!(codex.id, "22222222-2222-2222-2222-222222222222");
        assert_eq!(codex.title.as_deref(), Some("New Codex Thread"));

        // 3. Cursor: two chats in same worktree bucket; picks createdAtMs >= since (chat-new), not older chat-old.
        let real_ws = fs::canonicalize(&worktree).unwrap().to_string_lossy().into_owned();
        let bucket = root.join(".cursor/chats").join(cursor_chat_bucket_hash(real_ws.clone()));
        fs::create_dir_all(bucket.join("chat-old")).unwrap();
        fs::create_dir_all(bucket.join("chat-new")).unwrap();
        let launch_ms = launch_unix * 1000.0;
        fs::write(
            bucket.join("chat-old/meta.json"),
            format!(r#"{{"title":"Old Chat","cwd":"{real_ws}","createdAtMs":{},"updatedAtMs":{}}}"#, launch_ms - 60_000.0, launch_ms + 30_000.0),
        )
        .unwrap();
        fs::write(
            bucket.join("chat-new/meta.json"),
            format!(r#"{{"title":"New Chat","cwd":"{real_ws}","createdAtMs":{},"updatedAtMs":{}}}"#, launch_ms + 2_000.0, launch_ms + 3_000.0),
        )
        .unwrap();
        let cursor = discover_session_metadata_with_home(
            AgentKind::CursorAgent,
            None,
            ws.clone(),
            launch_unix,
            root.to_string_lossy().into_owned(),
            None,
            false,
        )
        .unwrap();
        assert_eq!(cursor.id, "chat-new");
        assert_eq!(cursor.title.as_deref(), Some("New Chat"));

        // 4. OpenCode: SQLite session table with exact directory match (does not match sibling my-app-2).
        let oc_dir = root.join(".local/share/opencode");
        fs::create_dir_all(&oc_dir).unwrap();
        let oc_db = oc_dir.join("opencode.db");
        let conn = Connection::open(&oc_db).unwrap();
        conn.execute_batch(
            "CREATE TABLE session (id text PRIMARY KEY, title text NOT NULL, directory text NOT NULL, time_created integer NOT NULL, time_updated integer NOT NULL);
             CREATE TABLE part (id text PRIMARY KEY, session_id text NOT NULL, data text NOT NULL, time_created integer NOT NULL);",
        )
        .unwrap();
        let t_old = (launch_unix as i64 - 60) * 1000;
        let t_new = (launch_unix as i64 + 5) * 1000;
        let t_sib = (launch_unix as i64 + 1) * 1000;
        conn.execute(
            "INSERT INTO session VALUES ('ses_old', 'Old OpenCode', ?1, ?2, ?3), ('ses_new', 'New OpenCode', ?1, ?4, ?4), ('ses_sib', 'Sibling OpenCode', ?5, ?6, ?6);",
            (&ws, t_old, t_new + 10_000, t_new, &sib, t_sib),
        )
        .unwrap();
        let oc = discover_session_metadata_with_home(
            AgentKind::OpenCode,
            None,
            ws,
            launch_unix,
            root.to_string_lossy().into_owned(),
            None,
            false,
        )
        .unwrap();
        assert_eq!(oc.id, "ses_new");
        assert_eq!(oc.title.as_deref(), Some("New OpenCode"));

        let _ = fs::remove_dir_all(&root);
    }
}
