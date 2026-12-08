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
    /// Skill frontmatter `description`, or the Mac `ruleSubtitle` for rules.
    pub description: String,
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
            let (title, description) = match kind {
                Kind::Skills => {
                    let folder = path.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned();
                    let text = match files::read_file(root, &path) {
                        Ok(FileContent::Text(text)) => text,
                        _ => String::new(),
                    };
                    let name = frontmatter(&text, "name").unwrap_or(folder);
                    let description = frontmatter(&text, "description").unwrap_or_else(|| "No description provided.".into());
                    (name, description)
                }
                Kind::Rules => {
                    let title = if global { format!("~/{}", path.display()) } else { path.display().to_string() };
                    let description = rule_subtitle(&title).to_owned();
                    (title, description)
                }
            };
            items.push(Item {
                path,
                global,
                title,
                description,
                modified: metadata.modified().ok(),
                bytes: metadata.len(),
            });
        }
    }
    Ok(items)
}

/// One `key: value` from a leading `---` YAML block; quotes stripped, nothing nested.
fn frontmatter(text: &str, key: &str) -> Option<String> {
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    let block: Vec<_> = lines.take_while(|line| line.trim() != "---").collect();
    let index = block.iter().position(|line| line.strip_prefix(key).is_some_and(|rest| rest.starts_with(':')))?;
    let value = block[index][key.len() + 1..].trim();
    // Folded or literal block scalar (`>-`, `|`): the indented lines that follow, joined.
    let value = if value.starts_with(['>', '|']) {
        block[index + 1..]
            .iter()
            .take_while(|line| line.starts_with([' ', '\t']))
            .map(|line| line.trim())
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        value.trim_matches(|c| c == '"' || c == '\'').to_owned()
    };
    (!value.is_empty()).then_some(value)
}

/// The document after a leading `---` frontmatter block, for reading.
pub fn body(text: &str) -> &str {
    let Some(rest) = text.strip_prefix("---\n") else { return text };
    rest.find("\n---").map_or(text, |end| rest[end + 4..].trim_start_matches(['\r', '\n']))
}

/// Mac `KnowledgeItem.ruleSubtitle(for:)`, verbatim.
fn rule_subtitle(name: &str) -> &'static str {
    let name = name.to_lowercase();
    if name.contains("claude") {
        "Claude Code instructions & workflow policies"
    } else if name.contains("gemini") {
        "Gemini CLI system context & project guidance"
    } else if name.contains("agent") {
        "Autonomous coding agent guide & architecture reference"
    } else if name.contains("cursor") {
        "Cursor IDE workspace rules & code conventions"
    } else if name.contains("copilot") {
        "GitHub Copilot prompt instructions"
    } else {
        "AI assistant instruction file"
    }
}

/// The agent a rule or skill belongs to, from the dot-folder in its path.
pub fn framework(path: &Path) -> Option<&'static str> {
    path.components().find_map(|part| match part.as_os_str().to_str()? {
        ".claude" => Some("Claude"),
        ".codex" => Some("Codex"),
        ".cursor" => Some("Cursor"),
        ".gemini" => Some("Gemini"),
        ".antigravity" => Some("Antigravity"),
        ".agents" | ".agent" | "_agents" => Some("Agents"),
        _ => None,
    })
}

/// Starter rule files for an empty project. Text mirrors the Mac `KnowledgeTemplate`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    Agents,
    Claude,
    Gemini,
    Cursor,
    Copilot,
}

impl Template {
    pub const ALL: [Self; 5] = [Self::Agents, Self::Claude, Self::Gemini, Self::Cursor, Self::Copilot];

    pub fn file_name(self) -> &'static str {
        match self {
            Self::Agents => "AGENTS.md",
            Self::Claude => "CLAUDE.md",
            Self::Gemini => "GEMINI.md",
            Self::Cursor => ".cursorrules",
            Self::Copilot => "copilot-instructions.md",
        }
    }

    pub fn menu_title(self) -> &'static str {
        match self {
            Self::Agents => "Create AGENTS.md Guide",
            Self::Claude => "Create CLAUDE.md Rules",
            Self::Gemini => "Create GEMINI.md Rules",
            Self::Cursor => "Create .cursorrules",
            Self::Copilot => "Create copilot-instructions.md",
        }
    }

    pub fn content(self, project: &str) -> String {
        match self {
            Self::Agents => format!(
                "# {project} — Agent Guide\n\n> Guidelines and architecture reference for AI coding assistants working on {project}.\n\n## Project Overview\n- **Language / Stack:** \n- **Build System:** \n- **Primary Entrypoint:** \n\n## Development Commands\n- **Build:** \n- **Test:** \n- **Lint:** \n\n## Architecture & Conventions\n- "
            ),
            Self::Claude => format!(
                "# Claude Code Rules for {project}\n\n## Guidelines\n- Always run unit tests before and after making code changes.\n- Maintain strict concurrency and type safety.\n- Keep functions focused and modular."
            ),
            Self::Gemini => format!(
                "# Gemini CLI Instructions for {project}\n\n## Project Context\n- Architectural conventions and coding guidelines for {project}.\n- Test before committing changes."
            ),
            Self::Cursor => format!(
                "# Rules for {project}\n\n- Follow clean architecture patterns.\n- Ensure all public APIs are properly documented.\n- Never modify generated files directly."
            ),
            Self::Copilot => format!(
                "# GitHub Copilot Instructions for {project}\n\n- Use modern idioms and strictly type-safe constructs.\n- Maintain unit tests alongside all logic changes."
            ),
        }
    }
}

/// Writes the template into the project root unless the file already exists.
/// Returns whether a new file was written; an existing file is never overwritten.
pub fn create_template(project: &Path, template: Template, project_name: &str) -> io::Result<bool> {
    let path = project.join(template.file_name());
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(mut file) => {
            io::Write::write_all(&mut file, template.content(project_name).as_bytes())?;
            Ok(true)
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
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
    fn framework_comes_from_the_dot_folder() {
        assert_eq!(framework(Path::new(".claude/skills/review/SKILL.md")), Some("Claude"));
        assert_eq!(framework(Path::new(".agents/AGENTS.md")), Some("Agents"));
        assert_eq!(framework(Path::new("AGENTS.md")), None);
    }

    #[test]
    fn template_is_created_once_and_never_overwrites() -> io::Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root)?;
        let created = create_template(&root, Template::Agents, "Demo")?;
        fs::write(root.join("AGENTS.md"), "mine")?;
        let again = create_template(&root, Template::Agents, "Demo")?;
        let kept = fs::read_to_string(root.join("AGENTS.md"))?;
        let _ = fs::remove_dir_all(&root);
        assert!(created);
        assert!(!again);
        assert_eq!(kept, "mine");
        Ok(())
    }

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
            (&project, ".claude/skills/review/SKILL.md"),
            (&home, ".codex/AGENTS.md"),
        ] {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().unwrap())?;
            let text = if relative.contains("review") { "---\nname: Review\ndescription: >-\n  Checks\n  a diff\n---\nbody" } else { "old" };
            fs::write(path, text)?;
        }
        let rules = scan(Kind::Rules, &project, Some(&home))?;
        assert!(
            rules
                .iter()
                .any(|item| item.global && item.title == "~/.codex/AGENTS.md")
        );
        assert!(
            rules
                .iter()
                .any(|item| !item.global && item.title == ".claude/rules/swift.md" && item.description.starts_with("Claude Code"))
        );
        let skills = scan(Kind::Skills, &project, Some(&home))?;
        assert_eq!(skills.len(), 2);
        let review = skills.iter().find(|item| item.title == "Review").unwrap();
        assert_eq!(review.description, "Checks a diff");
        assert_eq!(body("---\nname: x\n---\n\n# Hi"), "# Hi");
        let skills: Vec<_> = skills.into_iter().filter(|item| item.title == "verify").collect();
        assert_eq!(skills[0].description, "No description provided.");
        write(&project, &skills[0].path, "old", "new")?;
        assert_eq!(
            read(&project, &skills[0].path)?,
            FileContent::Text("new".into())
        );
        Ok(())
    }
}
