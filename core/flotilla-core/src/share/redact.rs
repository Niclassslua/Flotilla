//! Masks secrets in a transcript before it leaves the machine and rewrites
//! the sender's absolute paths to tokens. Port of the Swift `SecretRedactor`;
//! rule ids and patterns are part of the wire format (manifest counts).
//!
//! Pattern-based, so a net with holes: a secret with no recognisable shape
//! and no matching environment variable passes. Images are not scanned.

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use regex::Regex;

use super::package::{HOME_TOKEN, WORKTREE_TOKEN, map_strings};
use crate::transcript::CanonicalEntry;

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct RedactionHit {
    pub rule: String,
    /// Index into the entries passed to `redact`.
    pub entry_index: u64,
    /// About 40 characters either side, already masked.
    pub context: String,
}

/// Applied in order; a masked span is never rescanned, because the
/// placeholder contains no character a later rule matches on.
static RULES: LazyLock<Vec<(&str, Regex, usize)>> = LazyLock::new(|| {
    [
        ("private-key", r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----", 0),
        ("aws-access-key", r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b", 0),
        ("github-token", r"\b(?:gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{60,})\b", 0),
        ("anthropic-key", r"\bsk-ant-[A-Za-z0-9_-]{20,}", 0),
        ("openai-key", r"\bsk-(?:proj-)?[A-Za-z0-9_-]{20,}", 0),
        ("slack-token", r"\bxox[abposr]-[A-Za-z0-9-]{10,}", 0),
        ("stripe-key", r"\b(?:sk|rk)_live_[A-Za-z0-9]{20,}", 0),
        ("google-api-key", r"\bAIza[0-9A-Za-z_-]{35}\b", 0),
        ("jwt", r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}", 0),
        ("url-credentials", r#"[A-Za-z][A-Za-z0-9+.-]*://([^/\s:@"']+:[^/\s@"']+)@"#, 1),
        (
            "env-assignment",
            r#"(?m)^[ \t]*(?:export[ \t]+)?[A-Za-z0-9_]*(?:SECRET|TOKEN|PASSWORD|PASSWD|API_KEY|APIKEY|PRIVATE_KEY|ACCESS_KEY)[A-Za-z0-9_]*[ \t]*[=:][ \t]*["']?([^\s"'\\\[][^\s"'\\]{3,})"#,
            1,
        ),
    ]
    .into_iter()
    .map(|(id, p, g)| (id, Regex::new(p).expect("redaction pattern compiles"), g))
    .collect()
});

const SENSITIVE_NAME_FRAGMENTS: [&str; 8] =
    ["SECRET", "TOKEN", "PASSWORD", "PASSWD", "API_KEY", "APIKEY", "PRIVATE_KEY", "ACCESS_KEY"];

pub struct SecretRedactor {
    known_values: Vec<String>,
    worktree_path: Option<String>,
    home_path: Option<String>,
}

impl SecretRedactor {
    /// `environment`: values of sensitive-looking variables at least 12
    /// characters long are masked wherever they appear (`known-env-value`).
    pub fn new(environment: &HashMap<String, String>, worktree_path: Option<&str>, home_path: Option<&str>) -> Self {
        let mut known_values: Vec<String> = environment
            .iter()
            .filter(|(name, value)| {
                value.chars().count() >= 12 && SENSITIVE_NAME_FRAGMENTS.iter().any(|f| name.to_uppercase().contains(f))
            })
            .map(|(_, v)| v.clone())
            .collect();
        // Longest first, so a value that contains another is masked whole.
        known_values.sort_by_key(|v| std::cmp::Reverse(v.chars().count()));
        Self {
            known_values,
            worktree_path: worktree_path.map(trim_trailing_slash),
            home_path: home_path.map(trim_trailing_slash),
        }
    }

    pub fn redact(&self, entries: Vec<CanonicalEntry>) -> (Vec<CanonicalEntry>, Vec<RedactionHit>) {
        let mut hits = Vec::new();
        let redacted = entries
            .into_iter()
            .enumerate()
            .map(|(index, entry)| {
                map_strings(entry, &mut |text| {
                    let (masked, found) = self.redact_secrets(text);
                    hits.extend(found.into_iter().map(|(rule, context)| RedactionHit {
                        rule,
                        entry_index: index as u64,
                        context,
                    }));
                    self.replace_paths(&masked)
                })
            })
            .collect();
        (redacted, hits)
    }

    /// Secrets only, no path tokens — for the manifest's goal.
    pub fn redact_secrets(&self, text: &str) -> (String, Vec<(String, String)>) {
        let mut text = text.to_string();
        let mut hits = Vec::new();

        for value in &self.known_values {
            if value.is_empty() || !text.contains(value.as_str()) {
                continue;
            }
            let found = text.match_indices(value.as_str()).map(|(i, m)| i..i + m.len()).collect();
            let ranges = replace_ranges(&mut text, found, "known-env-value");
            hits.extend(ranges.into_iter().map(|r| ("known-env-value".to_string(), context(&text, r))));
        }

        for (id, regex, group) in RULES.iter() {
            let found: Vec<_> = regex.captures_iter(&text).filter_map(|c| c.get(*group)).map(|m| m.range()).collect();
            if found.is_empty() {
                continue;
            }
            let ranges = replace_ranges(&mut text, found, id);
            hits.extend(ranges.into_iter().map(|r| (id.to_string(), context(&text, r))));
        }
        (text, hits)
    }

    /// The worktree first — it usually lives inside home, and the longer
    /// prefix must win. Also the JSON-escaped `\/Users\/…` spelling.
    fn replace_paths(&self, text: &str) -> String {
        let mut text = text.to_string();
        for (path, token) in [(&self.worktree_path, WORKTREE_TOKEN), (&self.home_path, HOME_TOKEN)] {
            let Some(path) = path.as_deref().filter(|p| !p.is_empty()) else { continue };
            text = text.replace(path, token).replace(&path.replace('/', "\\/"), token);
        }
        text
    }
}

/// Import side: `<worktree>` becomes the recipient's worktree. `<home>` is
/// deliberately left alone, so a transcript can't address the recipient's home.
pub fn resolve_worktree_token(entries: Vec<CanonicalEntry>, worktree_path: &str) -> Vec<CanonicalEntry> {
    let path = trim_trailing_slash(worktree_path);
    entries.into_iter().map(|e| map_strings(e, &mut |t| t.replace(WORKTREE_TOKEN, &path))).collect()
}

pub fn counts(hits: &[RedactionHit]) -> BTreeMap<String, i64> {
    hits.iter().fold(BTreeMap::new(), |mut m, h| {
        *m.entry(h.rule.clone()).or_default() += 1;
        m
    })
}

/// Replaces non-overlapping, ascending `ranges` with the rule's placeholder;
/// returns where each placeholder ended up.
fn replace_ranges(text: &mut String, ranges: Vec<std::ops::Range<usize>>, rule: &str) -> Vec<std::ops::Range<usize>> {
    let placeholder = format!("[REDACTED:{rule}]");
    let mut out = String::with_capacity(text.len());
    let mut placed = Vec::with_capacity(ranges.len());
    let mut last = 0;
    for r in ranges {
        out.push_str(&text[last..r.start]);
        placed.push(out.len()..out.len() + placeholder.len());
        out.push_str(&placeholder);
        last = r.end;
    }
    out.push_str(&text[last..]);
    *text = out;
    placed
}

/// ~40 characters either side of `mask`, cut at word boundaries, newlines
/// joined, with ellipses where cut.
fn context(text: &str, mask: std::ops::Range<usize>) -> String {
    let before: Vec<char> = text[..mask.start].chars().collect();
    let after: Vec<char> = text[mask.end..].chars().collect();
    let mut tail = &before[before.len().saturating_sub(40)..];
    let cut_start = tail.len() < before.len();
    if cut_start {
        if let Some(space) = tail.iter().position(|c| c.is_whitespace()) {
            tail = &tail[space + 1..];
        }
    }
    let mut head = &after[..after.len().min(40)];
    let cut_end = head.len() < after.len();
    if cut_end {
        if let Some(space) = head.iter().rposition(|c| c.is_whitespace()) {
            head = &head[..space];
        }
    }
    let snippet: String = tail.iter().collect::<String>() + &text[mask] + &head.iter().collect::<String>();
    let joined = snippet.split(['\n', '\r', '\u{2028}', '\u{2029}', '\u{0B}', '\u{0C}', '\u{85}']).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
    format!(
        "{}{}{}",
        if cut_start { "…" } else { "" },
        joined.trim_matches([' ', '\t']),
        if cut_end { "…" } else { "" }
    )
}

fn trim_trailing_slash(path: &str) -> String {
    if path.chars().count() > 1 && path.ends_with('/') { path[..path.len() - 1].into() } else { path.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    fn r() -> SecretRedactor {
        SecretRedactor::new(&HashMap::new(), None, None)
    }

    fn masked(text: &str) -> String {
        r().redact_secrets(text).0
    }

    #[test]
    fn every_rule_masks_its_shape() {
        let cases = [
            ("-----BEGIN RSA PRIVATE KEY-----\nabc\n-----END RSA PRIVATE KEY-----", "[REDACTED:private-key]"),
            ("key AKIAABCDEFGHIJKLMNOP here", "key [REDACTED:aws-access-key] here"),
            (&format!("t ghp_{}", "a".repeat(36)), "t [REDACTED:github-token]"),
            (&format!("sk-ant-{}", "a".repeat(20)), "[REDACTED:anthropic-key]"),
            (&format!("sk-proj-{}", "b".repeat(20)), "[REDACTED:openai-key]"),
            ("xoxb-1234567890-abc", "[REDACTED:slack-token]"),
            (&format!("sk_live_{}", "c".repeat(20)), "[REDACTED:stripe-key]"),
            (&format!("AIza{}", "d".repeat(35)), "[REDACTED:google-api-key]"),
            ("eyJhbGciOiJIUzI1.eyJzdWIiOiIxMjM0.SflKxwRJSMeKKF2QT4", "[REDACTED:jwt]"),
            ("https://bob:hunter22@example.com/x", "https://[REDACTED:url-credentials]@example.com/x"),
            ("export API_TOKEN=\"abcd1234\"", "export API_TOKEN=\"[REDACTED:env-assignment]\""),
        ];
        for (input, expected) in cases {
            assert_eq!(masked(input), expected, "{input}");
        }
    }

    #[test]
    fn ordinary_text_is_untouched() {
        for text in ["skip the task-list", "TOKEN=[REDACTED:jwt]", "TOKEN=abc", "https://example.com/a:b", "sk-short"] {
            assert_eq!(masked(text), text);
        }
    }

    #[test]
    fn known_env_values_longest_first_with_context() {
        let env = HashMap::from([
            ("MY_SECRET".to_string(), "supersecretvalue1".to_string()),
            ("OTHER_TOKEN".to_string(), "supersecret".to_string()), // < 12, ignored
            ("HOME".to_string(), "/Users/someone-long".to_string()),
        ]);
        let (text, hits) = SecretRedactor::new(&env, None, None).redact_secrets("a supersecretvalue1 b supersecret");
        assert_eq!(text, "a [REDACTED:known-env-value] b supersecret");
        assert_eq!(hits, vec![("known-env-value".to_string(), "a [REDACTED:known-env-value] b supersecret".to_string())]);
    }

    #[test]
    fn context_cuts_at_words() {
        let text = format!("{} AKIAABCDEFGHIJKLMNOP {}", "word ".repeat(20), "tail ".repeat(20));
        let (_, hits) = r().redact_secrets(&text);
        assert_eq!(hits[0].1, "…word word word word word word word  [REDACTED:aws-access-key] tail tail tail tail tail tail tail…");
    }

    #[test]
    fn paths_become_tokens_and_worktree_resolves() {
        let red = SecretRedactor::new(&HashMap::new(), Some("/Users/a/repo/"), Some("/Users/a"));
        let entries = vec![
            CanonicalEntry::UserMessage { text: "/Users/a/repo/x and /Users/a/y".into(), timestamp: SystemTime::UNIX_EPOCH },
            CanonicalEntry::ToolUse { id: "1".into(), tool: "Read".into(), input: br#"{"p":"\/Users\/a\/repo\/f"}"#.to_vec(), timestamp: SystemTime::UNIX_EPOCH },
        ];
        let (out, hits) = red.redact(entries);
        assert!(hits.is_empty());
        let CanonicalEntry::UserMessage { text, .. } = &out[0] else { panic!() };
        assert_eq!(text, "<worktree>/x and <home>/y");
        let CanonicalEntry::ToolUse { input, .. } = &out[1] else { panic!() };
        assert_eq!(input, br#"{"p":"<worktree>\/f"}"#);
        let back = resolve_worktree_token(out, "/tmp/wt/");
        let CanonicalEntry::UserMessage { text, .. } = &back[0] else { panic!() };
        assert_eq!(text, "/tmp/wt/x and <home>/y");
    }
}
