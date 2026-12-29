//! Reading and writing coding agents' native transcripts, so a session can
//! move between agents. Mirrors `TranscriptKit`: every agent reads into
//! [`CanonicalEntry`] and writes out of it.
//!
//! The formats are undocumented and change between upstream releases, so
//! readers skip what they do not recognise rather than failing. Helpers here
//! reproduce Foundation's behavior (JSON casts, ISO 8601, base64) where the
//! Swift codecs depend on it.

pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod cursor;
pub mod handoff;
pub mod opencode;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};

use crate::domain::AgentKind;
use crate::swift_compat::trim_ws_nl;

/// Mirrors `TranscriptKit.CanonicalEntry`, oldest first.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum CanonicalEntry {
    UserMessage {
        text: String,
        timestamp: SystemTime,
    },
    AssistantMessage {
        text: String,
        timestamp: SystemTime,
    },
    /// `input` is raw JSON bytes; nothing here needs to understand it.
    ToolUse {
        id: String,
        tool: String,
        input: Vec<u8>,
        timestamp: SystemTime,
    },
    ToolResult {
        tool_use_id: String,
        output: String,
        is_error: bool,
        timestamp: SystemTime,
    },
    Image {
        mime_type: String,
        base64: String,
        filename: Option<String>,
        timestamp: SystemTime,
    },
    HandoffMarker {
        from: AgentKind,
        to: AgentKind,
        reason: String,
        timestamp: SystemTime,
    },
    SystemNote {
        text: String,
        timestamp: SystemTime,
    },
}

impl CanonicalEntry {
    pub fn timestamp(&self) -> SystemTime {
        use CanonicalEntry::*;
        match self {
            UserMessage { timestamp, .. }
            | AssistantMessage { timestamp, .. }
            | ToolUse { timestamp, .. }
            | ToolResult { timestamp, .. }
            | Image { timestamp, .. }
            | HandoffMarker { timestamp, .. }
            | SystemNote { timestamp, .. } => *timestamp,
        }
    }

    pub fn is_conversational(&self) -> bool {
        !matches!(
            self,
            CanonicalEntry::HandoffMarker { .. } | CanonicalEntry::SystemNote { .. }
        )
    }
}

/// Mirrors `TranscriptKit.ResumeHandle`.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ResumeHandle {
    pub native_session_id: String,
    pub transcript_path: Option<String>,
}

/// What `discover_session` found.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct DiscoveredSession {
    pub session_id: String,
    pub path: String,
}

/// Mirrors `TranscriptCodecError`, plus the I/O failures Foundation threw.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Error))]
pub enum TranscriptError {
    Malformed { path: String, detail: String },
    InvalidSessionId { id: String },
    Io { path: String, detail: String },
}

impl std::fmt::Display for TranscriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TranscriptError::Malformed { path, detail } => {
                write!(f, "Could not read {}: {detail}", last_path_component(path))
            }
            TranscriptError::InvalidSessionId { id } => {
                write!(f, "{id} is not a valid session identifier for this agent.")
            }
            TranscriptError::Io { path, detail } => write!(f, "{path}: {detail}"),
        }
    }
}

impl std::error::Error for TranscriptError {}

pub type Result<T> = std::result::Result<T, TranscriptError>;

pub(crate) fn io_error(path: &Path, error: impl std::fmt::Display) -> TranscriptError {
    TranscriptError::Io {
        path: path.display().to_string(),
        detail: error.to_string(),
    }
}

/// An image shrunk for the wire.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct DownsampledImage {
    pub mime_type: String,
    pub base64: String,
}

/// Image shrinking, supplied by the platform (ImageIO on the Mac). The
/// codecs fall back to the original bytes, or skip the image, when it
/// returns `None` — as the Swift codecs do when ImageIO cannot decode one.
#[cfg_attr(feature = "ffi", uniffi::export(with_foreign))]
pub trait ImageDownsampler: Send + Sync {
    fn downsample_file(&self, path: String) -> Option<DownsampledImage>;
    fn downsample_data(&self, data: Vec<u8>) -> Option<DownsampledImage>;
}

/// No platform image support: inline images pass through unshrunk, images
/// referenced by path are skipped.
pub struct NoImages;

impl ImageDownsampler for NoImages {
    fn downsample_file(&self, _: String) -> Option<DownsampledImage> {
        None
    }
    fn downsample_data(&self, _: Vec<u8>) -> Option<DownsampledImage> {
        None
    }
}

pub(crate) type Images = Arc<dyn ImageDownsampler>;

// MARK: - Tool-call pairing

/// Mirrors `ToolCallPairing.missingResultText`.
pub const MISSING_RESULT_TEXT: &str =
    "[flotilla: tool result missing — session ended before the tool returned]";

/// Mirrors `ToolCallPairing.Outcome`.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct PairingOutcome {
    pub entries: Vec<CanonicalEntry>,
    pub synthesized_results: u32,
    pub dropped_orphan_results: u32,
}

/// Mirrors `ToolCallPairing.pair`: every call is followed by its result
/// (placeholders for missing ones), orphan results are dropped, and a run of
/// assistant text and calls keeps its order with the results behind it.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn pair_tool_calls(entries: Vec<CanonicalEntry>) -> PairingOutcome {
    use CanonicalEntry::*;
    let mut first_result: HashMap<&str, usize> = HashMap::new();
    let mut known_calls: HashSet<&str> = HashSet::new();
    for (i, entry) in entries.iter().enumerate() {
        match entry {
            ToolResult { tool_use_id, .. } => {
                first_result.entry(tool_use_id).or_insert(i);
            }
            ToolUse { id, .. } => {
                known_calls.insert(id);
            }
            _ => {}
        }
    }

    let mut output = Vec::with_capacity(entries.len());
    let mut consumed = vec![false; entries.len()];
    let (mut synthesized, mut dropped) = (0, 0);
    let mut i = 0;
    while i < entries.len() {
        if consumed[i] {
            i += 1;
            continue;
        }
        match &entries[i] {
            AssistantMessage { .. } | ToolUse { .. } => {
                let mut pending: Vec<(&str, SystemTime)> = vec![];
                while i < entries.len() {
                    match &entries[i] {
                        AssistantMessage { .. } => {}
                        ToolUse { id, timestamp, .. } => pending.push((id, *timestamp)),
                        _ => break,
                    }
                    output.push(entries[i].clone());
                    consumed[i] = true;
                    i += 1;
                }
                for (id, timestamp) in pending {
                    match first_result.get(id) {
                        Some(&r) if !consumed[r] => {
                            output.push(entries[r].clone());
                            consumed[r] = true;
                        }
                        _ => {
                            output.push(ToolResult {
                                tool_use_id: id.to_string(),
                                output: MISSING_RESULT_TEXT.to_string(),
                                is_error: true,
                                timestamp,
                            });
                            synthesized += 1;
                        }
                    }
                }
            }
            ToolResult { tool_use_id, .. } => {
                if !known_calls.contains(tool_use_id.as_str()) {
                    dropped += 1;
                    consumed[i] = true;
                }
                i += 1;
            }
            other => {
                output.push(other.clone());
                consumed[i] = true;
                i += 1;
            }
        }
    }
    PairingOutcome {
        entries: output,
        synthesized_results: synthesized,
        dropped_orphan_results: dropped,
    }
}

// MARK: - Shared codec behavior

/// The fold every text-only target (Cursor, Antigravity, OpenCode) applies:
/// tool calls and results become readable assistant text, images are dropped.
pub(crate) fn fold_tools_into_text(entries: Vec<CanonicalEntry>) -> Vec<CanonicalEntry> {
    use CanonicalEntry::*;
    entries
        .into_iter()
        .filter_map(|entry| match entry {
            ToolUse {
                tool,
                input,
                timestamp,
                ..
            } => {
                let arguments = String::from_utf8(input).unwrap_or_default();
                let suffix = if arguments.is_empty() {
                    String::new()
                } else {
                    format!(" {arguments}")
                };
                Some(AssistantMessage {
                    text: format!("[ran {tool}{suffix}]"),
                    timestamp,
                })
            }
            ToolResult {
                output,
                is_error,
                timestamp,
                ..
            } => Some(AssistantMessage {
                text: format!(
                    "[{}] {output}",
                    if is_error {
                        "tool failed"
                    } else {
                        "tool result"
                    }
                ),
                timestamp,
            }),
            Image { .. } => None,
            other => Some(other),
        })
        .collect()
}

/// The same screenshot often reaches a transcript twice; downsampling is
/// deterministic, so identical base64 is the dedup key. First one wins.
pub(crate) fn dedupe_images(entries: Vec<CanonicalEntry>) -> Vec<CanonicalEntry> {
    let mut seen = HashSet::new();
    entries
        .into_iter()
        .filter(|e| match e {
            CanonicalEntry::Image { base64, .. } => seen.insert(base64.clone()),
            _ => true,
        })
        .collect()
}

/// `String(contentsOf:encoding: .utf8)`.
pub(crate) fn read_string(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|e| io_error(path, e))
}

/// Atomic write, as `write(to:atomically: true)`.
pub(crate) fn write_atomically(path: &Path, bytes: &[u8]) -> Result<()> {
    let name = format!(
        ".{}.flotilla-tmp",
        last_path_component(&path.to_string_lossy())
    );
    let temp = path.with_file_name(name);
    fs::write(&temp, bytes)
        .and_then(|_| fs::rename(&temp, path))
        .map_err(|e| {
            let _ = fs::remove_file(&temp);
            io_error(path, e)
        })
}

/// `createDirectory(withIntermediateDirectories: true, attributes: 0o700)`;
/// like Foundation, only directories it creates get the mode.
pub(crate) fn create_private_dir(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path).map_err(|e| io_error(path, e))
}

/// `FileManager.removeItem`, ignoring failure.
pub(crate) fn remove_item(path: &Path) {
    if fs::remove_file(path).is_err() {
        let _ = fs::remove_dir_all(path);
    }
}

/// `contentsOfDirectory(options: .skipsHiddenFiles)`, empty on failure.
pub(crate) fn visible_children(dir: &Path) -> Vec<std::path::PathBuf> {
    let Ok(read) = fs::read_dir(dir) else {
        return vec![];
    };
    read.filter_map(|e| e.ok())
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect()
}

pub(crate) fn exists(path: &Path) -> bool {
    path.exists()
}

pub(crate) fn uuid_upper() -> String {
    uuid::Uuid::new_v4().to_string().to_uppercase()
}

/// `UUID(uuidString:) != nil`: 8-4-4-4-12 hex digits, any case.
pub(crate) fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

// MARK: - Paths (NSString semantics)

/// `NSString.lastPathComponent`.
pub(crate) fn last_path_component(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return if path.is_empty() {
            String::new()
        } else {
            "/".into()
        };
    }
    trimmed.rsplit('/').next().unwrap_or(trimmed).to_string()
}

/// `NSString.pathExtension`.
pub(crate) fn path_extension(path: &str) -> String {
    let name = last_path_component(path);
    match name.rfind('.') {
        Some(i) if i > 0 => name[i + 1..].to_string(),
        _ => String::new(),
    }
}

const IMAGE_EXTENSIONS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "tiff", "heic"];

pub(crate) fn is_image_path(path: &str) -> bool {
    IMAGE_EXTENSIONS.contains(&path_extension(path).to_lowercase().as_str())
}

/// `URL(string: "file://…")?.path`. `None` where `URL(string:)` is: on
/// characters a URL cannot contain unescaped.
// ponytail: covers the paths agents write; a full RFC 3986 parser if hosts or
// odd escapes ever show up.
pub(crate) fn file_url_path(raw: &str) -> Option<String> {
    let rest = raw.strip_prefix("file://")?;
    if rest.chars().any(|c| {
        c.is_whitespace() || matches!(c, '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '|' | '}')
    }) {
        return None;
    }
    let path = &rest[rest.find('/').unwrap_or(rest.len())..];
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let decoded = String::from_utf8(out).ok()?;
    Some(if decoded.len() > 1 {
        decoded.trim_end_matches('/').to_string()
    } else {
        decoded
    })
}

/// `URL(fileURLWithPath:).path` for a relative path: resolved against the
/// process's current directory.
pub(crate) fn absolute_path(path: &str) -> String {
    if path.starts_with('/') {
        return path.to_string();
    }
    let cwd = std::env::current_dir()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();
    join_path(&cwd, path)
}

pub(crate) fn join_path(base: &str, path: &str) -> String {
    let joined = format!("{}/{}", base.trim_end_matches('/'), path);
    if joined.len() > 1 {
        joined.trim_end_matches('/').to_string()
    } else {
        joined
    }
}

// MARK: - JSON (Foundation `as?` casts)

/// `JSONSerialization.jsonObject(with:) as? [String: Any]`.
pub(crate) fn decode_object(line: &str) -> Option<Map<String, Value>> {
    match serde_json::from_str(line) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

pub(crate) fn as_str(v: Option<&Value>) -> Option<&str> {
    v?.as_str()
}

/// `as? Bool`: NSNumber bridges exactly 0 and 1.
pub(crate) fn as_bool(v: Option<&Value>) -> Option<bool> {
    match v? {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => match n.as_f64()? {
            x if x == 0.0 => Some(false),
            x if x == 1.0 => Some(true),
            _ => None,
        },
        _ => None,
    }
}

/// `as? Double` / `as? NSNumber`: any number, and booleans as 0 or 1.
pub(crate) fn as_f64(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::Number(n) => n.as_f64(),
        _ => None,
    }
}

pub(crate) fn as_obj(v: Option<&Value>) -> Option<&Map<String, Value>> {
    v?.as_object()
}

/// `as? [[String: Any]]`: fails unless every element is an object.
pub(crate) fn as_obj_array(v: Option<&Value>) -> Option<Vec<&Map<String, Value>>> {
    v?.as_array()?.iter().map(Value::as_object).collect()
}

/// `as? [String]`: fails unless every element is a string.
pub(crate) fn as_str_array(v: Option<&Value>) -> Option<Vec<&str>> {
    v?.as_array()?.iter().map(Value::as_str).collect()
}

/// `JSONSerialization.data(withJSONObject:)` guarded by `isValidJSONObject`:
/// only arrays and objects encode, anything else becomes `{}`.
pub(crate) fn encode_container(v: Option<&Value>) -> Vec<u8> {
    match v {
        Some(value @ (Value::Object(_) | Value::Array(_))) => {
            serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec())
        }
        _ => b"{}".to_vec(),
    }
}

pub(crate) fn encode_line(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "{}".into())
}

/// `String(describing:)` of a decoded JSON value.
// ponytail: scalars match Foundation; arrays and objects print as JSON rather
// than NSArray/NSDictionary's plist style, which nobody should be reading.
pub(crate) fn swift_describe(v: &Value) -> String {
    match v {
        Value::Null => "<null>".into(),
        Value::Bool(b) => if *b { "1" } else { "0" }.into(),
        Value::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => i.to_string(),
            (_, Some(u), _) => u.to_string(),
            (_, _, Some(f)) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", f as i64),
            (_, _, Some(f)) => f.to_string(),
            _ => n.to_string(),
        },
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

// MARK: - Time

pub(crate) fn from_unix(seconds: f64) -> SystemTime {
    if seconds >= 0.0 {
        UNIX_EPOCH + Duration::from_secs_f64(seconds)
    } else {
        UNIX_EPOCH - Duration::from_secs_f64(-seconds)
    }
}

pub(crate) fn unix_seconds(t: SystemTime) -> f64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs_f64(),
        Err(e) => -e.duration().as_secs_f64(),
    }
}

/// `Date.distantPast`.
pub(crate) fn distant_past() -> SystemTime {
    from_unix(-62_135_769_600.0)
}

/// Days from 1970-01-01 to a proleptic Gregorian date.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub(crate) fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Seconds since 1970 for calendar fields, rolling over out-of-range days,
/// hours and seconds the way Foundation's lenient calendar does.
pub(crate) fn unix_from_fields(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64) -> i64 {
    let y = y + (mo - 1).div_euclid(12);
    let mo = (mo - 1).rem_euclid(12) + 1;
    days_from_civil(y, mo, 1) * 86_400 + (d - 1) * 86_400 + h * 3600 + mi * 60 + s
}

/// `Date.ISO8601FormatStyle().parse`, with or without fractional seconds:
/// `Y-M-DTh:m:s[.f](Z|±hh[:mm])`, uppercase `T` and `Z`, numeric fields of
/// any width, out-of-range days rolled over, anything after the zone ignored.
pub(crate) fn parse_iso8601(raw: &str) -> Option<SystemTime> {
    let b = raw.as_bytes();
    let mut i = 0;
    let number = |i: &mut usize| -> Option<i64> {
        let start = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        if *i == start {
            None
        } else {
            raw[start..*i].parse().ok()
        }
    };
    let expect = |i: &mut usize, c: u8| -> Option<()> { (b.get(*i) == Some(&c)).then(|| *i += 1) };
    let year = number(&mut i)?;
    expect(&mut i, b'-')?;
    let month = number(&mut i)?;
    expect(&mut i, b'-')?;
    let day = number(&mut i)?;
    expect(&mut i, b'T')?;
    let hour = number(&mut i)?;
    expect(&mut i, b':')?;
    let minute = number(&mut i)?;
    expect(&mut i, b':')?;
    let second = number(&mut i)?;
    if !(1..=12).contains(&month) || day < 1 || day > 31 || hour > 24 || minute > 59 || second > 60
    {
        return None;
    }
    let mut fraction = 0.0;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return None;
        }
        fraction = format!("0.{}", &raw[start..i]).parse().ok()?;
    }
    let offset = match b.get(i)? {
        b'Z' => 0,
        sign @ (b'+' | b'-') => {
            i += 1;
            let two = |i: &mut usize| -> Option<i64> {
                let s = raw.get(*i..*i + 2)?;
                if !s.bytes().all(|c| c.is_ascii_digit()) {
                    return None;
                }
                *i += 2;
                s.parse().ok()
            };
            let hours = two(&mut i)?;
            if b.get(i) == Some(&b':') {
                i += 1;
            }
            let minutes = two(&mut i).unwrap_or(0);
            let total = hours * 3600 + minutes * 60;
            if *sign == b'+' { total } else { -total }
        }
        _ => return None,
    };
    let whole = unix_from_fields(year, month, day, hour, minute, second) - offset;
    Some(from_unix(whole as f64 + fraction))
}

/// `parse_iso8601`, falling back to `now` for a missing or unreadable stamp
/// (a misplaced turn beats a lost one).
pub(crate) fn parse_timestamp(raw: Option<&str>, now: SystemTime) -> SystemTime {
    raw.and_then(parse_iso8601).unwrap_or(now)
}

/// `Date.ISO8601FormatStyle(includingFractionalSeconds: true)` output:
/// UTC, milliseconds truncated.
pub(crate) fn format_iso8601(t: SystemTime) -> String {
    let millis = (unix_seconds(t) * 1000.0).floor() as i64;
    let (secs, ms) = (millis.div_euclid(1000), millis.rem_euclid(1000));
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{ms:03}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// UTC calendar fields of a moment.
pub(crate) fn utc_fields(t: SystemTime) -> (i64, i64, i64, i64, i64, i64) {
    let secs = unix_seconds(t).floor() as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = civil_from_days(days);
    (y, m, d, rem / 3600, rem % 3600 / 60, rem % 60)
}

// MARK: - Base64 (Foundation `Data(base64Encoded:)`)

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn sextet(c: u8) -> Option<u32> {
    ALPHABET.iter().position(|&a| a == c).map(|p| p as u32)
}

/// `Data(base64Encoded:)`, rules probed from Foundation. Values run to the
/// first `=`; the padding the length needs must follow. Strict mode allows
/// nothing else but extra `=`. `ignore_unknown` skips non-alphabet
/// characters, ignores everything after the padding, and accepts input that
/// is only skippable characters when its length is a multiple of four.
pub fn base64_decode(s: &str, ignore_unknown: bool) -> Option<Vec<u8>> {
    let bytes = s.as_bytes();
    let mut values = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() && bytes[i] != b'=' {
        match sextet(bytes[i]) {
            Some(v) => values.push(v),
            None if ignore_unknown => {}
            None => return None,
        }
        i += 1;
    }
    if values.is_empty() {
        let valid = if ignore_unknown {
            !s.contains('=') && bytes.len() % 4 == 0
        } else {
            s.is_empty()
        };
        return valid.then(Vec::new);
    }
    if values.len() % 4 == 1 {
        return None;
    }
    let mut needed = (4 - values.len() % 4) % 4;
    let rest = &bytes[i..];
    if ignore_unknown {
        for &c in rest {
            if needed == 0 {
                break;
            }
            if c == b'=' {
                needed -= 1;
            } else if sextet(c).is_some() {
                return None;
            }
        }
        if needed > 0 {
            return None;
        }
    } else if rest.iter().any(|&c| c != b'=') || rest.len() < needed {
        return None;
    }
    let mut out = Vec::with_capacity(values.len() * 3 / 4);
    for chunk in values.chunks(4) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |acc, (k, v)| acc | v << (18 - 6 * k));
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

/// `Data.base64EncodedString()`.
pub(crate) fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |acc, (k, &b)| acc | u32::from(b) << (16 - 8 * k));
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// True when text is blank by `.whitespacesAndNewlines`.
pub(crate) fn is_blank(s: &str) -> bool {
    trim_ws_nl(s).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: f64) -> SystemTime {
        from_unix(s)
    }

    #[test]
    fn iso8601_matches_foundation() {
        // Expectations probed from Foundation (Date.ISO8601FormatStyle).
        // (Foundation is Julian before 1582; agents' stamps never are.)
        let cases: [(&str, Option<f64>); 11] = [
            ("2026-01-02T03:04:05.123Z", Some(1767323045.123)),
            ("2026-01-02T03:04:05Z", Some(1767323045.0)),
            ("2026-01-02T03:04:05+02:00", Some(1767315845.0)),
            ("2026-01-02T03:04:05.5-02", Some(1767330245.5)),
            ("2026-02-30T03:04:05Z", Some(1772420645.0)),
            ("2026-01-02T24:00:00Z", Some(1767398400.0)),
            ("2026-01-02T03:04:05Zjunk", Some(1767323045.0)),
            ("2026-1-2T3:4:5Z", Some(1767323045.0)),
            ("2026-01-02 03:04:05Z", None),
            ("2026-01-02T03:04:05", None),
            ("2026-13-02T03:04:05Z", None),
        ];
        for (raw, want) in cases {
            let got = parse_iso8601(raw).map(unix_seconds);
            match (got, want) {
                (Some(g), Some(w)) => assert!((g - w).abs() < 1e-6, "{raw}: {g} != {w}"),
                (g, w) => assert_eq!(g.is_some(), w.is_some(), "{raw}"),
            }
        }
        assert_eq!(
            format_iso8601(t(1767323045.1239)),
            "2026-01-02T03:04:05.123Z"
        );
        assert_eq!(format_iso8601(t(-1.5)), "1969-12-31T23:59:58.500Z");
    }

    #[test]
    fn base64_matches_foundation() {
        assert_eq!(base64_decode("aGk=", false), Some(b"hi".to_vec()));
        assert_eq!(base64_decode("aGk", false), None);
        assert_eq!(base64_decode("aGk==", false), Some(b"hi".to_vec()));
        assert_eq!(base64_decode("aGk=\n", false), None);
        assert_eq!(base64_decode("aGk=aGk=", false), None);
        assert_eq!(base64_decode("a Gk=\n", true), Some(b"hi".to_vec()));
        assert_eq!(base64_decode("aGk", true), None);
        assert_eq!(base64_decode(" ", true), None);
        assert_eq!(base64_decode("!!!!", true), Some(vec![]));
        assert_eq!(base64_decode("YQ=!=", true), Some(b"a".to_vec()));
        assert_eq!(base64_decode("YQ=x=", true), None);
        assert_eq!(base64_decode("aGk=x", true), Some(b"hi".to_vec()));
        assert_eq!(base64_decode("=", false), None);
        assert_eq!(base64_decode("aGk===", false), Some(b"hi".to_vec()));
        assert_eq!(base64_decode("", false), Some(vec![]));
        for n in 0..10 {
            let data: Vec<u8> = (0..n).map(|i| (i * 37) as u8).collect();
            assert_eq!(base64_decode(&base64_encode(&data), false), Some(data));
        }
    }

    #[test]
    fn pairing_synthesizes_and_drops() {
        use CanonicalEntry::*;
        let call = |id: &str| ToolUse {
            id: id.into(),
            tool: "x".into(),
            input: b"{}".to_vec(),
            timestamp: t(1.0),
        };
        let result = |id: &str| ToolResult {
            tool_use_id: id.into(),
            output: "ok".into(),
            is_error: false,
            timestamp: t(2.0),
        };
        let out = pair_tool_calls(vec![
            result("orphan"),
            call("a"),
            call("b"),
            result("b"),
            result("a"),
            result("a"),
        ]);
        assert_eq!(out.synthesized_results, 0);
        assert_eq!(out.dropped_orphan_results, 1);
        assert_eq!(
            out.entries,
            vec![call("a"), call("b"), result("a"), result("b")]
        );
        let out = pair_tool_calls(vec![call("c")]);
        assert_eq!(out.synthesized_results, 1);
        assert!(
            matches!(&out.entries[1], ToolResult { output, is_error: true, .. } if output == MISSING_RESULT_TEXT)
        );
    }

    #[test]
    fn nsstring_paths() {
        assert_eq!(last_path_component("/a/b.png/"), "b.png");
        assert_eq!(path_extension("/a/b.tar.PNG"), "PNG");
        assert_eq!(path_extension("/a/.png"), "");
        assert_eq!(
            file_url_path("file:///a/b%20c.png"),
            Some("/a/b c.png".into())
        );
        assert_eq!(file_url_path("file:///a/b c.png"), None);
    }
}

#[cfg(test)]
mod resume_tests;
