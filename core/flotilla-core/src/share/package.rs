//! The `flotilla-share/1` package a share commit carries under
//! `.flotilla-share/`: `manifest.json` (who, what, which code) and
//! `transcript.jsonl` (`flotilla.session/1`, one `CanonicalEntry` per line).
//! Wire format of record: `docs/session-sharing.md`; must stay readable by
//! and from the Swift app's `SharePackage.swift`.

use std::collections::BTreeMap;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::domain::AgentKind;
use crate::store::records::parse_agent;
use crate::transcript::{
    CanonicalEntry, base64_decode, base64_encode, format_iso8601, parse_iso8601, unix_seconds,
};

pub const DIRECTORY: &str = ".flotilla-share";
pub const MANIFEST_PATH: &str = ".flotilla-share/manifest.json";
pub const TRANSCRIPT_PATH: &str = ".flotilla-share/transcript.jsonl";
pub const WORKTREE_TOKEN: &str = "<worktree>";
pub const HOME_TOKEN: &str = "<home>";
pub const MANIFEST_FORMAT: &str = "flotilla-share/1";
pub const TRANSCRIPT_FORMAT: &str = "flotilla.session/1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ShareSender {
    pub github_login: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_email: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ShareSessionInfo {
    pub title: String,
    pub goal: String,
    #[serde(with = "agent_raw")]
    pub agent: AgentKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(rename = "createdAt", with = "iso_seconds")]
    pub created_at_unix_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_issue_number: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_issue_title: Option<String>,
    #[serde(rename = "linkedIssueURL", default, skip_serializing_if = "Option::is_none")]
    pub linked_issue_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ShareCode {
    pub head_commit: String,
    pub head_branch: String,
    pub has_uncommitted_changes: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ShareTranscriptInfo {
    pub format: String,
    pub entry_count: i64,
    pub user_turns: i64,
    pub sliced_at_compaction: bool,
    /// Rule id → number of values masked.
    pub redactions: BTreeMap<String, i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ShareManifest {
    pub format: String,
    #[serde(rename = "shareID")]
    pub share_id: String,
    #[serde(rename = "sharedAt", with = "iso_seconds")]
    pub shared_at_unix_ms: i64,
    pub sender: ShareSender,
    pub session: ShareSessionInfo,
    pub code: ShareCode,
    pub transcript: ShareTranscriptInfo,
}

impl ShareManifest {
    /// Only the major version matters: `flotilla-share/1.x` adds fields an
    /// older reader ignores.
    pub fn is_supported(&self) -> bool {
        self.format == MANIFEST_FORMAT || self.format.starts_with(&format!("{MANIFEST_FORMAT}."))
    }

    /// Pretty, sorted keys, slashes unescaped — what the Swift encoder writes,
    /// modulo its `" : "` separator, which no reader cares about.
    pub fn encode(&self) -> Vec<u8> {
        // Through `Value` so keys come out sorted (serde_json's map is a BTreeMap).
        let value = serde_json::to_value(self).expect("manifest serializes");
        serde_json::to_vec_pretty(&value).expect("manifest serializes")
    }

    pub fn decode(data: &[u8]) -> Result<Self, String> {
        serde_json::from_slice(data).map_err(|e| e.to_string())
    }
}

/// `flotilla.session/1`: one entry per line; unknown or broken lines skipped.
pub fn encode_transcript(entries: &[CanonicalEntry]) -> Vec<u8> {
    let mut out = Vec::new();
    for entry in entries {
        out.extend(serde_json::to_vec(&line(entry)).expect("line serializes"));
        out.push(b'\n');
    }
    out
}

pub fn decode_transcript(data: &[u8]) -> Vec<CanonicalEntry> {
    String::from_utf8_lossy(data)
        .split('\n')
        .filter(|l| !l.is_empty())
        .filter_map(|l| serde_json::from_str::<Map<String, Value>>(l).ok())
        .filter_map(|o| entry(&o))
        .collect()
}

fn line(entry: &CanonicalEntry) -> Value {
    use CanonicalEntry::*;
    match entry {
        UserMessage { text, timestamp } => json!({"t": "user", "text": text, "ts": format_iso8601(*timestamp)}),
        AssistantMessage { text, timestamp } => json!({"t": "assistant", "text": text, "ts": format_iso8601(*timestamp)}),
        ToolUse { id, tool, input, timestamp } => json!({
            "t": "toolUse", "id": id, "tool": tool, "input": base64_encode(input), "ts": format_iso8601(*timestamp)
        }),
        ToolResult { tool_use_id, output, is_error, timestamp } => json!({
            "t": "toolResult", "toolUseID": tool_use_id, "output": output, "isError": is_error, "ts": format_iso8601(*timestamp)
        }),
        Image { mime_type, base64, filename, timestamp } => {
            let mut o = json!({"t": "image", "mime": mime_type, "base64": base64, "ts": format_iso8601(*timestamp)});
            if let Some(f) = filename {
                o["filename"] = json!(f);
            }
            o
        }
        HandoffMarker { from, to, reason, timestamp } => json!({
            "t": "handoff", "from": from.case_name(), "to": to.case_name(), "reason": reason, "ts": format_iso8601(*timestamp)
        }),
        SystemNote { text, timestamp } => json!({"t": "system", "text": text, "ts": format_iso8601(*timestamp)}),
    }
}

fn entry(o: &Map<String, Value>) -> Option<CanonicalEntry> {
    let s = |k: &str| o.get(k).and_then(Value::as_str);
    let timestamp = s("ts").and_then(parse_iso8601).unwrap_or(SystemTime::UNIX_EPOCH);
    Some(match s("t")? {
        "user" => CanonicalEntry::UserMessage { text: s("text")?.into(), timestamp },
        "assistant" => CanonicalEntry::AssistantMessage { text: s("text")?.into(), timestamp },
        "toolUse" => CanonicalEntry::ToolUse {
            id: s("id")?.into(),
            tool: s("tool")?.into(),
            input: base64_decode(s("input")?, false)?,
            timestamp,
        },
        "toolResult" => CanonicalEntry::ToolResult {
            tool_use_id: s("toolUseID")?.into(),
            output: s("output").unwrap_or_default().into(),
            is_error: o.get("isError").and_then(Value::as_bool).unwrap_or(false),
            timestamp,
        },
        "image" => CanonicalEntry::Image {
            mime_type: s("mime")?.into(),
            base64: s("base64")?.into(),
            filename: s("filename").map(str::to_string),
            timestamp,
        },
        "handoff" => CanonicalEntry::HandoffMarker {
            from: parse_agent(s("from")?)?,
            to: parse_agent(s("to")?)?,
            reason: s("reason").unwrap_or_default().into(),
            timestamp,
        },
        "system" => CanonicalEntry::SystemNote { text: s("text")?.into(), timestamp },
        _ => return None,
    })
}

/// Every human-readable string rewritten by `f`; `ToolUse.input` as its UTF-8
/// JSON text. Images are left alone.
pub fn map_strings(entry: CanonicalEntry, f: &mut impl FnMut(&str) -> String) -> CanonicalEntry {
    use CanonicalEntry::*;
    match entry {
        UserMessage { text, timestamp } => UserMessage { text: f(&text), timestamp },
        AssistantMessage { text, timestamp } => AssistantMessage { text: f(&text), timestamp },
        ToolUse { id, tool, input, timestamp } => {
            ToolUse { id, tool, input: f(&String::from_utf8_lossy(&input)).into_bytes(), timestamp }
        }
        ToolResult { tool_use_id, output, is_error, timestamp } => {
            ToolResult { tool_use_id, output: f(&output), is_error, timestamp }
        }
        e @ Image { .. } => e,
        HandoffMarker { from, to, reason, timestamp } => HandoffMarker { from, to, reason: f(&reason), timestamp },
        SystemNote { text, timestamp } => SystemNote { text: f(&text), timestamp },
    }
}

/// Unix ms ↔ `Date` with `.iso8601` (whole seconds, `Z`).
mod iso_seconds {
    use super::*;
    use serde::{Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(ms: &i64, s: S) -> Result<S::Ok, S::Error> {
        let t = crate::transcript::from_unix((ms.div_euclid(1000)) as f64);
        let stamp = format_iso8601(t);
        // `…:SS.000Z` → `…:SSZ`
        s.serialize_str(&format!("{}Z", &stamp[..stamp.len() - 5]))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
        let raw = String::deserialize(d)?;
        let t = parse_iso8601(&raw).ok_or_else(|| D::Error::custom(format!("bad date {raw}")))?;
        Ok((unix_seconds(t) * 1000.0).round() as i64)
    }
}

mod agent_raw {
    use super::*;
    use serde::{Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(a: &AgentKind, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(a.case_name())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<AgentKind, D::Error> {
        let raw = String::deserialize(d)?;
        parse_agent(&raw).ok_or_else(|| D::Error::custom(format!("unknown agent {raw}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn at(ms: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_millis(ms)
    }

    #[test]
    fn transcript_round_trips_every_case() {
        let entries = vec![
            CanonicalEntry::UserMessage { text: "hi /a/b".into(), timestamp: at(1_700_000_000_123) },
            CanonicalEntry::AssistantMessage { text: "ok".into(), timestamp: at(1_700_000_000_124) },
            CanonicalEntry::ToolUse { id: "t1".into(), tool: "Bash".into(), input: br#"{"cmd":"ls"}"#.to_vec(), timestamp: at(1_700_000_000_125) },
            CanonicalEntry::ToolResult { tool_use_id: "t1".into(), output: "x".into(), is_error: true, timestamp: at(1_700_000_000_126) },
            CanonicalEntry::Image { mime_type: "image/png".into(), base64: "AAAA".into(), filename: Some("a.png".into()), timestamp: at(1_700_000_000_127) },
            CanonicalEntry::HandoffMarker { from: AgentKind::ClaudeCode, to: AgentKind::CodexCli, reason: "r".into(), timestamp: at(1_700_000_000_128) },
            CanonicalEntry::SystemNote { text: "n".into(), timestamp: at(1_700_000_000_129) },
        ];
        let data = encode_transcript(&entries);
        // Timestamps go through f64 seconds as Foundation's `Date` does, so
        // compare the wire form, which is what must be stable.
        assert_eq!(encode_transcript(&decode_transcript(&data)), data);
        assert_eq!(decode_transcript(&data).len(), entries.len());
        let first = String::from_utf8(data).unwrap().lines().next().unwrap().to_string();
        assert_eq!(first, r#"{"t":"user","text":"hi /a/b","ts":"2023-11-14T22:13:20.123Z"}"#);
    }

    #[test]
    fn unknown_and_broken_lines_are_skipped() {
        let data = b"{\"t\":\"future\"}\nnot json\n{\"t\":\"user\",\"text\":\"a\"}\n";
        assert_eq!(decode_transcript(data), vec![CanonicalEntry::UserMessage { text: "a".into(), timestamp: SystemTime::UNIX_EPOCH }]);
    }

    #[test]
    fn manifest_round_trips_with_swift_shapes() {
        let m = ShareManifest {
            format: MANIFEST_FORMAT.into(),
            share_id: "ab12cd34".into(),
            shared_at_unix_ms: 1_700_000_000_000,
            sender: ShareSender { github_login: "alice".into(), git_name: None, git_email: None },
            session: ShareSessionInfo {
                title: "T".into(), goal: "G".into(), agent: AgentKind::CodexCli, model: None,
                created_at_unix_ms: 1_699_000_000_000, linked_issue_number: Some(3),
                linked_issue_title: None, linked_issue_url: Some("https://x/y".into()),
            },
            code: ShareCode { head_commit: "c".into(), head_branch: "main".into(), has_uncommitted_changes: true, pull_request: None },
            transcript: ShareTranscriptInfo {
                format: TRANSCRIPT_FORMAT.into(), entry_count: 2, user_turns: 1, sliced_at_compaction: false,
                redactions: BTreeMap::from([("jwt".into(), 1)]),
            },
        };
        let text = String::from_utf8(m.encode()).unwrap();
        assert!(text.contains(r#""sharedAt": "2023-11-14T22:13:20Z""#), "{text}");
        assert!(text.contains(r#""agent": "codexCLI""#));
        assert!(text.contains(r#""linkedIssueURL": "https://x/y""#));
        assert!(!text.contains("gitName"));
        assert_eq!(ShareManifest::decode(text.as_bytes()).unwrap(), m);
        assert!(m.is_supported());
        assert!(ShareManifest { format: "flotilla-share/1.4".into(), ..m.clone() }.is_supported());
        assert!(!ShareManifest { format: "flotilla-share/2".into(), ..m }.is_supported());
    }
}
