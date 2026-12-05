use std::{
    io,
    path::{Path, PathBuf},
    time::SystemTime,
};

use super::files::{self, FileContent};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Skills,
    Rules,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    pub global: bool,
    pub title: String,
    pub modified: Option<SystemTime>,
    pub bytes: u64,
}

pub fn scan(kind: Kind, project: &Path, home: Option<&Path>) -> io::Result<Vec<Item>> {
    if !project.metadata()?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            "The project folder is unavailable.",
        ));
    }
    let mut items = Vec::new();
    for (root, global) in [(Some(project), false), (home, true)] {
        let Some(root) = root else { continue };
        let mut paths = Vec::new();
        match kind {
            Kind::Skills => {
                for directory in [
                    ".claude/skills",
                    ".agents/skills",
                    ".agent/skills",
                    "_agents/skills",
                    ".codex/skills",
                    ".cursor/skills",
                    ".cursor/skills-cursor",
                    ".gemini/skills",
                    ".antigravity/skills",
                    ".gemini/antigravity-cli/builtin/skills",
                ] {
                    scan_skills(root, Path::new(directory), 2, &mut paths)?;
                }
                for plugin in entries(root, Path::new(".claude/plugins"))? {
                    if plugin.directory {
                        scan_skills(root, &plugin.path.join("skills"), 1, &mut paths)?;
                    }
                }
            }
            Kind::Rules if global => {
                paths.extend(
                    [
                        ".claude/CLAUDE.md",
                        ".claude/claude.json",
                        ".codex/AGENTS.md",
                        ".agents/AGENTS.md",
                        ".gemini/GEMINI.md",
                        ".gemini/antigravity.md",
                        ".gemini/rules.md",
                        ".antigravity/AGENTS.md",
                        ".antigravity/GEMINI.md",
                        ".cursor/.cursorrules",
                    ]
                    .map(PathBuf::from),
                );
            }
            Kind::Rules => scan_rules(root, &mut paths)?,
        }
        for path in paths {
            let metadata = match files::regular_metadata(root, &path) {
                Ok(metadata) => metadata,
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::Unsupported
                    ) =>
                {
                    continue;
                }
                Err(error) => return Err(error),
            };
            let title = match kind {
                Kind::Skills => path.parent().and_then(Path::file_name),
                Kind::Rules => path.file_name(),
            }
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
            items.push(Item {
                path,
                global,
                title,
                modified: metadata.modified().ok(),
                bytes: metadata.len(),
            });
        }
    }
    Ok(items)
}

fn entries(root: &Path, path: &Path) -> io::Result<Vec<files::FileEntry>> {
    match files::list_directory(root, path) {
        Ok(entries) => Ok(entries),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::Unsupported
            ) =>
        {
            Ok(Vec::new())
        }
        Err(error) => Err(error),
    }
}

fn scan_skills(
    root: &Path,
    path: &Path,
    depth: usize,
    output: &mut Vec<PathBuf>,
) -> io::Result<()> {
    for entry in entries(root, path)?
        .into_iter()
        .filter(|entry| entry.directory)
    {
        let found = entries(root, &entry.path)?.into_iter().find(|child| {
            child.regular
                && child
                    .path
                    .file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case("SKILL.md"))
        });
        if let Some(skill) = found {
            output.push(skill.path);
        } else if depth > 1 {
            scan_skills(root, &entry.path, depth - 1, output)?;
        }
    }
    Ok(())
}

fn scan_rules(root: &Path, output: &mut Vec<PathBuf>) -> io::Result<()> {
    let mut pending = vec![PathBuf::new()];
    while let Some(directory) = pending.pop() {
        for entry in entries(root, &directory)? {
            let name = entry
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            if entry.directory {
                if !matches!(
                    name.as_str(),
                    ".build"
                        | "build"
                        | "deriveddata"
                        | "node_modules"
                        | "pods"
                        | ".swiftpm"
                        | "target"
                        | ".venv"
                ) {
                    pending.push(entry.path);
                }
            } else if entry.regular
                && (matches!(
                    name.as_str(),
                    "agents.md"
                        | "agent.md"
                        | "claude.md"
                        | "gemini.md"
                        | "skill.md"
                        | ".cursorrules"
                        | ".cursorignore"
                        | "copilot-instructions.md"
                        | ".geminirules"
                        | ".geminiignore"
                        | ".antigravityrules"
                        | ".clauderules"
                ) || ((name.ends_with(".md") || name.ends_with(".mdc"))
                    && [
                        ".claude/rules",
                        ".cursor/rules",
                        ".agents/rules",
                        ".gemini/rules",
                    ]
                    .iter()
                    .any(|prefix| entry.path.starts_with(prefix))))
            {
                output.push(entry.path);
            }
        }
    }
    Ok(())
}

pub fn read(root: &Path, path: &Path) -> io::Result<FileContent> {
    files::read_file(root, path)
}

pub fn write(root: &Path, path: &Path, original: &str, text: &str) -> io::Result<()> {
    files::write_file(root, path, original, text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn distinguishes_project_and_global_rules_and_finds_nested_skills() -> io::Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let project = root.join("project");
        let home = root.join("home");
        for (root, relative) in [
            (&project, ".claude/rules/swift.md"),
            (&project, ".agents/skills/group/verify/SKILL.md"),
            (&home, ".codex/AGENTS.md"),
        ] {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, "old")?;
        }
        let rules = scan(Kind::Rules, &project, Some(&home))?;
        assert!(
            rules
                .iter()
                .any(|item| item.global && item.path == Path::new(".codex/AGENTS.md"))
        );
        assert!(
            rules
                .iter()
                .any(|item| !item.global && item.title == "swift.md")
        );
        let skills = scan(Kind::Skills, &project, Some(&home))?;
        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].title, "verify");
        write(&project, &skills[0].path, "old", "new")?;
        assert_eq!(
            read(&project, &skills[0].path)?,
            FileContent::Text("new".into())
        );
        Ok(())
    }
}
