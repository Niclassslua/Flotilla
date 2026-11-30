//! OpenCode sessions, moved through its own `export` / `import` /
//! `session delete` commands. Mirrors `OpenCodeTranscriptCodec`'s file half:
//! running those commands stays with the caller.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};

use super::*;

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct OpenCodeCodec {
    staging: PathBuf,
    provider_id: String,
    model_id: String,
    agent_mode: String,
    version: String,
    fixed_now: Option<SystemTime>,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl OpenCodeCodec {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn new(
        staging: String,
        provider_id: String,
        model_id: String,
        agent_mode: String,
        version: String,
        fixed_now: Option<SystemTime>,
    ) -> Arc<Self> {
        Arc::new(Self { staging: staging.into(), provider_id, model_id, agent_mode, version, fixed_now })
    }

    /// Where `opencode export` should write a source session.
    pub fn export_path(&self, session_id: String) -> Result<String> {
        create_private_dir(&self.staging)?;
        Ok(self.staging.join(format!("source-{session_id}.json")).to_string_lossy().into_owned())
    }

    pub fn embedded_session_id(&self, path: String) -> Result<Option<String>> {
        let root = read_json(Path::new(&path))?;
        Ok(root.get("info").and_then(|i| i.get("id")).and_then(Value::as_str).map(str::to_string))
    }

    pub fn read_native(&self, path: String) -> Result<Vec<CanonicalEntry>> {
        let root = read_json(Path::new(&path))?;
        let Some(messages) = as_obj_array(root.get("messages")) else { return Ok(vec![]) };
        let mut entries = vec![];
        for message in messages {
            let Some(info) = as_obj(message.get("info")) else { continue };
            let Some(role) = as_str(info.get("role")) else { continue };
            let stamp = as_f64(as_obj(info.get("time")).and_then(|t| t.get("created")))
                .map_or_else(distant_past, |ms| from_unix(ms / 1000.0));
            for part in as_obj_array(message.get("parts")).unwrap_or_default() {
                if let Some(text) = as_str(part.get("text")).filter(|t| !t.is_empty()) {
                    match role {
                        "user" => entries.push(CanonicalEntry::UserMessage { text: text.into(), timestamp: stamp }),
                        "assistant" => entries.push(CanonicalEntry::AssistantMessage { text: text.into(), timestamp: stamp }),
                        _ => {}
                    }
                } else if let Some(tool) = as_str(part.get("tool")) {
                    let empty = serde_json::Map::new();
                    let state = as_obj(part.get("state")).unwrap_or(&empty);
                    let input = serde_json::to_vec(state.get("input").unwrap_or(&json!({}))).unwrap_or_default();
                    let id = as_str(part.get("callID")).or(as_str(part.get("id"))).map_or_else(uuid_upper, str::to_string);
                    entries.push(CanonicalEntry::ToolUse { id: id.clone(), tool: tool.into(), input, timestamp: stamp });
                    if let Some(output) = as_str(state.get("output")) {
                        entries.push(CanonicalEntry::ToolResult {
                            tool_use_id: id,
                            output: output.into(),
                            is_error: as_str(state.get("status")) == Some("error"),
                            timestamp: stamp,
                        });
                    }
                }
            }
        }
        Ok(entries)
    }

    pub fn sanitize(&self, entries: Vec<CanonicalEntry>) -> Vec<CanonicalEntry> {
        fold_tools_into_text(entries)
    }

    /// Writes the `opencode import` payload; the caller runs the import.
    pub fn write_import_payload(&self, entries: Vec<CanonicalEntry>, working_directory: String, session_id: String) -> Result<ResumeHandle> {
        use CanonicalEntry::*;
        let open_code_id = open_code_session_id(&session_id);
        let directory = working_directory.as_str();
        let created = (unix_seconds(self.now()) * 1000.0) as i64;
        let mut messages = vec![];
        let mut previous: Option<String> = None;

        for (index, entry) in entries.iter().enumerate() {
            let (role, text) = match entry {
                UserMessage { text, .. } => ("user", text),
                AssistantMessage { text, .. } | SystemNote { text, .. } => ("assistant", text),
                _ => continue,
            };
            if is_blank(text) {
                continue;
            }
            let message_id = identifier("msg", &open_code_id, index);
            let part_id = identifier("prt", &open_code_id, index);
            let stamp = (unix_seconds(entry.timestamp()) * 1000.0) as i64;
            let mut info = json!({"role": role, "agent": self.agent_mode, "id": message_id, "sessionID": open_code_id});
            if role == "user" {
                info["time"] = json!({"created": stamp});
                info["model"] = json!({"providerID": self.provider_id, "modelID": self.model_id});
                info["summary"] = json!({"diffs": []});
            } else {
                if let Some(previous) = &previous {
                    info["parentID"] = json!(previous);
                }
                info["mode"] = json!(self.agent_mode);
                info["path"] = json!({"cwd": directory, "root": "/"});
                info["cost"] = json!(0);
                info["tokens"] = json!({"total": 0, "input": 0, "output": 0, "reasoning": 0, "cache": {"write": 0, "read": 0}});
                info["modelID"] = json!(self.model_id);
                info["providerID"] = json!(self.provider_id);
                info["time"] = json!({"created": stamp, "completed": stamp});
                info["finish"] = json!("stop");
            }
            messages.push(json!({
                "info": info,
                "parts": [{"type": "text", "text": text, "id": part_id, "sessionID": open_code_id, "messageID": message_id}],
            }));
            previous = Some(message_id);
        }

        let payload = json!({
            "info": {
                "id": open_code_id,
                "slug": "flotilla-handoff",
                "projectID": "global",
                "directory": directory,
                "path": directory.trim_start_matches('/'),
                "title": "Handed off to OpenCode",
                "agent": self.agent_mode,
                "model": {"id": self.model_id, "providerID": self.provider_id, "variant": "default"},
                "version": self.version,
                "summary": {"additions": 0, "deletions": 0, "files": 0},
                "cost": 0,
                "tokens": {"input": 0, "output": 0, "reasoning": 0, "cache": {"read": 0, "write": 0}},
                "time": {"created": created, "updated": created},
            },
            "messages": messages,
        });
        create_private_dir(&self.staging)?;
        let file = self.staging.join(format!("{open_code_id}.json"));
        write_atomically(&file, encode_line(&payload).as_bytes())?;
        Ok(ResumeHandle { native_session_id: open_code_id, transcript_path: Some(file.to_string_lossy().into_owned()) })
    }

    /// Removes staged export and import files for a session.
    pub fn remove_staged(&self, session_id: String) {
        remove_item(&self.staging.join(format!("source-{session_id}.json")));
        remove_item(&self.staging.join(format!("{session_id}.json")));
    }
}

impl OpenCodeCodec {
    fn now(&self) -> SystemTime {
        self.fixed_now.unwrap_or_else(SystemTime::now)
    }
}

fn read_json(path: &Path) -> Result<Value> {
    let bytes = std::fs::read(path).map_err(|e| io_error(path, e))?;
    serde_json::from_slice(&bytes).map_err(|e| TranscriptError::Malformed { path: path.to_string_lossy().into_owned(), detail: e.to_string() })
}

/// OpenCode ids are `ses_`/`msg_`/`prt_` plus a token derived from the id
/// Flotilla pinned, so they are reproducible.
pub(crate) fn open_code_session_id(session_id: &str) -> String {
    format!("ses_{}", token(session_id))
}

fn identifier(prefix: &str, session: &str, index: usize) -> String {
    let token: String = token(session).chars().take(22).collect();
    format!("{prefix}_{token}{index:04}")
}

fn token(value: &str) -> String {
    let allowed: String = value.to_lowercase().chars().filter(|c| c.is_alphabetic() || c.is_numeric()).collect();
    let padded = format!("{allowed}{}", "0".repeat(26usize.saturating_sub(allowed.chars().count())));
    padded.chars().take(26).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers() {
        assert_eq!(open_code_session_id("0199A213-81C0-7800-8AA1-BBAB2A035A53"), "ses_0199a21381c078008aa1bbab2a");
        assert_eq!(identifier("msg", "ses_0199a21381c078008aa1bbab2a", 7), "msg_ses0199a21381c078008aa0007");
        assert_eq!(token("ab"), "ab000000000000000000000000");
    }
}
