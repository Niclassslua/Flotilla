use super::*;
use flotilla_core::project::files::{self, FileContent, FileEntry};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static DOCUMENT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub(crate) struct Editor {
    text: String,
    pub document_id: u64,
    pub language: &'static str,
    original: Option<String>,
    pub status: Option<String>,
}

impl Editor {
    pub fn open(&mut self, path: &Path, result: std::io::Result<FileContent>) {
        *self = Self {
            document_id: DOCUMENT_ID.fetch_add(1, Ordering::Relaxed),
            language: language(path),
            ..Self::default()
        };
        match result {
            Ok(FileContent::Text(text)) => {
                self.text.clone_from(&text);
                self.original = Some(text);
            }
            Ok(FileContent::Binary) => self.status = Some("This file is not UTF-8 text.".into()),
            Ok(FileContent::TooLarge) => self.status = Some("This file exceeds 512 KiB.".into()),
            Err(error) => self.status = Some(format!("Could not open file: {error}")),
        }
    }

    pub fn content(&self) -> Option<&str> {
        self.original.as_ref().map(|_| self.text.as_str())
    }

    pub fn dirty(&self) -> bool {
        self.original
            .as_ref()
            .is_some_and(|text| *text != self.text)
    }

    pub fn save(&mut self, write: impl FnOnce(&str, &str) -> std::io::Result<()>) -> bool {
        let Some(original) = &self.original else {
            return false;
        };
        if let Err(error) = write(original, &self.text) {
            self.status = Some(format!("Could not save: {error}"));
            return false;
        }
        self.original = Some(self.text.clone());
        self.status = Some("Saved".into());
        true
    }

    pub fn update(&mut self, id: u64, content: &str) -> bool {
        if self.document_id != id || self.original.is_none() {
            return false;
        }
        if self.text != content {
            self.text = content.into();
            self.status = None;
        }
        true
    }

    pub fn discard(&mut self) {
        if let Some(original) = &self.original {
            self.text.clone_from(original);
            self.document_id = DOCUMENT_ID.fetch_add(1, Ordering::Relaxed);
            self.status = None;
        }
    }
}

fn language(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "bash" | "sh" | "zsh" => "shell",
        "c" | "h" => "c",
        "cc" | "cpp" | "hpp" => "cpp",
        "css" => "css",
        "go" => "go",
        "html" => "html",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "json" | "jsonc" => "json",
        "md" | "markdown" | "mdx" => "markdown",
        "py" => "python",
        "rb" => "ruby",
        "rs" => "rust",
        "sql" => "sql",
        "swift" => "swift",
        "ts" | "tsx" | "mts" | "cts" => "typescript",
        "xml" => "xml",
        "yaml" | "yml" => "yaml",
        _ => "plaintext",
    }
}

pub(super) fn pane(key: &str) -> El {
    col()
        .key(key)
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .padding(spacing::MEDIUM)
        .gap(spacing::SMALL)
}

pub(super) fn status(message: &str) -> El {
    caption(message).role("status").wrap()
}

#[derive(Default)]
pub(crate) struct Files {
    directories: HashMap<PathBuf, Vec<FileEntry>>,
    active: Option<PathBuf>,
    search: TextEdit,
    editor: Editor,
    error: Option<String>,
}

impl Files {
    fn refresh(&mut self, root: &Path) {
        self.error = None;
        let mut paths: Vec<_> = self.directories.keys().cloned().collect();
        if !self.directories.contains_key(Path::new("")) {
            paths.push(PathBuf::new());
        }
        for path in paths {
            self.load_directory(root, path);
        }
    }

    fn load_directory(&mut self, root: &Path, path: PathBuf) {
        match files::list_directory(root, &path) {
            Ok(entries) => {
                self.directories.insert(path, entries);
            }
            Err(error) => {
                self.directories.remove(&path);
                self.error = Some(format!(
                    "Could not list {}: {error}",
                    root.join(&path).display()
                ))
            }
        }
    }

    fn open(&mut self, root: &Path, path: PathBuf) {
        if !self.editor.dirty() {
            self.editor.open(&path, files::read_file(root, &path));
            self.active = Some(path);
        }
    }

    pub(crate) fn document(&self) -> Option<&Editor> {
        self.editor.content().map(|_| &self.editor)
    }

    pub(crate) fn apply_monaco(&mut self, root: &str, id: u64, content: &str, save: bool) -> bool {
        if !self.editor.update(id, content) {
            return false;
        }
        if save {
            self.save(Path::new(root));
        }
        true
    }

    fn save(&mut self, root: &Path) {
        if let Some(path) = &self.active {
            if self.editor.dirty() {
                self.editor
                    .save(|original, text| files::write_file(root, path, original, text));
            }
        }
    }
}

pub(crate) fn enter(s: &mut AppState, root: &str) {
    if !s.project_files.contains_key(root) {
        let mut files = Files::default();
        files.refresh(Path::new(root));
        s.project_files.insert(root.into(), files);
    }
}

pub(crate) fn save(s: &mut AppState, root: &str) {
    if let Some(editor) = s.project_files.get(root).and_then(Files::document) {
        s.monaco.request_save(editor.document_id);
    }
}

pub(crate) fn view(s: &AppState, root: &str) -> El {
    let Some(files) = s.project_files.get(root) else {
        return pane("project-files").child(status("Loading files…"));
    };
    let mut list = col().key("project-files-tree").gap(3.0).w_full();
    list = tree_rows(files, root, Path::new(""), 0, list);
    let list = list
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default());
    let refresh_root = root.to_owned();
    let search_root = root.to_owned();
    let mut tree = col()
        .w(260.0)
        .h_full()
        .padding(spacing::MEDIUM)
        .gap(spacing::SMALL)
        .fill(color(dark::surfaces::PANEL))
        .border_sides([0.0, borders::HAIRLINE, 0.0, 0.0], color(dark::stroke::SUBTLE))
        .child(
            row()
                .center_y()
                .gap(spacing::SMALL)
                .child(text("Files"))
                .child(el().grow(1.0))
                .child(button("project-files-refresh", "Refresh").on_press(
                    move |s: &mut AppState| {
                        s.project_files
                            .get_mut(&refresh_root)
                            .unwrap()
                            .refresh(Path::new(&refresh_root));
                    },
                )),
        )
        .child(
            field(
                &files.search,
                "project-files-search",
                "Filter expanded files",
            )
            .single_line()
            .on_edit(move |s: &mut AppState| {
                &mut s.project_files.get_mut(&search_root).unwrap().search
            }),
        )
        .child(list);
    if let Some(error) = &files.error {
        tree = tree.child(status(error));
    }
    row()
        .key("project-files")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(tree)
        .child(document(s, files, root))
}

fn file_badge_color(path: &Path) -> u32 {
    match path.extension().and_then(|e| e.to_str()) {
        Some("rs") => 0xFF6B35,
        Some("swift") => 0xF05138,
        Some("md" | "txt") => 0x4A9EFF,
        Some("json" | "toml" | "yml" | "yaml") => 0xF59E0B,
        Some("ts" | "tsx" | "js" | "jsx") => 0x3B82F6,
        _ => dark::text::MUTED,
    }
}

fn tree_rows(files: &Files, root: &str, directory: &Path, depth: usize, mut list: El) -> El {
    let query = files.search.text.trim().to_lowercase();
    for entry in files.directories.get(directory).into_iter().flatten() {
        let path = &entry.path;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if !entry.directory && !name.to_lowercase().contains(&query) {
            continue;
        }
        let directory = entry.directory;
        let expanded = directory && files.directories.contains_key(path);
        let selected = files.active.as_ref() == Some(path);
        let label = match (directory, expanded) {
            (true, true) => format!("▾ {name}"),
            (true, false) => format!("▸ {name}"),
            _ => name.into_owned(),
        };
        let row_path = path.clone();
        let row_root = root.to_owned();
        let mut btn = button_content(format!("project-files-row-{}", path.display()), &label)
            .w_full()
            .ml(depth.min(12) as f32 * 12.0)
            .px(spacing::SMALL)
            .py(4.0)
            .gap(6.0)
            .center_y()
            .radius(radii::SMALL)
            .fill(if selected {
                color(dark::text::PRIMARY).alpha(0.08)
            } else {
                rune::Color::TRANSPARENT
            })
            .checked(if directory { expanded } else { selected })
            .disabled(!directory && files.editor.dirty());
        if !directory {
            btn = btn.child(
                el().size(6.0, 6.0)
                    .radius(3.0)
                    .fill(color(file_badge_color(path))),
            );
        }
        btn = btn
            .child(caption(&label).color(color(if selected {
                dark::text::PRIMARY
            } else {
                dark::text::SECONDARY
            })))
            .on_press(move |s: &mut AppState| {
                let files = s.project_files.get_mut(&row_root).unwrap();
                files.error = None;
                if directory {
                    if files.directories.remove(&row_path).is_none() {
                        files.load_directory(Path::new(&row_root), row_path.clone());
                    }
                } else {
                    files.open(Path::new(&row_root), row_path.clone());
                }
            });
        list = list.child(btn);
        if expanded {
            list = tree_rows(files, root, path, depth + 1, list);
        }
    }
    list
}

fn document(s: &AppState, files: &Files, root: &str) -> El {
    let panel = pane("project-files-document");
    let Some(path) = &files.active else {
        return panel.child(caption("Select a file to open it."));
    };
    let save_root = root.to_owned();
    let discard_root = root.to_owned();
    let editor = &files.editor;
    let mut header = row()
        .w_full()
        .center_y()
        .gap(spacing::SMALL)
        .child(text(path.display().to_string()).wrap())
        .child(el().grow(1.0));
    if editor.dirty() {
        header = header.child(status("Unsaved changes")).child(
            button("project-files-discard", "Discard Changes").on_press(move |s: &mut AppState| {
                s.project_files
                    .get_mut(&discard_root)
                    .unwrap()
                    .editor
                    .discard();
            }),
        );
    }
    header = header.child(
        button("project-files-save", "Save")
            .disabled(!editor.dirty())
            .on_press(move |s: &mut AppState| save(s, &save_root)),
    );
    let mut panel = panel.child(header);
    if let Some(message) = &editor.status {
        panel = panel.child(status(message));
    }
    if editor.content().is_none() {
        return panel;
    }
    panel.child(super::monaco::view(s, editor, "File contents"))
}
