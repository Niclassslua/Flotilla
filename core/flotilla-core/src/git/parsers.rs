//! Parsing git's output and laying out history. Twin of GitKit's pure parts:
//! `GitService.parse*`/`unquotePath`, `GitCommit` log parsing, `ReviewDiff` and
//! `GitGraphLayout`. Running git itself arrives with M2.

use sha2::{Digest, Sha256};
use crate::swift_compat::{double as swift_double, int as swift_int, lines as swift_lines, non_empty_lines, trim_ws};
use std::collections::HashMap;

// MARK: - Types

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct FileDiffHunk {
    pub header: String,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum DiffStage {
    Staged,
    Unstaged,
    Untracked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct FileDiff {
    pub path: String,
    pub hunks: Vec<FileDiffHunk>,
    pub stage: DiffStage,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct GitDiffStat {
    pub files: i64,
    pub additions: i64,
    pub deletions: i64,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct GitBranch {
    pub name: String,
    pub is_current: bool,
    pub is_remote: bool,
    pub tip_sha: String,
    /// Seconds since 1970; `None` where Swift uses `.distantPast`.
    pub last_commit_date: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum GitCommitRefKind {
    Head,
    LocalBranch,
    RemoteBranch,
    Tag,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct GitCommitRef {
    pub name: String,
    pub kind: GitCommitRefKind,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct GitCommit {
    pub sha: String,
    pub short_sha: String,
    pub parents: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    pub author_date: f64,
    pub committer_name: String,
    pub committer_email: String,
    pub committer_date: f64,
    pub refs: Vec<GitCommitRef>,
    pub subject: String,
    pub body: String,
    pub trailers: HashMap<String, String>,
    pub stat: GitDiffStat,
    pub changed_file_count: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum GitFileChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
    Unmerged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct GitCommitFileChange {
    pub path: String,
    pub previous_path: Option<String>,
    pub kind: GitFileChangeKind,
}

// MARK: - Diff, numstat, branches

/// Twin of `GitService.parseUnifiedDiff`.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_unified_diff(raw: String) -> Vec<FileDiff> {
    let mut diffs = vec![];
    let mut path: Option<String> = None;
    let mut hunks: Vec<FileDiffHunk> = vec![];
    let mut header: Option<String> = None;
    let mut lines: Vec<String> = vec![];

    fn flush_hunk(header: &mut Option<String>, lines: &mut Vec<String>, hunks: &mut Vec<FileDiffHunk>) {
        if let Some(header) = header.take() {
            hunks.push(FileDiffHunk { header, lines: std::mem::take(lines) });
        }
        lines.clear();
    }

    for text in swift_lines(&raw) {
        if let Some(rest) = text.strip_prefix("diff --git ") {
            flush_hunk(&mut header, &mut lines, &mut hunks);
            if let Some(p) = path.take() {
                diffs.push(FileDiff { path: p, hunks: std::mem::take(&mut hunks), stage: DiffStage::Unstaged });
            }
            hunks.clear();
            path = extract_diff_destination_path(rest);
        } else if let Some(remainder) = text.strip_prefix("+++ ") {
            let remainder = trim_ws(remainder);
            if remainder == "/dev/null" {
                // Keeps the path from the `diff --git` line (a deletion).
            } else if let Some(quoted) = remainder.strip_prefix("\"b/") {
                path = Some(unquote_path(format!("\"{quoted}")));
            } else if let Some(plain) = remainder.strip_prefix("b/") {
                path = Some(unquote_path(plain.to_string()));
            } else {
                path = Some(unquote_path(remainder.to_string()));
            }
        } else if text.starts_with("@@ ") {
            flush_hunk(&mut header, &mut lines, &mut hunks);
            header = Some(text.to_string());
        } else if header.is_some() {
            lines.push(text.to_string());
        }
    }
    flush_hunk(&mut header, &mut lines, &mut hunks);
    if let Some(p) = path {
        diffs.push(FileDiff { path: p, hunks, stage: DiffStage::Unstaged });
    }
    diffs
}

/// Twin of `GitService.extractDiffDestinationPath`, quirks included.
fn extract_diff_destination_path(rest: &str) -> Option<String> {
    if let Some(i) = rest.find("\" \"b/") {
        let quoted_dst = &rest[i + 1..]; // starts at the space, as in Swift
        if let Some(stripped) = quoted_dst.strip_prefix("\"b/") {
            return Some(unquote_path(format!("\"{stripped}")));
        }
        return Some(unquote_path(quoted_dst.to_string()));
    }
    if let Some(i) = rest.find(" \"b/") {
        return Some(unquote_path(format!("\"{}", &rest[i + " \"b/".len()..])));
    }
    if let Some(i) = rest.find(" b/") {
        return Some(unquote_path(rest[i + " b/".len()..].to_string()));
    }
    let destination = rest.split(' ').filter(|c| !c.is_empty()).next_back()?;
    if let Some(p) = destination.strip_prefix("b/") {
        return Some(unquote_path(p.to_string()));
    }
    if let Some(p) = destination.strip_prefix("\"b/") {
        return Some(unquote_path(format!("\"{p}")));
    }
    Some(unquote_path(destination.to_string()))
}

/// Unquotes a C-style quoted path from git (escapes and `\OOO` octal bytes).
/// Twin of `GitService.unquotePath`.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn unquote_path(input: String) -> String {
    let trimmed = trim_ws(&input);
    if !(trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"')) {
        return input;
    }
    let inner: Vec<char> = trimmed[1..trimmed.len() - 1].chars().collect();
    let mut bytes: Vec<u8> = vec![];
    let mut i = 0;
    while i < inner.len() {
        let ch = inner[i];
        if ch != '\\' {
            let mut buf = [0u8; 4];
            bytes.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
            i += 1;
            continue;
        }
        let Some(&next) = inner.get(i + 1) else {
            bytes.push(b'\\');
            break;
        };
        let simple = match next {
            'a' => Some(0x07),
            'b' => Some(0x08),
            't' => Some(0x09),
            'n' => Some(0x0A),
            'v' => Some(0x0B),
            'f' => Some(0x0C),
            'r' => Some(0x0D),
            '"' => Some(b'"'),
            '\\' => Some(b'\\'),
            _ => None,
        };
        if let Some(byte) = simple {
            bytes.push(byte);
            i += 2;
        } else if ('0'..='7').contains(&next) {
            let mut octal = String::from(next);
            let mut cur = i + 2;
            while cur < inner.len() && octal.len() < 3 && ('0'..='7').contains(&inner[cur]) {
                octal.push(inner[cur]);
                cur += 1;
            }
            if let Ok(value) = u8::from_str_radix(&octal, 8) {
                bytes.push(value); // like Swift, a value over 0o377 is dropped
            }
            i = cur;
        } else {
            bytes.push(b'\\');
            let mut buf = [0u8; 4];
            bytes.extend_from_slice(next.encode_utf8(&mut buf).as_bytes());
            i += 2;
        }
    }
    String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// Twin of `GitService.parseNumstat`: binary files (`-`) are skipped.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_numstat(raw: String) -> GitDiffStat {
    let mut stat = GitDiffStat::default();
    for line in non_empty_lines(&raw) {
        let fields: Vec<&str> = line.split('\t').filter(|f| !f.is_empty()).collect();
        if fields.len() < 2 {
            continue;
        }
        let (Some(added), Some(deleted)) = (swift_int(fields[0]), swift_int(fields[1])) else { continue };
        stat.files += 1;
        stat.additions += added;
        stat.deletions += deleted;
    }
    stat
}

/// Twin of `GitService.parseBranches` (`for-each-ref` with tab-separated fields).
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_branches(output: String) -> Vec<GitBranch> {
    let mut branches = vec![];
    for line in non_empty_lines(&output) {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 4 || parts[0].ends_with("/HEAD") {
            continue;
        }
        branches.push(GitBranch {
            name: parts[0].to_string(),
            is_current: parts[1] == "*",
            is_remote: parts[3].starts_with("refs/remotes/"),
            tip_sha: parts[2].to_string(),
            last_commit_date: parts.get(4).and_then(|s| swift_double(s)),
        });
    }
    branches
}

// MARK: - Log

const LOG_FIELD_COUNT: usize = 12;

/// Twin of `GitService.parseLog`, for output in `GitService.logFormat`
/// (records split by U+001E, fields by U+001F, trailing `--numstat` lines).
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_log(raw: String) -> Vec<GitCommit> {
    raw.split('\u{1e}').filter(|r| !r.is_empty()).filter_map(parse_log_record).collect()
}

fn parse_log_record(record: &str) -> Option<GitCommit> {
    let fields: Vec<&str> = record.splitn(LOG_FIELD_COUNT, '\u{1f}').collect();
    if fields.len() != LOG_FIELD_COUNT || fields[0].is_empty() {
        return None;
    }
    let author_date = swift_double(fields[5])?;
    let committer_date = swift_double(fields[8])?;
    let (body, stat, changed_file_count) = split_body_and_numstat(fields[11]);
    Some(GitCommit {
        sha: fields[0].into(),
        short_sha: fields[1].into(),
        parents: fields[2].split(' ').filter(|p| !p.is_empty()).map(String::from).collect(),
        author_name: fields[3].into(),
        author_email: fields[4].into(),
        author_date,
        committer_name: fields[6].into(),
        committer_email: fields[7].into(),
        committer_date,
        refs: parse_refs(fields[9].into()),
        subject: fields[10].into(),
        trailers: parse_trailers(body.clone()),
        body,
        stat,
        changed_file_count,
    })
}

fn split_body_and_numstat(tail: &str) -> (String, GitDiffStat, i64) {
    let mut lines: Vec<&str> = tail.split('\n').collect();
    while lines.last() == Some(&"") {
        lines.pop();
    }
    let mut numstat: Vec<&str> = vec![];
    while let Some(last) = lines.last().copied() {
        if !is_numstat_line(last) {
            break;
        }
        numstat.push(last);
        lines.pop();
    }
    while lines.last() == Some(&"") {
        lines.pop();
    }
    let count = numstat.len() as i64;
    (lines.join("\n"), parse_numstat(numstat.join("\n")), count)
}

fn is_numstat_line(line: &str) -> bool {
    let fields: Vec<&str> = line.split('\t').collect();
    let count_parses = |f: &str| swift_int(f).is_some() || f == "-";
    fields.len() >= 3 && !fields[2].is_empty() && count_parses(fields[0]) && count_parses(fields[1])
}

/// Twin of `GitService.parseTrailers`: the trailing `Key: value` block, keys lowercased.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_trailers(body: String) -> HashMap<String, String> {
    let mut trailers = HashMap::new();
    for raw in body.split('\n').rev() {
        let line = trim_ws(raw);
        if line.is_empty() {
            if trailers.is_empty() {
                continue;
            }
            break;
        }
        let Some(colon) = line.find(':') else { break };
        let key = &line[..colon];
        let is_key = key.chars().next().is_some_and(char::is_alphabetic)
            && key.chars().all(|c| c.is_alphabetic() || c.is_numeric() || c == '-');
        if !is_key {
            break;
        }
        trailers.insert(key.to_lowercase(), trim_ws(&line[colon + 1..]).to_string());
    }
    trailers
}

/// Twin of `GitService.parseRefs` for `%D` decorations.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_refs(raw: String) -> Vec<GitCommitRef> {
    use GitCommitRefKind::*;
    let mut refs = vec![];
    for piece in raw.split(',') {
        let mut token = trim_ws(piece);
        if token.is_empty() {
            continue;
        }
        if let Some(i) = token.find(" -> ") {
            refs.push(GitCommitRef { name: "HEAD".into(), kind: Head });
            token = &token[i + " -> ".len()..];
        }
        let is_tag = token.starts_with("tag: ");
        if is_tag {
            token = &token["tag: ".len()..];
        }
        let reference = |name: &str, kind| GitCommitRef { name: name.into(), kind };
        if let Some(name) = token.strip_prefix("refs/tags/") {
            refs.push(reference(name, Tag));
        } else if let Some(name) = token.strip_prefix("refs/heads/") {
            refs.push(reference(name, LocalBranch));
        } else if let Some(name) = token.strip_prefix("refs/remotes/") {
            refs.push(reference(name, RemoteBranch));
        } else if token == "HEAD" {
            refs.push(reference("HEAD", Head));
        } else if !token.is_empty() {
            refs.push(reference(token, if is_tag { Tag } else { LocalBranch }));
        }
    }
    refs
}

/// Twin of `GitService.parseNameStatus` (`--name-status` output).
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_name_status(raw: String) -> Vec<GitCommitFileChange> {
    use GitFileChangeKind::*;
    non_empty_lines(&raw)
        .into_iter()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split('\t').filter(|f| !f.is_empty()).collect();
            if fields.len() < 2 {
                return None;
            }
            let change = |kind| Some(GitCommitFileChange { path: unquote_path(fields[1].into()), previous_path: None, kind });
            match fields[0].chars().next()? {
                'A' => change(Added),
                'D' => change(Deleted),
                'M' => change(Modified),
                'T' => change(TypeChanged),
                'U' => change(Unmerged),
                marker @ ('R' | 'C') if fields.len() >= 3 => Some(GitCommitFileChange {
                    path: unquote_path(fields[2].into()),
                    previous_path: Some(unquote_path(fields[1].into())),
                    kind: if marker == 'R' { Renamed } else { Copied },
                }),
                _ => None,
            }
        })
        .collect()
}

// MARK: - Review diff

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum DiffLineKind {
    Context,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_number: Option<i64>,
    pub new_number: Option<i64>,
    pub text: String,
    pub lacks_trailing_newline: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ReviewHunk {
    pub header: String,
    pub old_start: i64,
    pub old_count: i64,
    pub new_start: i64,
    pub new_count: i64,
    pub section: String,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct DiffRow {
    pub left: Option<DiffLine>,
    pub right: Option<DiffLine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct HunkHeader {
    pub old_start: i64,
    pub old_count: i64,
    pub new_start: i64,
    pub new_count: i64,
    pub section: String,
}

/// Twin of `ReviewDiff.parseHunkHeader`: `@@ -a,b +c,d @@ section`.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn parse_hunk_header(header: String) -> Option<HunkHeader> {
    let after_opening = header.strip_prefix("@@")?;
    let closing = after_opening.find("@@")?;
    let ranges: Vec<&str> = after_opening[..closing].split(' ').filter(|r| !r.is_empty()).collect();
    if ranges.len() < 2 || !ranges[0].starts_with('-') || !ranges[1].starts_with('+') {
        return None;
    }
    let (old_start, old_count) = parse_range(ranges[0])?;
    let (new_start, new_count) = parse_range(ranges[1])?;
    Some(HunkHeader { old_start, old_count, new_start, new_count, section: trim_ws(&after_opening[closing + 2..]).into() })
}

fn parse_range(field: &str) -> Option<(i64, i64)> {
    let numbers: Vec<&str> = field[1..].split(',').filter(|n| !n.is_empty()).collect();
    let start = swift_int(numbers.first()?)?;
    let count = if numbers.len() > 1 { swift_int(numbers[1]).unwrap_or(1) } else { 1 };
    Some((start, count))
}

/// Twin of `ReviewDiff.review(_:)`: numbers one hunk's raw lines.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn review_hunk(hunk: FileDiffHunk) -> ReviewHunk {
    let parsed = parse_hunk_header(hunk.header.clone());
    let mut old_number = parsed.as_ref().map_or(1, |p| p.old_start);
    let mut new_number = parsed.as_ref().map_or(1, |p| p.new_start);
    let mut lines: Vec<DiffLine> = vec![];
    for raw in &hunk.lines {
        if raw.starts_with('\\') {
            if let Some(last) = lines.last_mut() {
                last.lacks_trailing_newline = true;
            }
            continue;
        }
        let mut chars = raw.chars();
        let marker = chars.next();
        let text = chars.as_str().to_string();
        let line = |kind, old_number, new_number, text| DiffLine { kind, old_number, new_number, text, lacks_trailing_newline: false };
        match marker {
            Some('+') => {
                lines.push(line(DiffLineKind::Added, None, Some(new_number), text));
                new_number += 1;
            }
            Some('-') => {
                lines.push(line(DiffLineKind::Removed, Some(old_number), None, text));
                old_number += 1;
            }
            _ => {
                lines.push(line(DiffLineKind::Context, Some(old_number), Some(new_number), text));
                old_number += 1;
                new_number += 1;
            }
        }
    }
    ReviewHunk {
        header: hunk.header,
        old_start: parsed.as_ref().map_or(1, |p| p.old_start),
        old_count: parsed.as_ref().map_or(0, |p| p.old_count),
        new_start: parsed.as_ref().map_or(1, |p| p.new_start),
        new_count: parsed.as_ref().map_or(lines.len() as i64, |p| p.new_count),
        section: parsed.map(|p| p.section).unwrap_or_default(),
        lines,
    }
}

/// Twin of `ReviewDiff.sideBySideRows(for:)`: the nth removal of a change run
/// sits opposite its nth addition.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn side_by_side_rows(hunk: ReviewHunk) -> Vec<DiffRow> {
    let mut rows = vec![];
    let mut removed: Vec<DiffLine> = vec![];
    let mut added: Vec<DiffLine> = vec![];
    let flush = |rows: &mut Vec<DiffRow>, removed: &mut Vec<DiffLine>, added: &mut Vec<DiffLine>| {
        let n = removed.len().max(added.len());
        let (mut r, mut a) = (removed.drain(..), added.drain(..));
        for _ in 0..n {
            rows.push(DiffRow { left: r.next(), right: a.next() });
        }
    };
    for line in hunk.lines {
        match line.kind {
            DiffLineKind::Removed => removed.push(line),
            DiffLineKind::Added => added.push(line),
            DiffLineKind::Context => {
                flush(&mut rows, &mut removed, &mut added);
                rows.push(DiffRow { left: Some(line.clone()), right: Some(line) });
            }
        }
    }
    flush(&mut rows, &mut removed, &mut added);
    rows
}

/// Twin of `ReviewDiff.fingerprint`. Persisted with "viewed" marks, so the
/// bytes hashed must match the Swift original exactly.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn diff_fingerprint(hunks: Vec<FileDiffHunk>, fallback_content: Option<Vec<u8>>, file_mode: Option<i64>) -> String {
    let mut hasher = Sha256::new();
    for hunk in &hunks {
        hasher.update(hunk.header.as_bytes());
        hasher.update([0]);
        for line in &hunk.lines {
            hasher.update(line.as_bytes());
            hasher.update([0]);
        }
    }
    if let Some(content) = fallback_content {
        hasher.update(b"file-content");
        hasher.update([0]);
        hasher.update(&content);
    }
    if let Some(mode) = file_mode {
        hasher.update(format!("file-mode:{mode}").as_bytes());
    }
    hasher.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

// MARK: - Graph

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum GraphSegmentKind {
    PassThrough,
    Incoming,
    Outgoing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct GraphSegment {
    pub from_lane: i64,
    pub to_lane: i64,
    pub color_index: i64,
    pub kind: GraphSegmentKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct GraphNode {
    pub sha: String,
    pub parents: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct GraphRow {
    pub sha: String,
    pub lane: i64,
    pub color_index: i64,
    pub segments: Vec<GraphSegment>,
    pub lane_count: i64,
}

const GRAPH_COLOR_COUNT: i64 = 8;

/// Twin of `GitGraphLayout.rows(for:)`; see its comments for the lane rules.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn graph_rows(commits: Vec<GraphNode>) -> Vec<GraphRow> {
    #[derive(Clone)]
    struct Lane {
        expected: String,
        color: i64,
    }
    let mut lanes: Vec<Option<Lane>> = vec![];
    let mut color_cursor: i64 = 0;
    let mut rows = Vec::with_capacity(commits.len());

    fn allocate_lane(lanes: &mut Vec<Option<Lane>>, right_of: i64) -> usize {
        if let Some(i) = (0..lanes.len()).find(|&i| i as i64 > right_of && lanes[i].is_none()) {
            return i;
        }
        if let Some(i) = lanes.iter().position(Option::is_none) {
            return i;
        }
        lanes.push(None);
        lanes.len() - 1
    }
    fn allocate_color(lanes: &[Option<Lane>], cursor: &mut i64) -> i64 {
        for offset in 0..GRAPH_COLOR_COUNT {
            let candidate = (*cursor + offset) % GRAPH_COLOR_COUNT;
            if !lanes.iter().flatten().any(|l| l.color == candidate) {
                *cursor = (candidate + 1) % GRAPH_COLOR_COUNT;
                return candidate;
            }
        }
        let candidate = *cursor % GRAPH_COLOR_COUNT;
        *cursor = (candidate + 1) % GRAPH_COLOR_COUNT;
        candidate
    }
    let waiting = |lanes: &[Option<Lane>], sha: &str| lanes.iter().position(|l| l.as_ref().is_some_and(|l| l.expected == sha));
    let seg = |from: usize, to: usize, color: i64, kind| GraphSegment { from_lane: from as i64, to_lane: to as i64, color_index: color, kind };

    for commit in commits {
        let mut segments = vec![];
        let (lane, color) = match waiting(&lanes, &commit.sha) {
            Some(existing) => {
                let color = lanes[existing].as_ref().unwrap().color;
                segments.push(seg(existing, existing, color, GraphSegmentKind::Incoming));
                (existing, color)
            }
            None => {
                let lane = allocate_lane(&mut lanes, -1);
                (lane, allocate_color(&lanes, &mut color_cursor))
            }
        };
        for i in 0..lanes.len() {
            if i != lane && lanes[i].as_ref().is_some_and(|l| l.expected == commit.sha) {
                segments.push(seg(i, lane, lanes[i].as_ref().unwrap().color, GraphSegmentKind::Incoming));
                lanes[i] = None;
            }
        }
        lanes[lane] = None;
        for (i, occupant) in lanes.iter().enumerate() {
            if let (true, Some(occupant)) = (i != lane, occupant) {
                segments.push(seg(i, i, occupant.color, GraphSegmentKind::PassThrough));
            }
        }
        for (offset, parent) in commit.parents.iter().enumerate() {
            if let Some(existing) = waiting(&lanes, parent) {
                segments.push(seg(lane, existing, lanes[existing].as_ref().unwrap().color, GraphSegmentKind::Outgoing));
            } else if offset == 0 {
                lanes[lane] = Some(Lane { expected: parent.clone(), color });
                segments.push(seg(lane, lane, color, GraphSegmentKind::Outgoing));
            } else {
                let branch_lane = allocate_lane(&mut lanes, lane as i64);
                let branch_color = allocate_color(&lanes, &mut color_cursor);
                lanes[branch_lane] = Some(Lane { expected: parent.clone(), color: branch_color });
                segments.push(seg(lane, branch_lane, branch_color, GraphSegmentKind::Outgoing));
            }
        }
        while matches!(lanes.last(), Some(None)) {
            lanes.pop();
        }
        let widest = segments
            .iter()
            .fold((lane as i64).max(lanes.len() as i64 - 1), |w, s| w.max(s.from_lane).max(s.to_lane));
        rows.push(GraphRow { sha: commit.sha, lane: lane as i64, color_index: color, segments, lane_count: (widest + 1).max(1) });
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unified_diff_with_quoted_paths() {
        let raw = "diff --git a/x.txt b/x.txt\nindex 1..2 100644\n--- a/x.txt\n+++ b/x.txt\n@@ -1,2 +1,2 @@ fn main\n-a\n+b\n c\n\\ No newline at end of file\ndiff --git \"a/sp ace\" \"b/sp ace\"\n--- \"a/sp ace\"\n+++ \"b/sp\\303\\244ce\"\n@@ -0,0 +1 @@\n+x\n";
        let diffs = parse_unified_diff(raw.into());
        assert_eq!(diffs.len(), 2);
        assert_eq!(diffs[0].path, "x.txt");
        assert_eq!(diffs[1].path, "späce");
        let review = review_hunk(diffs[0].hunks[0].clone());
        assert_eq!((review.old_start, review.new_count, review.section.as_str()), (1, 2, "fn main"));
        assert!(review.lines[2].lacks_trailing_newline);
        assert_eq!(side_by_side_rows(review).len(), 2);
    }

    #[test]
    fn log_record() {
        let raw = "\u{1e}abc\u{1f}ab\u{1f}p1 p2\u{1f}A\u{1f}a@x\u{1f}100\u{1f}C\u{1f}c@x\u{1f}200\u{1f}HEAD -> refs/heads/main, tag: refs/tags/v1\u{1f}Subject\u{1f}Body\n\nCo-Authored-By: Someone\n\n3\t1\tfile.rs\n-\t-\tbin.png\n";
        let commits = parse_log(raw.into());
        assert_eq!(commits.len(), 1);
        let c = &commits[0];
        assert_eq!(c.parents, vec!["p1", "p2"]);
        assert_eq!(c.refs.len(), 3);
        assert_eq!(c.body, "Body\n\nCo-Authored-By: Someone");
        assert_eq!(c.trailers.get("co-authored-by").map(String::as_str), Some("Someone"));
        assert_eq!((c.stat.files, c.stat.additions, c.changed_file_count), (1, 3, 2));
    }

    #[test]
    fn graph_merge() {
        let node = |sha: &str, parents: &[&str]| GraphNode { sha: sha.into(), parents: parents.iter().map(|p| p.to_string()).collect() };
        let rows = graph_rows(vec![node("m", &["a", "b"]), node("b", &["a"]), node("a", &[])]);
        assert_eq!(rows.iter().map(|r| r.lane).collect::<Vec<_>>(), vec![0, 1, 0]);
        assert_eq!(rows[0].lane_count, 2);
    }
}
