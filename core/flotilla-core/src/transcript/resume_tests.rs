//! `read_for_resume` on compacted transcripts. Fixtures mirror the record
//! shapes measured on real transcripts on 2026-11-07.

use std::sync::Arc;

use serde_json::{Value, json};

use super::{CanonicalEntry, NoImages, claude::ClaudeCodec, codex::CodexCodec};

fn write(lines: &[Value]) -> String {
    let dir = std::env::temp_dir().join(format!("resume-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.jsonl");
    std::fs::write(&path, lines.iter().map(Value::to_string).collect::<Vec<_>>().join("\n")).unwrap();
    path.to_string_lossy().into_owned()
}

fn texts(entries: Vec<CanonicalEntry>) -> Vec<String> {
    entries
        .into_iter()
        .filter_map(|e| match e {
            CanonicalEntry::UserMessage { text, .. } => Some(format!("U:{text}")),
            CanonicalEntry::AssistantMessage { text, .. } => Some(format!("A:{text}")),
            _ => None,
        })
        .collect()
}

fn claude_codec() -> Arc<ClaudeCodec> {
    ClaudeCodec::new("/nonexistent".into(), "2.1.291".into(), "default".into(), None, Arc::new(NoImages))
}

fn codex_codec() -> Arc<CodexCodec> {
    CodexCodec::new("/nonexistent".into(), "0.125.0".into(), "openai".into(), "gpt-5-codex".into(), None, Arc::new(NoImages))
}

fn claude(uuid: &str, kind: &str, text: &str) -> Value {
    json!({"uuid": uuid, "parentUuid": null, "type": kind, "sessionId": "s",
           "timestamp": "2026-11-07T10:00:00.000Z", "message": {"role": kind, "content": text}})
}

fn boundary(uuid: &str, head: Option<&str>, anchor: Option<&str>, tail: Option<&str>) -> Value {
    let mut segment = serde_json::Map::new();
    for (k, v) in [("headUuid", head), ("anchorUuid", anchor), ("tailUuid", tail)] {
        if let Some(v) = v {
            segment.insert(k.into(), json!(v));
        }
    }
    json!({"uuid": uuid, "type": "system", "subtype": "compact_boundary", "content": "Conversation compacted",
           "timestamp": "2026-11-07T10:05:00.000Z",
           "compactMetadata": {"trigger": "auto", "preservedSegment": segment}})
}

#[test]
fn claude_summary_then_preserved_span_then_later_turns() {
    let path = write(&[
        claude("u1", "user", "old question"),
        claude("a1", "assistant", "old answer"),
        claude("u2", "user", "kept question"),
        claude("a2", "assistant", "kept answer"),
        boundary("b", Some("u2"), Some("s1"), Some("a2")),
        claude("s1", "user", "Summary: codeword PELICAN-42."),
        claude("u3", "user", "new question"),
        claude("a3", "assistant", "new answer"),
    ]);
    let codec = claude_codec();
    assert_eq!(
        texts(codec.read_for_resume(path.clone()).unwrap()),
        ["U:Summary: codeword PELICAN-42.", "U:kept question", "A:kept answer", "U:new question", "A:new answer"]
    );
    assert_eq!(texts(codec.read_native(path).unwrap())[0], "U:old question");
}

#[test]
fn claude_uses_only_the_last_compaction() {
    let path = write(&[
        claude("u1", "user", "first era"),
        boundary("b1", None, Some("s1"), None),
        claude("s1", "user", "summary one"),
        claude("u2", "user", "second era"),
        boundary("b2", Some("u2"), Some("s2"), Some("u2")),
        claude("s2", "user", "summary two"),
        claude("u3", "user", "third era"),
    ]);
    assert_eq!(texts(claude_codec().read_for_resume(path).unwrap()), ["U:summary two", "U:second era", "U:third era"]);
}

#[test]
fn claude_boundary_without_segment_keeps_what_follows() {
    let path = write(&[
        claude("u1", "user", "gone"),
        boundary("b", None, None, None),
        claude("s1", "user", "summary"),
        claude("u2", "user", "after"),
    ]);
    assert_eq!(texts(claude_codec().read_for_resume(path).unwrap()), ["U:summary", "U:after"]);
}

#[test]
fn claude_without_compaction_is_unchanged() {
    let path = write(&[claude("u1", "user", "hello"), claude("a1", "assistant", "hi")]);
    let codec = claude_codec();
    assert_eq!(texts(codec.read_for_resume(path.clone()).unwrap()), texts(codec.read_native(path).unwrap()));
}

fn codex(kind: &str, payload: Value) -> Value {
    json!({"timestamp": "2026-11-07T10:00:00.000Z", "type": kind, "payload": payload})
}

fn codex_message(role: &str, text: &str) -> Value {
    let part = if role == "user" { "input_text" } else { "output_text" };
    codex("response_item", json!({"type": "message", "role": role, "content": [{"type": part, "text": text}]}))
}

#[test]
fn codex_retained_context_in_order() {
    let path = write(&[
        codex("session_meta", json!({"id": "s"})),
        codex_message("user", "dropped by compaction"),
        codex("compacted", json!({
            "message": "",
            "replacement_history": [
                {"type": "message", "role": "developer", "content": [{"type": "input_text", "text": "harness rules"}]},
                {"type": "compaction", "encrypted_content": "gAAAA"}
            ],
            "retained_context": {
                "user_messages": [{"order": 0, "text": "remember PELICAN-42"}, {"order": 3, "text": "then use SQLite"}],
                "assistant_messages": [{"order": 1, "text": "noted"}, {"order": 4, "text": "SQLite it is"}]
            }
        })),
        codex_message("user", "after compaction"),
    ]);
    assert_eq!(
        texts(codex_codec().read_for_resume(path).unwrap()),
        ["U:remember PELICAN-42", "A:noted", "U:then use SQLite", "A:SQLite it is", "U:after compaction"]
    );
}

#[test]
fn codex_plain_summary_becomes_a_user_turn() {
    let path = write(&[
        codex_message("user", "dropped"),
        codex("compacted", json!({"message": "Summary: codeword PELICAN-42"})),
        codex_message("assistant", "continuing"),
    ]);
    assert_eq!(texts(codex_codec().read_for_resume(path).unwrap()), ["U:Summary: codeword PELICAN-42", "A:continuing"]);
}

#[test]
fn codex_replacement_history_keeps_conversation_roles() {
    let path = write(&[codex("compacted", json!({
        "message": "",
        "replacement_history": [
            {"type": "message", "role": "developer", "content": [{"type": "input_text", "text": "harness"}]},
            {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "kept prompt"}]}
        ]
    }))]);
    assert_eq!(texts(codex_codec().read_for_resume(path).unwrap()), ["U:kept prompt"]);
}
