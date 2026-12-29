//! Which transcript images an agent produced, for the Home "Agent screenshots" widget.
//! Port of Mac `AgentScreenshotMonitor.agentImages` over `CanonicalEntry`, which carries no
//! native record ids, so images pair with tool calls and user messages by timestamp only.

use flotilla_core::{
    domain::AgentKind,
    store::CoreSessionRecord,
    transcript::{
        antigravity::AntigravityCodec, claude::ClaudeCodec, codex::CodexCodec,
        cursor::CursorCodec, CanonicalEntry, DownsampledImage, ImageDownsampler,
    },
};
use std::{
    collections::{HashMap, HashSet},
    io::{Cursor, Read},
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const IMAGE_EXTENSIONS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "tiff", "heic"];
const ASSET_OR_DOC_DIRS: [&str; 15] = [
    "logos", "assets", "icons", "images", "img", "static", "res", "resources", "drawables",
    "media", "fixtures", "docs", "documentation", "doc", "public",
];

/// One decoded screenshot, ready for the UI thread to hand to the image cache.
pub(crate) struct RawShot {
    pub session_id: String,
    pub agent: AgentKind,
    pub title: String,
    pub timestamp: i64,
    pub bytes: Vec<u8>,
}

/// Newest `limit` agent screenshots across sessions active in the last 24 hours
/// (Mac `HomeScreenshotFeed.lookback`). Blocking: run off the UI thread.
pub(crate) fn recent(sessions: &[CoreSessionRecord], home: &str, limit: usize) -> Vec<RawShot> {
    let cutoff = now_secs() - 24 * 3600;
    let mut shots = Vec::new();
    for session in sessions
        .iter()
        .filter(|session| session.last_active_at_unix_ms / 1000 >= cutoff)
    {
        shots.extend(for_session(session, home, limit));
    }
    shots.sort_by_key(|shot| std::cmp::Reverse(shot.timestamp));
    shots.truncate(limit);
    shots
}

pub(crate) fn for_session(session: &CoreSessionRecord, home: &str, limit: usize) -> Vec<RawShot> {
    let Some(entries) = read(session, home) else {
        return Vec::new();
    };
    let mut images = agent_images(&entries);
    images.sort_by_key(|(_, time)| std::cmp::Reverse(*time));
    let mut seen = HashSet::new();
    images.into_iter().filter_map(|(base64, timestamp)| {
        if !seen.insert(base64.clone()) {
            return None;
        }
        let bytes = flotilla_core::transcript::base64_decode(&base64, true)?;
        Some(RawShot {
            session_id: session.id.clone(),
            agent: session.agent,
            title: session.title.clone(),
            timestamp: secs(timestamp),
            bytes,
        })
    }).take(limit).collect()
}

pub(crate) fn read_image(path: &Path) -> Result<image::DynamicImage, String> {
    decode_image(image_bytes(path)?)
}

pub(crate) fn image_bytes(path: &Path) -> Result<Vec<u8>, String> {
    const MAX_BYTES: u64 = 32 * 1024 * 1024;
    let metadata = path.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.len() > MAX_BYTES {
        return Err("Choose an image file under 32 MB.".into());
    }
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Choose an image file under 32 MB.".into());
    }
    Ok(bytes)
}

pub(crate) fn decode_image(bytes: Vec<u8>) -> Result<image::DynamicImage, String> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().map_err(|error| error.to_string())
}

pub(crate) fn png(image: &image::DynamicImage) -> Result<Vec<u8>, image::ImageError> {
    let mut output = Cursor::new(Vec::new());
    image.write_to(&mut output, image::ImageFormat::Png)?;
    Ok(output.into_inner())
}

struct LocalImages;

impl ImageDownsampler for LocalImages {
    fn downsample_file(&self, path: String) -> Option<DownsampledImage> {
        use base64::Engine;
        let image = read_image(Path::new(&path)).ok()?;
        let image = if image.width().max(image.height()) > 1600 {
            image.thumbnail(1600, 1600)
        } else {
            image
        };
        Some(DownsampledImage {
            mime_type: "image/png".into(),
            base64: base64::engine::general_purpose::STANDARD.encode(png(&image).ok()?),
        })
    }

    fn downsample_data(&self, _: Vec<u8>) -> Option<DownsampledImage> {
        None
    }
}

fn read(session: &CoreSessionRecord, home: &str) -> Option<Vec<CanonicalEntry>> {
    let path = |discover: &dyn Fn(String, String) -> Option<String>| {
        session.native_transcript_path.clone().filter(|path| Path::new(path).is_file())
            .or_else(|| discover(session.agent_session_id.clone()?, session.working_directory.clone()))
    };
    match session.agent {
        AgentKind::ClaudeCode => {
            let codec = ClaudeCodec::new(home.into(), String::new(), "default".into(), None, Arc::new(LocalImages));
            codec.read_native(path(&|id, directory| codec.transcript_path(id, directory))?).ok()
        }
        AgentKind::CodexCli => {
            let codec = CodexCodec::new(home.into(), String::new(), String::new(), String::new(), None, Arc::new(LocalImages));
            codec.read_native(path(&|id, directory| codec.transcript_path(id, directory))?).ok()
        }
        AgentKind::CursorAgent => {
            let codec = CursorCodec::new(home.into(), None, Arc::new(LocalImages));
            codec.read_native(path(&|id, directory| codec.transcript_path(id, directory))?).ok()
        }
        AgentKind::Antigravity => {
            let brain = Path::new(home).join(".gemini/antigravity-cli/brain");
            let codec = AntigravityCodec::new(brain.to_string_lossy().into_owned(), None);
            codec.read_native(path(&|id, directory| codec.transcript_path(id, directory))?).ok()
        }
        AgentKind::OpenCode | AgentKind::Pi => None,
    }
}

fn now_secs() -> i64 {
    secs(SystemTime::now())
}

fn secs(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO).as_secs() as i64
}

/// `(base64, timestamp)` of every image the agent produced, oldest first.
pub(crate) fn agent_images(entries: &[CanonicalEntry]) -> Vec<(String, SystemTime)> {
    let mut user_timestamps = HashSet::new();
    let mut user_texts = Vec::new();
    let mut inputs: HashMap<&str, HashMap<String, String>> = HashMap::new();
    let mut names: HashMap<&str, &str> = HashMap::new();
    let mut use_by_time: HashMap<SystemTime, &str> = HashMap::new();
    let mut image_use: HashMap<usize, &str> = HashMap::new();

    for (index, entry) in entries.iter().enumerate() {
        match entry {
            CanonicalEntry::UserMessage { text, timestamp } => {
                user_timestamps.insert(*timestamp);
                user_texts.push(text.as_str());
            }
            CanonicalEntry::ToolUse { id, tool, input, timestamp } => {
                let fields = serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(input)
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|(key, value)| value.as_str().map(|value| (key, value.to_owned())))
                    .collect();
                inputs.insert(id, fields);
                names.insert(id, tool);
                use_by_time.insert(*timestamp, id);
            }
            CanonicalEntry::ToolResult { tool_use_id, timestamp, .. } => {
                use_by_time.insert(*timestamp, tool_use_id);
            }
            CanonicalEntry::Image { timestamp, .. } => {
                let paired = use_by_time.get(timestamp).copied();
                if let Some(id) = paired {
                    image_use.insert(index, id);
                }
            }
            _ => {}
        }
    }

    let home = std::env::var("HOME").unwrap_or_default();
    entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let CanonicalEntry::Image { base64, filename, timestamp, .. } = entry else {
                return None;
            };
            if user_timestamps.contains(timestamp) {
                return None;
            }
            let use_id = image_use.get(&index).copied();
            let tool = use_id.and_then(|id| names.get(id).copied());
            let mut paths = Vec::new();
            if let Some(input) = use_id.and_then(|id| inputs.get(id)) {
                for key in ["file_path", "path", "filePath", "url"] {
                    if let Some(value) = input.get(key) {
                        paths.push(value.clone());
                    }
                }
                paths.extend(input.values().filter(|value| is_image_path(value)).cloned());
            }
            let filename = filename.as_deref();
            let user_provided = paths
                .iter()
                .any(|path| referenced_by_user(Some(path), filename, &user_texts, &home))
                || (filename.is_some() && referenced_by_user(None, filename, &user_texts, &home));
            (!user_provided && likely_agent_screenshot(tool, &paths, filename, &home))
                .then(|| (base64.clone(), *timestamp))
        })
        .collect()
}

fn extension(path: &str) -> String {
    Path::new(path)
        .extension()
        .map(|ext| ext.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn is_image_path(path: &str) -> bool {
    IMAGE_EXTENSIONS.contains(&extension(path).as_str())
}

fn clean(raw: &str) -> String {
    let path = raw.trim().trim_matches(|c| matches!(c, '"' | '\'' | '`'));
    path.strip_prefix("file://").unwrap_or(path).to_owned()
}

fn referenced_by_user(tool_path: Option<&str>, filename: Option<&str>, user_texts: &[&str], home: &str) -> bool {
    if user_texts.is_empty() {
        return false;
    }
    let mut candidates = Vec::new();
    if let Some(path) = tool_path.map(clean).filter(|path| !path.is_empty()) {
        if !home.is_empty() && path.starts_with(home) {
            candidates.push(format!("~{}", &path[home.len()..]));
        }
        let base = Path::new(&path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        candidates.push(path);
        if is_image_path(&base) {
            candidates.push(base);
        }
    }
    if let Some(name) = filename.map(clean) {
        if is_image_path(&name) && !candidates.contains(&name) {
            candidates.push(name);
        }
    }
    user_texts.iter().any(|text| {
        let unescaped = text.replace("\\ ", " ");
        candidates.iter().any(|candidate| {
            if candidate.contains('/') || candidate.starts_with('~') {
                let needle = candidate.to_lowercase();
                text.to_lowercase().contains(&needle) || unescaped.to_lowercase().contains(&needle)
            } else {
                contains_filename(candidate, text) || contains_filename(candidate, &unescaped)
            }
        })
    })
}

/// A case-insensitive match bounded by whitespace or punctuation, like Mac `containsFilename`.
fn contains_filename(name: &str, text: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    let (name, text) = (name.to_lowercase(), text.to_lowercase());
    let mut from = 0;
    while let Some(offset) = text[from..].find(&name) {
        let start = from + offset;
        let end = start + name.len();
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        let prefix_ok = before.is_none_or(|c| c.is_whitespace() || "\"'`([{</\\:;,=".contains(c));
        let suffix_ok = after.is_none_or(|c| c.is_whitespace() || "\"'`)]}>:;,!?".contains(c));
        if prefix_ok && suffix_ok {
            return true;
        }
        from = end;
    }
    false
}

fn screenshot_tool(tool: &str) -> bool {
    let lower = tool.to_lowercase();
    ["screenshot", "screencap", "capture_screen", "screen_capture"]
        .iter()
        .any(|word| lower.contains(word))
}

fn likely_agent_screenshot(tool: Option<&str>, paths: &[String], filename: Option<&str>, home: &str) -> bool {
    if tool.is_some_and(|tool| tool.eq_ignore_ascii_case("SendUserFile") || screenshot_tool(tool)) {
        return true;
    }
    if paths.is_empty() && filename.is_none() {
        return true;
    }
    paths
        .iter()
        .map(String::as_str)
        .chain(filename.filter(|name| !paths.iter().any(|path| path == name)))
        .any(|path| screenshot_path(path, home))
}

fn screenshot_path(raw: &str, home: &str) -> bool {
    let path = clean(raw).replace("\\ ", " ");
    if path.is_empty() {
        return false;
    }
    let lower = path.to_lowercase();
    if lower.starts_with("/tmp/")
        || lower.starts_with("/private/tmp/")
        || lower.starts_with("/var/folders/")
        || ["/scratch/", ".scratch", "/tmp/", "/temp/"].iter().any(|part| lower.contains(part))
    {
        return true;
    }
    let temp = std::env::temp_dir().to_string_lossy().to_lowercase();
    if !temp.is_empty() && lower.starts_with(&temp) {
        return true;
    }
    let home = home.to_lowercase();
    if !home.is_empty()
        && ["desktop", "downloads", "pictures"]
            .iter()
            .any(|folder| lower.starts_with(&format!("{home}/{folder}/")))
    {
        return true;
    }
    let components: Vec<String> = Path::new(&lower)
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    let has = |name: &str| components.iter().any(|part| part == name);
    if has("docs") || has("documentation") || has("doc") || has("logos") || has("icons") {
        return false;
    }
    if components.iter().any(|name| {
        name.contains("screenshot")
            || name.contains("screencap")
            || name == "captures"
            || name.ends_with("shots")
            || name.ends_with("captures")
    }) {
        return true;
    }
    let stem = Path::new(&lower)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    if ASSET_OR_DOC_DIRS.iter().any(|dir| has(dir)) {
        return ["screenshot", "screencap", "snapshot"].iter().any(|word| stem.contains(word));
    }
    screenshot_name(&stem)
}

fn screenshot_name(name: &str) -> bool {
    ["screenshot", "screen-shot", "screen_shot", "screencap", "screen_cap", "snapshot"]
        .iter()
        .any(|word| name.contains(word))
        || ["screen", "preview", "capture"].iter().any(|word| {
            name == *word || name.starts_with(&format!("{word}-")) || name.starts_with(&format!("{word}_"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    fn image(seconds: u64, filename: Option<&str>) -> CanonicalEntry {
        CanonicalEntry::Image {
            mime_type: "image/png".into(),
            base64: format!("img{seconds}"),
            filename: filename.map(Into::into),
            timestamp: at(seconds),
        }
    }

    fn tool(id: &str, name: &str, input: &str, seconds: u64) -> [CanonicalEntry; 2] {
        [
            CanonicalEntry::ToolUse { id: id.into(), tool: name.into(), input: input.as_bytes().to_vec(), timestamp: at(seconds) },
            CanonicalEntry::ToolResult { tool_use_id: id.into(), output: String::new(), is_error: false, timestamp: at(seconds + 1) },
        ]
    }

    #[test]
    fn keeps_agent_captures_and_drops_user_images() {
        let mut entries = vec![
            CanonicalEntry::UserMessage { text: "look at mock.png".into(), timestamp: at(1) },
            image(1, None), // pasted with the user message
        ];
        entries.extend(tool("a", "mcp__browser__take_screenshot", "{}", 10));
        entries.push(image(11, None));
        entries.extend(tool("b", "Read", r#"{"file_path":"/repo/assets/logo.png"}"#, 20));
        entries.push(image(21, None)); // repository asset
        entries.extend(tool("c", "Read", r#"{"file_path":"/repo/mock.png"}"#, 30));
        entries.push(image(31, None)); // the user named it
        let kept: Vec<_> = agent_images(&entries).into_iter().map(|(data, _)| data).collect();
        assert_eq!(kept, ["img11"]);
    }

    #[test]
    fn decodes_the_file_in_a_claude_delivery() {
        let path = std::env::temp_dir().join(format!("rune-delivery-{}.png", uuid::Uuid::new_v4()));
        let pixels = image::RgbaImage::from_pixel(2, 1, image::Rgba([17, 83, 91, 255]));
        pixels.save(&path).unwrap();
        let codec = ClaudeCodec::new(String::new(), String::new(), "default".into(), None, Arc::new(LocalImages));
        let entries = codec.read_records(vec![serde_json::json!({
            "type": "assistant", "timestamp": "2026-01-01T00:00:00Z",
            "message": { "content": [{ "type": "tool_use", "id": "delivery",
                "name": "SendUserFile", "input": { "files": [path] } }] }
        }).to_string()]);
        std::fs::remove_file(path).unwrap();
        let shots = agent_images(&entries);
        assert_eq!(shots.len(), 1);
        let bytes = flotilla_core::transcript::base64_decode(&shots[0].0, true).unwrap();
        assert_eq!(image::load_from_memory(&bytes).unwrap().to_rgba8(), pixels);
    }

    #[test]
    fn screenshot_paths() {
        assert!(screenshot_path("/tmp/x.png", "/home/me"));
        assert!(screenshot_path("/home/me/Desktop/shot.png", "/home/me"));
        assert!(screenshot_path("/repo/qa-shots/home.png", "/home/me"));
        assert!(!screenshot_path("/repo/docs/screenshot.png", "/home/me"));
        assert!(screenshot_path("/repo/assets/screenshot-1.png", "/home/me"));
        assert!(!screenshot_path("/repo/assets/hero.png", "/home/me"));
        assert!(screenshot_path("/repo/preview-home.png", "/home/me"));
        assert!(contains_filename("mock.png", "see (mock.png)"));
        assert!(!contains_filename("mock.png", "amock.png"));
    }
}
