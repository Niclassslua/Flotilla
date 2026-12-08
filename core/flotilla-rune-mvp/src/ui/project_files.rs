use super::*;
use flotilla_core::project::files::{self, FileContent, FileEntry};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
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

#[derive(Clone)]
pub(crate) enum FileOperation {
    Menu { path: PathBuf, directory: bool },
    New { parent: PathBuf, directory: bool },
    Rename(PathBuf),
    Trash(PathBuf),
}

impl FileOperation {
    pub(crate) fn focus_key(&self) -> &'static str {
        match self {
            Self::New { .. } | Self::Rename(_) => "project-file-name",
            Self::Menu { .. } | Self::Trash(_) => "project-file-cancel",
        }
    }
}

enum FileChange {
    Created { path: PathBuf, directory: bool },
    Renamed { from: PathBuf, to: PathBuf },
    Trashed(PathBuf),
}

#[derive(Default)]
pub(crate) struct Files {
    directories: HashMap<PathBuf, Vec<FileEntry>>,
    active: Option<PathBuf>,
    search: TextEdit,
    name: TextEdit,
    operation: Option<mpsc::Receiver<Result<FileChange, String>>>,
    operation_error: Option<String>,
    editor: Editor,
    error: Option<String>,
    hovered: Option<PathBuf>,
    /// Markdown files open as a preview until the user picks Edit.
    edit_markdown: bool,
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
            self.edit_markdown = false;
            self.active = Some(path);
        }
    }

    pub(crate) fn document(&self) -> Option<&Editor> {
        self.editor
            .content()
            .filter(|_| !self.previewing())
            .map(|_| &self.editor)
    }

    fn previewing(&self) -> bool {
        !self.edit_markdown && self.active.as_deref().is_some_and(is_markdown)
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

fn open_action(s: &mut AppState, root: &str, operation: FileOperation, tx: &mut crate::Tx) {
    let Some(files) = s.project_files.get_mut(root) else {
        return;
    };
    if files.operation.is_some() {
        return;
    }
    files.name = TextEdit::new(match &operation {
        FileOperation::Rename(path) => path.file_name().unwrap_or_default().to_string_lossy(),
        _ => "".into(),
    });
    files.operation_error = None;
    s.open_confirmation(
        Confirmation::ProjectFile {
            root: root.into(),
            operation,
        },
        tx,
    );
}

pub(crate) fn operation_pending(s: &AppState, root: &str) -> bool {
    s.project_files
        .get(root)
        .is_some_and(|files| files.operation.is_some())
}

fn execute(s: &mut AppState, root: &str, operation: &FileOperation) {
    let Some(state) = s.project_files.get_mut(root) else {
        return;
    };
    if state.editor.dirty() || state.operation.is_some() {
        return;
    }
    let root = PathBuf::from(root);
    let operation = operation.clone();
    let name = state.name.text.trim().to_owned();
    state.operation_error = None;
    let (send, receive) = mpsc::channel();
    state.operation = Some(receive);
    std::thread::spawn(move || {
        let result = match operation {
            FileOperation::New { parent, directory } => {
                files::create_item(&root, &parent, &name, directory)
                    .map(|path| FileChange::Created { path, directory })
                    .map_err(|error| error.to_string())
            }
            FileOperation::Rename(from) => files::rename_item(&root, &from, &name)
                .map(|to| FileChange::Renamed { from, to })
                .map_err(|error| error.to_string()),
            FileOperation::Trash(path) => trash(&root, &path).map(|()| FileChange::Trashed(path)),
            FileOperation::Menu { .. } => unreachable!(),
        };
        let _ = send.send(result);
    });
}

fn trash(root: &Path, path: &Path) -> Result<(), String> {
    use flotilla_core::runtime::{run_command, CommandSpec};
    let path = files::trash_target(root, path).map_err(|error| error.to_string())?;
    let path = path
        .to_str()
        .ok_or("This file name cannot be moved to Trash.")?;
    let output = run_command(
        CommandSpec {
            executable: "gio".into(),
            arguments: vec!["trash".into(), "--".into(), path.into()],
            working_directory: None,
            environment_overrides: HashMap::new(),
            removed_environment_keys: Vec::new(),
            stdin: None,
            timeout_ms: Some(10_000),
        },
        None,
    )
    .map_err(|error| error.to_string())?;
    if output.exit_code != 0 {
        return Err(format!("Could not move to Trash: {}", output.stderr.trim()));
    }
    Ok(())
}

pub(crate) fn poll(s: &mut AppState, tx: &mut crate::Tx) -> bool {
    let mut changed = false;
    let mut completed = false;
    for (root, state) in &mut s.project_files {
        let Some(operation) = &state.operation else {
            continue;
        };
        let result = match operation.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Disconnected) => Err("The file operation stopped.".into()),
            Err(mpsc::TryRecvError::Empty) => continue,
        };
        changed = true;
        state.operation = None;
        let change = match result {
            Ok(change) => change,
            Err(error) => {
                state.operation_error = Some(error);
                continue;
            }
        };
        let path = Path::new(root);
        match change {
            FileChange::Created {
                path: created,
                directory,
            } => {
                if let Some(parent) = created.parent() {
                    state.load_directory(path, parent.to_owned());
                }
                if directory {
                    state.load_directory(path, created);
                } else {
                    state.open(path, created);
                }
            }
            FileChange::Renamed { from, to } => {
                let expanded: Vec<_> = state
                    .directories
                    .keys()
                    .filter_map(|path| {
                        path.strip_prefix(&from)
                            .ok()
                            .map(|suffix| (path.clone(), to.join(suffix)))
                    })
                    .collect();
                for (prior, next) in expanded {
                    state.directories.remove(&prior);
                    state.load_directory(path, next);
                }
                if let Some(active) = &state.active {
                    if let Ok(suffix) = active.strip_prefix(&from) {
                        let next = if suffix.as_os_str().is_empty() {
                            to
                        } else {
                            to.join(suffix)
                        };
                        state.open(path, next);
                    }
                }
            }
            FileChange::Trashed(removed) => {
                state
                    .directories
                    .retain(|path, _| !path.starts_with(&removed));
                if state
                    .active
                    .as_ref()
                    .is_some_and(|active| active.starts_with(&removed))
                {
                    state.active = None;
                    state.editor = Editor::default();
                }
            }
        }
        state.refresh(path);
        if matches!(&s.confirmation, Some(Confirmation::ProjectFile { root: shown, .. }) if shown == root)
        {
            completed = true;
        }
    }
    if completed {
        s.dismiss_overlay(tx);
        tx.focus("project-files-new", true);
    }
    changed
}

pub(super) fn dialog(panel: El, s: &AppState, root: &str, operation: &FileOperation) -> El {
    let state = &s.project_files[root];
    let pending = state.operation.is_some();
    let cancel = button("project-file-cancel", "Cancel")
        .disabled(pending)
        .on_press_tx(AppState::dismiss_overlay);
    if let FileOperation::Menu { path, directory } = operation {
        let parent = if *directory {
            path.clone()
        } else {
            path.parent().unwrap_or(Path::new("")).to_owned()
        };
        let action = |key, label, action: FileOperation| {
            let root = root.to_owned();
            button(key, label)
                .disabled(state.editor.dirty())
                .on_press_tx(move |s: &mut AppState, tx| {
                    open_action(s, &root, action.clone(), tx);
                })
        };
        let copy = Path::new(root).join(path).to_string_lossy().into_owned();
        return panel
            .key("project-file-menu")
            .child(text(path.display().to_string()).wrap())
            .children(
                state
                    .editor
                    .dirty()
                    .then(|| caption("Save or discard your edits to change files.").wrap()),
            )
            .child(action(
                "project-file-menu-new",
                "New File…",
                FileOperation::New {
                    parent: parent.clone(),
                    directory: false,
                },
            ))
            .child(action(
                "project-file-menu-folder",
                "New Folder…",
                FileOperation::New {
                    parent,
                    directory: true,
                },
            ))
            .child(action(
                "project-file-menu-rename",
                "Rename…",
                FileOperation::Rename(path.clone()),
            ))
            .child(button("project-file-copy-path", "Copy Path").on_press_tx(
                move |s: &mut AppState, tx| {
                    tx.copy(copy.clone());
                    s.dismiss_overlay(tx);
                },
            ))
            .child(action(
                "project-file-menu-trash",
                "Delete…",
                FileOperation::Trash(path.clone()),
            ))
            .child(cancel);
    }
    let (title, submit) = match operation {
        FileOperation::New {
            directory: true, ..
        } => ("New Folder", "Create Folder"),
        FileOperation::New {
            directory: false, ..
        } => ("New File", "Create File"),
        FileOperation::Rename(_) => ("Rename", "Rename"),
        FileOperation::Trash(_) => ("Move to Trash?", "Move to Trash"),
        FileOperation::Menu { .. } => unreachable!(),
    };
    let trashing = matches!(operation, FileOperation::Trash(_));
    let disabled =
        pending || state.editor.dirty() || (!trashing && state.name.text.trim().is_empty());
    let mut panel = panel.key("project-file-operation").child(text(title));
    if let FileOperation::Trash(path) = operation {
        panel = panel.child(caption(path.display().to_string()).wrap());
    } else {
        let edit_root = root.to_owned();
        let submit_root = root.to_owned();
        let submit_operation = operation.clone();
        panel = panel.child(
            field(&state.name, "project-file-name", "Name")
                .single_line()
                .disabled(pending)
                .on_edit(move |s: &mut AppState| {
                    &mut s.project_files.get_mut(&edit_root).unwrap().name
                })
                .on_input_key(move |s: &mut AppState, event, _| {
                    if matches!(event.key, rune::Key::Enter) {
                        if !s.project_files[&submit_root].name.text.trim().is_empty() {
                            execute(s, &submit_root, &submit_operation);
                        }
                        true
                    } else {
                        false
                    }
                }),
        );
    }
    let root = root.to_owned();
    let operation = operation.clone();
    panel
        .children(state.operation_error.as_ref().map(|error| status(error)))
        .child(
            row().justify_end().gap(spacing::SMALL).child(cancel).child(
                button(
                    "project-file-submit",
                    if pending { "Working…" } else { submit },
                )
                .disabled(disabled)
                .on_press(move |s: &mut AppState| execute(s, &root, &operation)),
            ),
        )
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
    list = tree_rows(s, files, root, Path::new(""), 0, list);
    let list = list
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default());
    let refresh_root = root.to_owned();
    let search_root = root.to_owned();
    let new_root = root.to_owned();
    let mut tree = col()
        .w(260.0)
        .h_full()
        .padding(spacing::MEDIUM)
        .gap(spacing::SMALL)
        .fill(color(dark::surfaces::PANEL))
        .border_sides(
            [0.0, borders::HAIRLINE, 0.0, 0.0],
            color(dark::stroke::SUBTLE),
        )
        .child(
            row()
                .center_y()
                .gap(spacing::SMALL)
                .child(icon(s, "folder", 14.0).pixels_tint(color(dark::text::PRIMARY)))
                .child(
                    text(
                        Path::new(root)
                            .file_name()
                            .map_or(root.to_owned(), |name| name.to_string_lossy().into_owned()),
                    )
                    .font(rune::TextStyle::new(13.0, 600.0).family(theme::BODY.family)),
                )
                .child(el().grow(1.0))
                .child(
                    button_content("project-files-new", "New File…")
                        .help("New File")
                        .fill(rune::Color::TRANSPARENT)
                        .child(icon(s, "plus", 12.0))
                        .disabled(files.editor.dirty())
                        .on_press_tx(move |s: &mut AppState, tx| {
                            open_action(
                                s,
                                &new_root,
                                FileOperation::New {
                                    parent: PathBuf::new(),
                                    directory: false,
                                },
                                tx,
                            )
                        }),
                )
                .child(
                    button_content("project-files-refresh", "Refresh")
                        .help("Refresh files")
                        .fill(rune::Color::TRANSPARENT)
                        .child(icon(s, "rotate-ccw", 12.0))
                        .on_press(move |s: &mut AppState| {
                            s.project_files
                                .get_mut(&refresh_root)
                                .unwrap()
                                .refresh(Path::new(&refresh_root));
                        }),
                ),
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

/// The agent a path belongs to, by name or dot-folder (Mac `MaterialFileIcon` brand logos).
pub(super) fn path_agent(path: &Path) -> Option<AgentKind> {
    let path = path.to_string_lossy().to_lowercase();
    [
        ("gemini", AgentKind::Antigravity),
        ("antigravity", AgentKind::Antigravity),
        ("claude", AgentKind::ClaudeCode),
        ("codex", AgentKind::CodexCli),
        ("cursor", AgentKind::CursorAgent),
    ]
    .into_iter()
    .find_map(|(name, agent)| path.contains(name).then_some(agent))
}

/// Mac `MaterialFileIcon`, reduced: agent logos, `M↓` for Markdown, else a tinted file or folder.
pub(super) fn file_glyph(s: &AppState, path: &Path, directory: bool, size: f32) -> El {
    if let Some(agent) = path.file_name().map(Path::new).and_then(path_agent) {
        return logo(s, agent, size);
    }
    if directory {
        return icon(s, "folder", size).pixels_tint(color(dark::text::MUTED));
    }
    if matches!(path.extension().and_then(|e| e.to_str()), Some("md" | "mdx" | "markdown")) {
        return row().size(size, size).center().child(
            caption("M↓")
                .font(rune::TextStyle::new(size * 0.55, 700.0).family(theme::BODY.family))
                .color(color(0x4A9EFF)),
        );
    }
    icon(s, "file", size).pixels_tint(color(file_badge_color(path)))
}

fn tree_rows(s: &AppState, files: &Files, root: &str, directory: &Path, depth: usize, mut list: El) -> El {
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
        let label = name.into_owned();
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
        btn = btn
            .child(row().w(10.0).center().children(directory.then(|| {
                icon(s, if expanded { "chevron-down" } else { "chevron-right" }, 9.0).pixels_tint(color(dark::text::MUTED))
            })))
            .child(file_glyph(s, path, directory, 14.0));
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
        let menu = FileOperation::Menu {
            path: path.clone(),
            directory,
        };
        let menu_root = root.to_owned();
        let context_menu = menu.clone();
        let context_root = menu_root.clone();
        let hover_root = root.to_owned();
        let hover_path = path.clone();
        let revealed = selected || files.hovered.as_ref() == Some(path);
        list =
            list.child(
                row()
                    .w_full()
                    .center_y()
                    .on_hover_change(move |s: &mut AppState, inside, _| {
                        let files = s.project_files.get_mut(&hover_root).unwrap();
                        if inside {
                            files.hovered = Some(hover_path.clone());
                        } else if files.hovered.as_ref() == Some(&hover_path) {
                            files.hovered = None;
                        }
                    })
                    .child(btn.w(0.0).grow(1.0).on_secondary_press(
                        move |s: &mut AppState, _, tx| {
                            open_action(s, &context_root, context_menu.clone(), tx);
                        },
                    ))
                    .child(
                        button_content(
                            format!("project-files-actions-{}", path.display()),
                            &format!("Actions for {}", path.display()),
                        )
                        .opacity(if revealed { 1.0 } else { 0.0 })
                        .child(caption("⋯"))
                        .on_press_tx(move |s: &mut AppState, tx| {
                            open_action(s, &menu_root, menu.clone(), tx)
                        }),
                    ),
            );
        if expanded {
            list = tree_rows(s, files, root, path, depth + 1, list);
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
    let external_root = root.to_owned();
    let editor = &files.editor;
    let mut header = row()
        .w_full()
        .center_y()
        .gap(spacing::SMALL)
        .child(file_glyph(s, path, false, 19.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(
                        path.file_name()
                            .map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned()),
                    )
                    .font(rune::TextStyle::new(13.0, 600.0).family(theme::MONO_CAPTION.family)),
                )
                .child(
                    caption(Path::new(root).join(path).display().to_string())
                        .font(rune::TextStyle::new(10.5, 400.0).family(theme::MONO_CAPTION.family))
                        .color(color(dark::text::MUTED))
                        .w_full()
                        .truncate_middle(),
                ),
        );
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
    let external = Path::new(root).join(path);
    header = header.child(
        button_content("project-files-open-external", "Open in App")
            .help("Open in the default application")
            .child(icon(s, "square-arrow-out-up-right", 11.0))
            .child(caption("Open in App"))
            .on_press(move |s: &mut AppState| {
                if let Err(error) = open_external(&external) {
                    if let Some(files) = s.project_files.get_mut(&external_root) {
                        files.editor.status = Some(format!("Could not open the file: {error}"));
                    }
                }
            }),
    );
    if is_markdown(path) {
        let (preview_root, edit_root) = (root.to_owned(), root.to_owned());
        header = header.child(
            segmented()
                .key("project-files-mode")
                .w(130.0)
                .child(segment("project-files-preview", "Preview", files.previewing()).on_press(
                    move |s: &mut AppState| {
                        if let Some(files) = s.project_files.get_mut(&preview_root) {
                            files.edit_markdown = false;
                        }
                    },
                ))
                .child(segment("project-files-edit", "Edit", !files.previewing()).on_press(
                    move |s: &mut AppState| {
                        if let Some(files) = s.project_files.get_mut(&edit_root) {
                            files.edit_markdown = true;
                        }
                    },
                )),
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
    if files.previewing() {
        return panel.child(
            col()
                .key("project-files-preview-scroll")
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec::default())
                .child(super::markdown::view(editor.content().unwrap_or_default())),
        );
    }
    panel.child(super::monaco::view(s, editor, "File contents"))
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "md" | "markdown" | "mdx"))
}

/// Opens `path` in its default application. Rune's `open_url` refuses `file:` links.
pub(super) fn open_external(path: &Path) -> std::io::Result<()> {
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let mut child = std::process::Command::new(opener).arg(path).spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

