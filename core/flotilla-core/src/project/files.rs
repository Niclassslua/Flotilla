use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};

const MAX_TEXT_BYTES: u64 = 512 * 1024;

#[derive(Debug)]
pub struct FileEntry {
    pub path: PathBuf,
    pub directory: bool,
    pub(crate) regular: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum FileContent {
    Text(String),
    Binary,
    TooLarge,
}

fn scoped_path(root: &Path, relative: &Path) -> io::Result<PathBuf> {
    let invalid = || io::Error::other("This path is outside the editable workspace.");
    let root = root.canonicalize()?;
    let mut path = root.clone();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(invalid());
        };
        if name == ".git" || name.to_string_lossy().starts_with(".flotilla-save-") {
            return Err(invalid());
        }
        path.push(name);
        if path.symlink_metadata()?.is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Symbolic links cannot be opened in the editor.",
            ));
        }
    }
    let path = path.canonicalize()?;
    if !path.starts_with(&root) {
        return Err(invalid());
    }
    Ok(path)
}

fn checked_name(name: &str) -> io::Result<&str> {
    let path = Path::new(name);
    if path.file_name().and_then(|part| part.to_str()) != Some(name)
        || name == ".git"
        || name.starts_with(".flotilla-save-")
    {
        return Err(io::Error::other("Enter a single file or folder name."));
    }
    Ok(name)
}

pub fn create_item(root: &Path, parent: &Path, name: &str, directory: bool) -> io::Result<PathBuf> {
    let name = checked_name(name)?;
    let dir = parent_directory(root, parent)?;
    if directory {
        rustix::fs::mkdirat(&dir, name, rustix::fs::Mode::from_bits_truncate(0o777))?;
    } else {
        use rustix::fs::{openat, Mode, OFlags};
        openat(
            &dir,
            name,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC,
            Mode::from_bits_truncate(0o666),
        )?;
    }
    Ok(parent.join(name))
}

pub fn rename_item(root: &Path, relative: &Path, name: &str) -> io::Result<PathBuf> {
    let name = checked_name(name)?;
    let parent = relative
        .parent()
        .ok_or_else(|| io::Error::other("Choose a file or folder."))?;
    let old_name = relative
        .file_name()
        .and_then(|part| part.to_str())
        .ok_or_else(|| io::Error::other("This file name cannot be edited."))?;
    checked_name(old_name)?;
    let dir = parent_directory(root, parent)?;
    if old_name != name {
        rustix::fs::renameat_with(
            &dir,
            old_name,
            &dir,
            name,
            rustix::fs::RenameFlags::NOREPLACE,
        )?;
    }
    Ok(parent.join(name))
}

fn parent_directory(root: &Path, relative: &Path) -> io::Result<rustix::fd::OwnedFd> {
    use rustix::fs::{open, openat, Mode, OFlags};
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut directory = open(root.canonicalize()?, flags, Mode::empty())?;
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(io::Error::other(
                "This path is outside the editable workspace.",
            ));
        };
        let name = name
            .to_str()
            .ok_or_else(|| io::Error::other("This folder name cannot be edited."))?;
        directory = openat(&directory, checked_name(name)?, flags, Mode::empty())?;
    }
    Ok(directory)
}

/// Resolve a trash target through the same boundary used to open files.
pub fn trash_target(root: &Path, relative: &Path) -> io::Result<PathBuf> {
    if relative.as_os_str().is_empty() {
        return Err(io::Error::other(
            "Choose a file or folder inside the project.",
        ));
    }
    scoped_path(root, relative)
}

pub fn list_directory(root: &Path, relative: &Path) -> io::Result<Vec<FileEntry>> {
    let mut entries = Vec::new();
    for child in fs::read_dir(scoped_path(root, relative)?)? {
        let child = child?;
        let name = child.file_name();
        if name == ".git" || name.to_string_lossy().starts_with(".flotilla-save-") {
            continue;
        }
        let kind = child.file_type()?;
        if kind.is_dir() || kind.is_file() || kind.is_symlink() {
            entries.push(FileEntry {
                path: relative.join(name),
                directory: kind.is_dir(),
                regular: kind.is_file(),
            });
        }
    }
    entries.sort_by_cached_key(|entry| {
        (
            !entry.directory,
            entry.path.to_string_lossy().to_lowercase(),
            entry.path.clone(),
        )
    });
    Ok(entries)
}

pub(crate) fn regular_metadata(root: &Path, relative: &Path) -> io::Result<fs::Metadata> {
    let metadata = scoped_path(root, relative)?.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::other("Only regular files can be opened."));
    }
    Ok(metadata)
}

fn read_text(path: &Path) -> io::Result<FileContent> {
    if !path.metadata()?.is_file() {
        return Err(io::Error::other("Only regular files can be opened."));
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("Only regular files can be opened."));
    }
    let mut bytes = Vec::new();
    file.take(MAX_TEXT_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_TEXT_BYTES {
        return Ok(FileContent::TooLarge);
    }
    match String::from_utf8(bytes) {
        Ok(text) if !text.contains('\0') => Ok(FileContent::Text(text)),
        _ => Ok(FileContent::Binary),
    }
}

pub fn read_file(root: &Path, relative: &Path) -> io::Result<FileContent> {
    read_text(&scoped_path(root, relative)?)
}

pub fn write_file(root: &Path, relative: &Path, original: &str, text: &str) -> io::Result<()> {
    if text.len() as u64 > MAX_TEXT_BYTES || text.contains('\0') {
        return Err(io::Error::other(
            "The editor supports text files up to 512 KiB.",
        ));
    }
    let path = scoped_path(root, relative)?;
    let permissions = path.metadata()?.permissions();
    if permissions.readonly() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "The file is read-only.",
        ));
    }
    let unchanged = || {
        if matches!(read_text(&path)?, FileContent::Text(current) if current == original) {
            Ok(())
        } else {
            Err(io::Error::other(
                "The file changed on disk. Keep a copy of your edits before reopening it.",
            ))
        }
    };
    unchanged()?;
    let temporary = path.with_file_name(format!(".flotilla-save-{}", uuid::Uuid::new_v4()));
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary)?;
    let result = (|| {
        file.write_all(text.as_bytes())?;
        file.set_permissions(permissions)?;
        file.sync_all()?;
        drop(file);
        unchanged()?;
        fs::rename(&temporary, &path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_actions_do_not_replace_existing_items_or_follow_linked_folders() -> io::Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&root)?;
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let target = create_item(&root, Path::new(""), "docs", true)?;
        let original = create_item(&root, &target, "original.txt", false)?;
        fs::write(root.join(&original), "original")?;
        fs::write(root.join("docs/existing.txt"), "keep")?;
        assert!(create_item(&root, &target, "existing.txt", false).is_err());
        assert!(rename_item(&root, &original, "existing.txt").is_err());
        assert_eq!(fs::read_to_string(root.join("docs/existing.txt"))?, "keep");
        assert!(rename_item(&root, &original, "../moved.txt").is_err());
        assert_eq!(fs::read_to_string(root.join(&original))?, "original");
        let renamed = rename_item(&root, &original, "renamed.txt")?;
        assert!(!root.join(&original).exists());
        assert_eq!(fs::read_to_string(root.join(&renamed))?, "original");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&target, root.join("alias"))?;
            assert!(create_item(&root, Path::new("alias"), "unexpected", false).is_err());
            assert!(trash_target(&root, Path::new("alias/renamed.txt")).is_err());
        }
        assert!(trash_target(&root, Path::new("")).is_err());
        Ok(())
    }

    #[test]
    fn saves_multiline_text_without_overwriting_external_edits_or_following_links() -> io::Result<()>
    {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&root)?;
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let relative = Path::new("README.md");
        let file = root.join(relative);
        fs::write(&file, "old")?;
        write_file(&root, relative, "old", "new\nbody\n")?;
        assert_eq!(fs::read_to_string(&file)?, "new\nbody\n");
        assert!(write_file(&root, relative, "old", "stale").is_err());
        assert_eq!(fs::read_to_string(&file)?, "new\nbody\n");
        assert!(read_file(&root, Path::new("../README.md")).is_err());
        fs::write(root.join("picture"), [0, 159])?;
        assert_eq!(read_file(&root, Path::new("picture"))?, FileContent::Binary);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&file, root.join("link"))?;
            assert!(read_file(&root, Path::new("link")).is_err());
            assert!(write_file(&root, Path::new("link"), "new\nbody\n", "bad").is_err());
        }
        Ok(())
    }
}
