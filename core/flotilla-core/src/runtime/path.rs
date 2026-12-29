//! Single PATH search and executable lookup for macOS and Linux.

use std::collections::HashSet;
use std::path::Path;

/// PATH suitable for GUI-launched processes as well as Terminal.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn augmented_path(path_environment: String) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    augmented_path_with_home(&path_environment, &home)
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn augmented_path_for_home(path_environment: String, home: String) -> String {
    augmented_path_with_home(&path_environment, &home)
}

pub fn augmented_path_with_home(path_environment: &str, home: &str) -> String {
    search_directories(path_environment, home, &[]).join(":")
}

pub fn search_directories(
    path_environment: &str,
    home: &str,
    additional: &[String],
) -> Vec<String> {
    let mut dirs: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for segment in additional.iter().map(String::as_str).chain(path_environment.split(':')) {
        if !segment.is_empty() && seen.insert(segment.to_string()) {
            dirs.push(segment.to_string());
        }
    }

    let mut conventional: Vec<String> = Vec::new();
    if !home.is_empty() {
        let base = home.trim_end_matches('/');
        conventional.push(format!("{base}/.local/bin"));
        conventional.push(format!("{base}/.cargo/bin"));
        conventional.push(format!("{base}/bin"));
        #[cfg(target_os = "linux")]
        conventional.push(format!("{base}/.npm-global/bin"));
        conventional.push(format!("{base}/.volta/bin"));
        conventional.extend(nvm_node_bins(base));
    }
    #[cfg(target_os = "macos")]
    conventional.extend(
        [
            "/opt/homebrew/bin",
            "/opt/homebrew/sbin",
            "/usr/local/bin",
            "/usr/local/sbin",
            "/usr/bin",
            "/bin",
            "/usr/sbin",
            "/sbin",
        ]
        .into_iter()
        .map(String::from),
    );
    #[cfg(not(target_os = "macos"))]
    conventional.extend(
        [
            "/home/linuxbrew/.linuxbrew/bin",
            "/home/linuxbrew/.linuxbrew/sbin",
            "/usr/local/bin",
            "/usr/local/sbin",
            "/usr/bin",
            "/bin",
            "/usr/sbin",
            "/sbin",
            "/snap/bin",
        ]
        .into_iter()
        .map(String::from),
    );

    for segment in conventional {
        if !segment.is_empty() && seen.insert(segment.clone()) {
            dirs.push(segment);
        }
    }
    dirs
}

/// nvm's Node `bin` dirs, newest version first: apps launched from a dock never source the
/// shell rc that puts them on PATH, so npm-installed agents (`codex`, …) would look missing.
fn nvm_node_bins(base: &str) -> Vec<String> {
    let root = format!("{base}/.nvm/versions/node");
    let mut versions: Vec<(Vec<u32>, String)> = std::fs::read_dir(&root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let version = name.strip_prefix('v')?.split('.').map(|part| part.parse().ok()).collect::<Option<_>>()?;
            Some((version, format!("{root}/{name}/bin")))
        })
        .collect();
    versions.sort_by(|a, b| b.0.cmp(&a.0));
    versions.into_iter().map(|(_, dir)| dir).collect()
}

pub fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub fn locate_executable_in(
    name: &str,
    path_environment: &str,
    home: &str,
    additional: &[String],
) -> Option<String> {
    if name.contains('/') {
        return is_executable_file(Path::new(name)).then(|| name.to_string());
    }
    for dir in search_directories(path_environment, home, additional) {
        let candidate = Path::new(&dir).join(name);
        if is_executable_file(&candidate) {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn locate_executable(
    name: String,
    path_environment: Option<String>,
    home_directory: Option<String>,
    additional_search_paths: Vec<String>,
) -> Option<String> {
    let path_env = path_environment.unwrap_or_else(|| std::env::var("PATH").unwrap_or_default());
    let home = home_directory.unwrap_or_else(|| std::env::var("HOME").unwrap_or_default());
    locate_executable_in(&name, &path_env, &home, &additional_search_paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use uuid::Uuid;

    #[test]
    fn locate_executable_finds_additional_and_user_local_and_rejects_non_exec() {
        let root = std::env::temp_dir().join(format!("flotilla-path-test-{}", Uuid::new_v4()));
        let home = root.join("home");
        let local_bin = home.join(".local/bin");
        let extra_bin = root.join("extra");
        fs::create_dir_all(&local_bin).unwrap();
        fs::create_dir_all(&extra_bin).unwrap();

        let tool_a = local_bin.join("tool-a");
        let tool_b = extra_bin.join("tool-b");
        let non_exec = extra_bin.join("non-exec");
        fs::write(&tool_a, "#!/bin/sh\n").unwrap();
        fs::write(&tool_b, "#!/bin/sh\n").unwrap();
        fs::write(&non_exec, "plain").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tool_a, fs::Permissions::from_mode(0o755)).unwrap();
            fs::set_permissions(&tool_b, fs::Permissions::from_mode(0o755)).unwrap();
            fs::set_permissions(&non_exec, fs::Permissions::from_mode(0o644)).unwrap();
        }

        let home_str = home.to_string_lossy().into_owned();
        let extra_str = extra_bin.to_string_lossy().into_owned();
        assert_eq!(
            locate_executable_in("tool-a", "", &home_str, &[]),
            Some(tool_a.to_string_lossy().into_owned())
        );
        assert_eq!(
            locate_executable_in("tool-b", "", &home_str, &[extra_str]),
            Some(tool_b.to_string_lossy().into_owned())
        );
        assert_eq!(
            locate_executable_in("non-exec", "", &home_str, &[extra_bin.to_string_lossy().into_owned()]),
            None
        );
        assert_eq!(
            locate_executable_in(tool_a.to_str().unwrap(), "", "", &[]),
            Some(tool_a.to_string_lossy().into_owned())
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn search_directories_include_nvm_node_bins_newest_first() {
        let home = std::env::temp_dir().join(format!("flotilla-nvm-test-{}", Uuid::new_v4()));
        for version in ["v9.11.2", "v24.14.0", "v20.1.0", "system"] {
            fs::create_dir_all(home.join(".nvm/versions/node").join(version).join("bin")).unwrap();
        }
        let home_str = home.to_string_lossy().into_owned();
        let nvm: Vec<String> =
            search_directories("", &home_str, &[]).into_iter().filter(|dir| dir.contains("/.nvm/")).collect();
        let root = format!("{home_str}/.nvm/versions/node");
        assert_eq!(nvm, [format!("{root}/v24.14.0/bin"), format!("{root}/v20.1.0/bin"), format!("{root}/v9.11.2/bin")]);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn augmented_path_preserves_order_and_deduplicates() {
        let out = augmented_path_with_home("/custom/a:/usr/bin:/custom/a", "/Users/alice");
        let parts: Vec<&str> = out.split(':').collect();
        assert_eq!(parts[0], "/custom/a");
        assert_eq!(parts[1], "/usr/bin");
        assert_eq!(parts.iter().filter(|&&p| p == "/custom/a").count(), 1);
        assert_eq!(parts.iter().filter(|&&p| p == "/usr/bin").count(), 1);
        assert!(parts.contains(&"/Users/alice/.local/bin"));
    }
}
