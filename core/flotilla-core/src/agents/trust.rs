//! Antigravity workspace trust configuration (`~/.gemini/antigravity-cli/settings.json`).

use std::fs::{self, OpenOptions};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Map, Value};

static IN_PROCESS_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Error))]
pub enum TrustError {
    TrustedWorkspacesIsNotAnArray,
    Io { message: String },
}

impl std::fmt::Display for TrustError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TrustError::TrustedWorkspacesIsNotAnArray => {
                write!(f, "trustedWorkspaces in settings.json is not an array of strings")
            }
            TrustError::Io { message } => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for TrustError {}

fn default_settings_directory() -> PathBuf {
    if let Ok(custom) = std::env::var("JETSKI_APP_DATA_DIR") {
        if !custom.is_empty() {
            return PathBuf::from(custom);
        }
    }
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home).join(".gemini/antigravity-cli")
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn antigravity_default_settings_path() -> String {
    default_settings_directory()
        .join("settings.json")
        .to_string_lossy()
        .into_owned()
}

fn lexically_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn trim_trailing_slash(s: &str) -> String {
    if s.len() > 1 && s.ends_with('/') {
        s.trim_end_matches('/').to_string()
    } else {
        s.to_string()
    }
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn antigravity_candidate_paths(workspace: String) -> Vec<String> {
    let raw = Path::new(&workspace);
    let standardized = lexically_normalize(raw).to_string_lossy().into_owned();
    let resolved = fs::canonicalize(raw)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| standardized.clone());

    let mut candidates = Vec::new();
    for path in [workspace, standardized, resolved] {
        let normalized = trim_trailing_slash(&path);
        if !normalized.is_empty() && !candidates.contains(&normalized) {
            candidates.push(normalized);
        }
    }
    candidates
}

#[cfg(unix)]
struct FileLockGuard {
    file: fs::File,
}

#[cfg(unix)]
impl FileLockGuard {
    fn acquire(lock_path: &Path) -> Option<Self> {
        use std::os::unix::io::AsRawFd;
        const F_ULOCK: i32 = 0;
        const F_LOCK: i32 = 1;
        unsafe extern "C" {
            fn lockf(fd: i32, cmd: i32, len: i64) -> i32;
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(lock_path)
            .ok()?;
        unsafe {
            let _ = lockf(file.as_raw_fd(), F_LOCK, 0);
        }
        let _ = F_ULOCK;
        Some(Self { file })
    }
}

#[cfg(unix)]
impl Drop for FileLockGuard {
    fn drop(&mut self) {
        use std::os::unix::io::AsRawFd;
        const F_ULOCK: i32 = 0;
        unsafe extern "C" {
            fn lockf(fd: i32, cmd: i32, len: i64) -> i32;
        }
        unsafe {
            let _ = lockf(self.file.as_raw_fd(), F_ULOCK, 0);
        }
    }
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn ensure_antigravity_workspace_trusted(
    workspace: String,
    settings_path: Option<String>,
) -> Result<bool, TrustError> {
    let target = settings_path
        .map(PathBuf::from)
        .unwrap_or_else(|| default_settings_directory().join("settings.json"));
    let Some(dir) = target.parent() else {
        return Ok(false);
    };

    let candidates = antigravity_candidate_paths(workspace);
    if candidates.is_empty() {
        return Ok(false);
    }

    let _guard = IN_PROCESS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = fs::create_dir_all(dir);
    #[cfg(unix)]
    let _file_lock = FileLockGuard::acquire(&dir.join(".flotilla-trust.lock"));

    let mut root: Map<String, Value> = if target.exists() {
        let bytes = fs::read(&target).map_err(|e| TrustError::Io { message: e.to_string() })?;
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(Value::Object(map)) => map,
            // Fail safe without overwriting if existing file isn't a JSON object.
            _ => return Ok(false),
        }
    } else {
        Map::new()
    };

    let mut trusted: Vec<String> = match root.get("trustedWorkspaces") {
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let Some(s) = item.as_str() else {
                    return Err(TrustError::TrustedWorkspacesIsNotAnArray);
                };
                out.push(s.to_string());
            }
            out
        }
        Some(_) => return Err(TrustError::TrustedWorkspacesIsNotAnArray),
        None => Vec::new(),
    };

    let mut modified = false;
    for candidate in candidates {
        if !trusted.contains(&candidate) {
            trusted.push(candidate);
            modified = true;
        }
    }

    if !modified {
        return Ok(false);
    }

    root.insert(
        "trustedWorkspaces".into(),
        Value::Array(trusted.into_iter().map(Value::String).collect()),
    );

    let serialized = serde_json::to_vec_pretty(&Value::Object(root))
        .map_err(|e| TrustError::Io { message: e.to_string() })?;
    let tmp = dir.join(format!(".settings.json.tmp.{}", std::process::id()));
    fs::write(&tmp, &serialized).map_err(|e| TrustError::Io { message: e.to_string() })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, &target).map_err(|e| TrustError::Io { message: e.to_string() })?;

    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flotilla-trust-{label}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn creates_settings_and_is_idempotent() {
        let root = temp_dir("idempotent");
        let ws = root.join("my-ws");
        fs::create_dir_all(&ws).unwrap();
        let settings = root.join("settings.json");

        assert!(ensure_antigravity_workspace_trusted(
            ws.to_string_lossy().into_owned(),
            Some(settings.to_string_lossy().into_owned())
        )
        .unwrap());
        assert!(!ensure_antigravity_workspace_trusted(
            ws.to_string_lossy().into_owned(),
            Some(settings.to_string_lossy().into_owned())
        )
        .unwrap());

        let parsed: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
        let arr = parsed["trustedWorkspaces"].as_array().unwrap();
        assert!(arr.iter().any(|v| v.as_str() == Some(&ws.to_string_lossy())));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn preserves_existing_and_rejects_malformed_trusted_workspaces() {
        let root = temp_dir("malformed");
        let settings = root.join("settings.json");
        fs::write(&settings, r#"{"model":"m","trustedWorkspaces":{"bad":1}}"#).unwrap();
        let before = fs::read(&settings).unwrap();

        let err = ensure_antigravity_workspace_trusted(
            "/tmp/ws".into(),
            Some(settings.to_string_lossy().into_owned()),
        );
        assert_eq!(err, Err(TrustError::TrustedWorkspacesIsNotAnArray));
        assert_eq!(fs::read(&settings).unwrap(), before);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn candidate_paths_strip_trailing_slashes() {
        let c = antigravity_candidate_paths("/path/to/project/".into());
        assert!(c.iter().all(|p| !p.ends_with('/')));
        assert!(c.contains(&"/path/to/project".to_string()));
    }
}
