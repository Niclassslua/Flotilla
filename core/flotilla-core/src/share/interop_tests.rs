//! Byte-compatibility with the Swift app, against `fixtures/share/` written
//! by the Swift implementation (ShareFixtureWriter, 2026-12-29) before it was
//! removed. A Mac share must open on Linux and the other way round.

use std::collections::HashMap;
use std::path::PathBuf;

use super::package::{ShareManifest, decode_transcript, encode_transcript};
use super::redact::SecretRedactor;
use crate::domain::AgentKind;
use crate::store::records::{decode_share, decode_share_origin};
use crate::transcript::{CanonicalEntry, parse_iso8601};

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/share").join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn redacted_transcript_matches_swift_bytes_and_hits() {
    // Swift's `Date` counts from 2001, so 1_700_000_000.123 lands on .122;
    // take the instant from the fixture rather than re-deriving it.
    let t = parse_iso8601("2023-11-14T22:13:20.122Z").unwrap();
    let entries = vec![
        CanonicalEntry::UserMessage { text: "edit /Users/a/repo/x.swift — ünïcode \"quoted\" \\ slash/ok".into(), timestamp: t },
        CanonicalEntry::AssistantMessage { text: "token sk-ant-abcdefghijklmnopqrstuvwxyz and AKIAABCDEFGHIJKLMNOP".into(), timestamp: t },
        CanonicalEntry::ToolUse { id: "t1".into(), tool: "Bash".into(), input: br#"{"command":"cat \/Users\/a\/repo\/.env"}"#.to_vec(), timestamp: t },
        CanonicalEntry::ToolResult { tool_use_id: "t1".into(), output: "export API_TOKEN=\"abcd1234efgh\"\nDB=postgres://u:pw1234@h/db".into(), is_error: false, timestamp: t },
        CanonicalEntry::Image { mime_type: "image/png".into(), base64: "iVBORw0KGgo=".into(), filename: None, timestamp: t },
        CanonicalEntry::HandoffMarker { from: AgentKind::ClaudeCode, to: AgentKind::CodexCli, reason: "moved".into(), timestamp: t },
        CanonicalEntry::SystemNote { text: "note".into(), timestamp: t },
    ];
    let env = HashMap::from([("MY_SECRET".to_string(), "supersecretvalue1".to_string())]);
    let (redacted, hits) = SecretRedactor::new(&env, Some("/Users/a/repo"), Some("/Users/a")).redact(entries);
    let swift = fixture("transcript.jsonl");
    assert_eq!(String::from_utf8(encode_transcript(&redacted)).unwrap(), String::from_utf8(swift.clone()).unwrap());
    assert_eq!(encode_transcript(&decode_transcript(&swift)), swift);
    let ours: String = hits.iter().map(|h| format!("{}\t{}\t{}\n", h.rule, h.entry_index, h.context)).collect();
    assert_eq!(ours, String::from_utf8(fixture("hits.tsv")).unwrap());
}

#[test]
fn swift_manifest_and_store_json_decode() {
    let m = ShareManifest::decode(&fixture("manifest.json")).unwrap();
    assert_eq!((m.share_id.as_str(), m.shared_at_unix_ms, m.session.agent), ("ab12cd34", 1_700_000_000_000, AgentKind::CodexCli));
    assert_eq!((m.code.pull_request, m.session.linked_issue_number, m.sender.git_email.as_deref()), (Some(12), Some(7), None));
    assert_eq!(m.transcript.redactions.get("url-credentials"), Some(&1));
    assert_eq!(ShareManifest::decode(&m.encode()).unwrap(), m);

    let share = decode_share(std::str::from_utf8(&fixture("session-share.json")).unwrap()).unwrap();
    assert_eq!((share.shared_at_unix_ms, share.comment_id, share.ref_name.as_str()), (1_700_000_000_500, Some(99), "refs/flotilla/shares/alice/t-ab12cd34"));
    let origin = decode_share_origin(std::str::from_utf8(&fixture("share-origin.json")).unwrap()).unwrap();
    assert_eq!((origin.shared_at_unix_ms, origin.source_agent), (1_700_000_000_000, AgentKind::CodexCli));
}
