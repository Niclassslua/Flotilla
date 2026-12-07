use super::{
    project_files::{pane, status, Editor},
    project_issues::{background, receive},
    *,
};
use flotilla_core::project::knowledge::{self, Item, Kind};
use std::{
    cmp::Reverse,
    path::{Path, PathBuf},
    sync::mpsc::Receiver,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Scope {
    #[default]
    All,
    Project,
    Global,
}

#[derive(Clone, Copy, Default)]
enum Sort {
    #[default]
    Name,
    Modified,
    Size,
}

impl Sort {
    fn next(self) -> Self {
        match self {
            Self::Name => Self::Modified,
            Self::Modified => Self::Size,
            Self::Size => Self::Name,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Name => "Sort by Name",
            Self::Modified => "Sort by Last Modified",
            Self::Size => "Sort by Size",
        }
    }
}

#[derive(Default)]
pub(crate) struct Knowledge {
    search: TextEdit,
    scope: Scope,
    sort: Sort,
    items: Vec<Item>,
    home: Option<PathBuf>,
    scan: Option<Receiver<Result<Vec<Item>, String>>>,
    error: Option<String>,
    selected: Option<Item>,
    editor: Editor,
    editing: bool,
}

impl Knowledge {
    fn refresh(&mut self, root: &str, kind: Kind) {
        self.error = None;
        let root = root.to_owned();
        let home = self.home.clone();
        self.scan = Some(background(move || {
            knowledge::scan(kind, Path::new(&root), home.as_deref())
                .map_err(|error| format!("Could not load catalog: {error}"))
        }));
    }

    fn poll(&mut self, root: &str) -> bool {
        let Some(result) = receive(&mut self.scan) else {
            return false;
        };
        match result {
            Ok(items) => {
                self.items = items;
                if !self.editing {
                    let selection = self
                        .selected
                        .as_ref()
                        .and_then(|current| {
                            self.items.iter().find(|item| {
                                item.global == current.global && item.path == current.path
                            })
                        })
                        .or_else(|| self.visible().first().copied())
                        .cloned();
                    if let Some(item) = selection {
                        self.open(root, item);
                    } else {
                        self.selected = None;
                    }
                }
            }
            Err(error) => self.error = Some(error),
        }
        true
    }

    fn visible(&self) -> Vec<&Item> {
        let query = self.search.text.trim().to_lowercase();
        let mut items: Vec<_> = self
            .items
            .iter()
            .filter(|item| {
                (self.scope == Scope::All || (self.scope == Scope::Global) == item.global)
                    && (item.title.to_lowercase().contains(&query)
                        || item.path.to_string_lossy().to_lowercase().contains(&query))
            })
            .collect();
        items.sort_by_cached_key(|item| {
            let modified = if matches!(self.sort, Sort::Modified) {
                item.modified
            } else {
                None
            };
            let size = if matches!(self.sort, Sort::Size) {
                item.bytes
            } else {
                0
            };
            (
                item.global,
                Reverse(modified),
                Reverse(size),
                item.title.to_lowercase(),
                &item.path,
            )
        });
        items
    }

    fn open(&mut self, root: &str, item: Item) {
        if self.editor.dirty() {
            return;
        }
        let base = if item.global {
            self.home.as_deref().unwrap()
        } else {
            Path::new(root)
        };
        self.editor
            .open(&item.path, knowledge::read(base, &item.path));
        self.selected = Some(item);
        self.editing = false;
    }

    pub(crate) fn document(&self) -> Option<&Editor> {
        self.editor
            .content()
            .filter(|_| self.editing)
            .map(|_| &self.editor)
    }

    pub(crate) fn apply_monaco(&mut self, root: &str, id: u64, content: &str, save: bool) -> bool {
        if !self.editing || !self.editor.update(id, content) {
            return false;
        }
        if save {
            self.save(root);
        }
        true
    }

    fn save(&mut self, root: &str) {
        let Some(item) = &self.selected else { return };
        if !self.editing {
            return;
        }
        let base = if item.global {
            self.home.as_deref().unwrap()
        } else {
            Path::new(root)
        };
        if self
            .editor
            .save(|original, text| knowledge::write(base, &item.path, original, text))
        {
            self.editing = false;
        }
    }
}

pub(crate) fn enter(s: &mut AppState, root: &str, kind: Kind) {
    s.project_knowledge
        .entry((root.to_owned(), kind))
        .or_insert_with(|| {
            let mut state = Knowledge {
                home: (!s.fixture)
                    .then(|| std::env::var_os("HOME"))
                    .flatten()
                    .filter(|value| !value.is_empty())
                    .map(PathBuf::from),
                ..Knowledge::default()
            };
            state.refresh(root, kind);
            state
        });
}

pub(crate) fn poll(s: &mut AppState) -> bool {
    let mut changed = false;
    for ((root, _), knowledge) in &mut s.project_knowledge {
        changed |= knowledge.poll(root);
    }
    changed
}

pub(crate) fn save(s: &mut AppState, root: &str, kind: Kind) {
    if let Some(editor) = s
        .project_knowledge
        .get(&(root.to_owned(), kind))
        .and_then(Knowledge::document)
    {
        s.monaco.request_save(editor.document_id);
    }
}

pub(crate) fn view(s: &AppState, root: &str, kind: Kind) -> El {
    let (key, title, placeholder) = match kind {
        Kind::Skills => ("project-skills", "Skills", "Search skills"),
        Kind::Rules => ("project-rules", "Rules", "Search rules"),
    };
    let Some(knowledge) = s.project_knowledge.get(&(root.to_owned(), kind)) else {
        return pane(key).child(status("Loading catalog…"));
    };
    let search_key = (root.to_owned(), kind);
    let refresh_key = search_key.clone();
    let sort_key = search_key.clone();
    let mut header = row()
        .w_full()
        .center_y()
        .gap(spacing::SMALL)
        .child(text(title))
        .child(caption(knowledge.items.len().to_string()))
        .child(el().grow(1.0))
        .child(
            button("project-knowledge-refresh", "Refresh")
                .disabled(knowledge.scan.is_some())
                .on_press(move |s: &mut AppState| {
                    s.project_knowledge
                        .get_mut(&refresh_key)
                        .unwrap()
                        .refresh(&refresh_key.0, kind);
                }),
        );
    if let Some(message) = &knowledge.error {
        header = header.child(status(message));
    } else if knowledge.scan.is_some() {
        header = header.child(status("Loading catalog…"));
    }
    let mut filters = row().gap(3.0).center_y();
    for (scope, key, label) in [
        (Scope::All, "project-knowledge-all", "All"),
        (Scope::Project, "project-knowledge-project", "Project"),
        (Scope::Global, "project-knowledge-global", "Global"),
    ] {
        let catalog = search_key.clone();
        filters = filters.child(
            button(key, label)
                .checked(knowledge.scope == scope)
                .on_press(move |s: &mut AppState| {
                    s.project_knowledge.get_mut(&catalog).unwrap().scope = scope
                }),
        );
    }
    filters = filters.child(
        button("project-knowledge-sort", knowledge.sort.label()).on_press(
            move |s: &mut AppState| {
                let catalog = s.project_knowledge.get_mut(&sort_key).unwrap();
                catalog.sort = catalog.sort.next();
            },
        ),
    );

    let left = col()
        .w(350.0)
        .h_full()
        .gap(spacing::SMALL)
        .padding(spacing::MEDIUM)
        .fill(color(dark::surfaces::PANEL))
        .child(
            field(&knowledge.search, "project-knowledge-search", placeholder)
                .single_line()
                .on_edit(move |s: &mut AppState| {
                    &mut s.project_knowledge.get_mut(&search_key).unwrap().search
                }),
        )
        .child(filters)
        .child(rows(knowledge, root, kind));
    col()
        .key(key)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(
            header
                .padding(spacing::MEDIUM)
                .border_sides([0.0, 0.0, borders::HAIRLINE, 0.0], color(dark::stroke::SUBTLE)),
        )
        .child(
            row()
                .grow(1.0)
                .min_h(0.0)
                .w_full()
                .child(
                    left.border_sides(
                        [0.0, borders::HAIRLINE, 0.0, 0.0],
                        color(dark::stroke::SUBTLE),
                    ),
                )
                .child(detail(s, knowledge, root, kind)),
        )
}

fn rows(knowledge: &Knowledge, root: &str, kind: Kind) -> El {
    let mut list = col()
        .key("project-knowledge-list")
        .grow(1.0)
        .min_h(0.0)
        .gap(3.0)
        .scroll(rune::ScrollSpec::default());
    let visible = knowledge.visible();
    if visible.is_empty() && knowledge.scan.is_none() && knowledge.error.is_none() {
        return list.child(status("No matching instruction files."));
    }
    let mut group = None;
    for item in visible {
        if group != Some(item.global) {
            group = Some(item.global);
            list = list.child(caption(if item.global { "Global" } else { "Project" }));
        }
        let item = item.clone();
        let catalog = (root.to_owned(), kind);
        let scope = if item.global { "global" } else { "project" };
        list =
            list.child(
                button_content(
                    format!("project-knowledge-row-{scope}-{}", item.path.display()),
                    &item.title,
                )
                .checked(knowledge.selected.as_ref().is_some_and(|current| {
                    current.global == item.global && current.path == item.path
                }))
                .disabled(knowledge.editor.dirty())
                .child(
                    col()
                        .min_w(0.0)
                        .child(text(&item.title).wrap())
                        .child(caption(item.path.display().to_string()).wrap()),
                )
                .on_press(move |s: &mut AppState| {
                    s.project_knowledge
                        .get_mut(&catalog)
                        .unwrap()
                        .open(&catalog.0, item.clone())
                }),
            );
    }
    list
}

fn detail(s: &AppState, knowledge: &Knowledge, root: &str, kind: Kind) -> El {
    let panel = pane("project-knowledge-detail");
    let Some(item) = &knowledge.selected else {
        return panel.child(caption("Select a document to read it."));
    };
    let key = (root.to_owned(), kind);
    let edit_key = key.clone();
    let discard_key = key.clone();
    let save_key = key.clone();
    let mut header = row()
        .center_y()
        .gap(spacing::SMALL)
        .child(text(&item.title).wrap())
        .child(el().grow(1.0));
    if knowledge.editing {
        header = header
            .child(button("project-knowledge-cancel", "Cancel").on_press(
                move |s: &mut AppState| {
                    let state = s.project_knowledge.get_mut(&discard_key).unwrap();
                    state.editor.discard();
                    state.editing = false;
                },
            ))
            .child(
                button("project-knowledge-save", "Save")
                    .on_press(move |s: &mut AppState| save(s, &save_key.0, kind)),
            );
    } else if knowledge.editor.content().is_some() {
        header = header.child(button("project-knowledge-edit", "Edit").on_press_tx(
            move |s: &mut AppState, tx| {
                let catalog = s.project_knowledge.get_mut(&edit_key).unwrap();
                catalog.editing = true;
                catalog.editor.status = None;
                tx.focus(super::monaco::FOCUS_KEY, true);
            },
        ));
    }
    let mut panel = panel.child(header);
    if let Some(message) = &knowledge.editor.status {
        panel = panel.child(status(message));
    }
    let Some(contents) = knowledge.editor.content() else {
        return panel;
    };
    if knowledge.editing {
        return panel.child(super::monaco::view(
            s,
            &knowledge.editor,
            "Instruction contents",
        ));
    }
    let content = text(contents).key("project-knowledge-reader").wrap();
    panel.child(
        col()
            .key("project-knowledge-document-scroll")
            .grow(1.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec::default())
            .child(content),
    )
}
