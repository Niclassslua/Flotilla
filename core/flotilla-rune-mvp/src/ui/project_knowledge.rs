use super::{
    project_files::{pane, status, Editor},
    project_issues::{background, receive},
    *,
};
use flotilla_core::project::knowledge::{self, Item, Kind, Template};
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
    template_menu: bool,
    notice: Option<String>,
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

    /// Writes the starter file (never overwriting), then rescans and selects it.
    fn add_template(&mut self, root: &str, kind: Kind, template: Template, project_name: &str) {
        self.template_menu = false;
        let name = template.file_name();
        match knowledge::create_template(Path::new(root), template, project_name) {
            Ok(created) => {
                self.notice = Some(if created {
                    format!("Created {name}.")
                } else {
                    format!("{name} already exists; opened it.")
                });
                if !self.editor.dirty() {
                    self.editing = false;
                    // `poll` keeps a selection whose path it finds in the new scan.
                    self.selected = Some(Item {
                        path: PathBuf::from(name),
                        global: false,
                        title: name.to_owned(),
                        description: String::new(),
                        modified: None,
                        bytes: 0,
                    });
                }
                self.refresh(root, kind);
            }
            Err(error) => self.notice = Some(format!("Could not create {name}: {error}")),
        }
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

pub(crate) fn view(s: &AppState, root: &str, project_name: &str, kind: Kind) -> El {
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
        .px(spacing::LARGE)
        .py(spacing::SMALL + 2.0)
        .fill(color(dark::surfaces::PANEL))
        .child(text(title).font(rune::TextStyle::new(13.0, 600.0).family(theme::BODY.family)))
        .child(
            caption(knowledge.items.len().to_string())
                .label(&format!("{} {title}", knowledge.items.len()))
                .font(theme::MONO_CAPTION)
                .color(color(dark::text::MUTED))
                .px(6.0)
                .py(2.0)
                .radius(8.0)
                .fill(color(dark::surfaces::ELEVATED)),
        )
        .child(el().grow(1.0));
    if kind == Kind::Rules {
        let menu_key = search_key.clone();
        header = header.child(
            button_content("project-knowledge-add-template", "Add Template")
                .checked(knowledge.template_menu)
                .border(borders::HAIRLINE, color(dark::stroke::SUBTLE))
                .child(icon(s, "plus", 11.0))
                .child(caption("Add Template"))
                .on_press(move |s: &mut AppState| {
                    let catalog = s.project_knowledge.get_mut(&menu_key).unwrap();
                    catalog.template_menu = !catalog.template_menu;
                }),
        );
    }
    let header = header
        .child(
            button_content("project-knowledge-refresh", "Refresh")
                .help(&format!("Refresh {}", title.to_lowercase()))
                .fill(rune::Color::TRANSPARENT)
                .child(icon(s, "rotate-ccw", 12.0))
                .disabled(knowledge.scan.is_some())
                .on_press(move |s: &mut AppState| {
                    s.project_knowledge
                        .get_mut(&refresh_key)
                        .unwrap()
                        .refresh(&refresh_key.0, kind);
                }),
        );
    let mut scopes = segmented().key("project-knowledge-scope").w(220.0);
    for (scope, key, label) in [
        (Scope::All, "project-knowledge-all", "All"),
        (Scope::Global, "project-knowledge-global", "Global"),
        (Scope::Project, "project-knowledge-project", "Project"),
    ] {
        let catalog = search_key.clone();
        scopes = scopes.child(segment(key, label, knowledge.scope == scope).on_press(
            move |s: &mut AppState| s.project_knowledge.get_mut(&catalog).unwrap().scope = scope,
        ));
    }
    let sort_label = knowledge.sort.label();
    let filters = row()
        .w_full()
        .center_y()
        .gap(spacing::SMALL)
        .child(scopes)
        .child(el().grow(1.0))
        .child(
            button_content("project-knowledge-sort", &format!("Sort by {sort_label}"))
                .help(&format!("Sort by {sort_label}"))
                .fill(rune::Color::TRANSPARENT)
                .child(icon(s, "arrow-up-down", 11.0))
                .child(caption(sort_label))
                .on_press(move |s: &mut AppState| {
                    let catalog = s.project_knowledge.get_mut(&sort_key).unwrap();
                    catalog.sort = catalog.sort.next();
                }),
        );

    let left = col()
        .w(440.0)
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
        .children(knowledge.notice.as_deref().map(status))
        .child(rows(s, knowledge, root, kind));
    col()
        .key(key)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(
            header.border_sides([0.0, 0.0, borders::HAIRLINE, 0.0], color(dark::stroke::SUBTLE)),
        )
        .children(knowledge.template_menu.then(|| {
            let mut menu = row()
                .key("project-knowledge-template-menu")
                .w_full()
                .flex_wrap()
                .justify_end()
                .gap(spacing::X_SMALL)
                .px(spacing::LARGE)
                .py(spacing::SMALL)
                .fill(color(dark::surfaces::PANEL))
                .border_sides([0.0, 0.0, borders::HAIRLINE, 0.0], color(dark::stroke::SUBTLE));
            for template in Template::ALL {
                let catalog = (root.to_owned(), kind);
                let name = project_name.to_owned();
                menu = menu.child(
                    button(
                        format!("project-knowledge-template-{}", template.file_name()),
                        template.menu_title(),
                    )
                    .disabled(knowledge.editor.dirty())
                    .on_press(move |s: &mut AppState| {
                        s.project_knowledge
                            .get_mut(&catalog)
                            .unwrap()
                            .add_template(&catalog.0, kind, template, &name);
                    }),
                );
            }
            menu
        }))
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

fn rows(s: &AppState, knowledge: &Knowledge, root: &str, kind: Kind) -> El {
    let mut list = col()
        .key("project-knowledge-table")
        .label("Catalog")
        .grow(1.0)
        .min_h(0.0)
        .gap(0.0)
        .scroll(rune::ScrollSpec::default());
    let visible = knowledge.visible();
    if let Some(message) = &knowledge.error {
        return unavailable(s, "alert-triangle", "Couldn’t Load Catalog", message)
            .key("project-knowledge-error");
    }
    if knowledge.scan.is_some() && knowledge.items.is_empty() {
        return list.child(status("Loading catalog…"));
    }
    if visible.is_empty() {
        let searching = !knowledge.search.text.trim().is_empty();
        let (glyph, title, message) = empty_state(kind, knowledge.scope, searching);
        return unavailable(s, glyph, &title, message).key("project-knowledge-empty");
    }
    let mut group = None;
    for item in visible.iter().copied() {
        if group != Some(item.global) {
            group = Some(item.global);
            let count = visible.iter().filter(|other| other.global == item.global).count();
            list = list.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(6.0)
                    .px(spacing::MEDIUM)
                    .py(spacing::SMALL)
                    .fill(color(dark::surfaces::PANEL))
                    .border_sides([0.0, 0.0, borders::HAIRLINE, 0.0], color(dark::stroke::SUBTLE))
                    .child(
                        caption(if item.global { "GLOBAL" } else { "PROJECT" })
                            .font(rune::TextStyle::new(11.0, 600.0).tracking(0.6).family(theme::BODY.family))
                            .color(color(dark::text::MUTED)),
                    )
                    .child(caption(count.to_string()).font(rune::TextStyle::new(10.0, 400.0).family(theme::MONO_CAPTION.family)).color(color(dark::text::MUTED))),
            );
        }
        let item = item.clone();
        let catalog = (root.to_owned(), kind);
        let scope = if item.global { "global" } else { "project" };
        let selected = knowledge
            .selected
            .as_ref()
            .is_some_and(|current| current.global == item.global && current.path == item.path);
        let title_font = if kind == Kind::Rules {
            rune::TextStyle::new(12.0, 500.0).family(theme::MONO_CAPTION.family)
        } else {
            rune::TextStyle::new(12.0, 500.0).family(theme::BODY.family)
        };
        let small = rune::TextStyle::new(10.0, 400.0).family(theme::BODY.family);
        let small_mono = rune::TextStyle::new(10.0, 400.0).family(theme::MONO_CAPTION.family);
        let framework = (kind == Kind::Skills).then(|| knowledge::framework(&item.path)).flatten();
        let tint = item_tint(&item, kind);
        let modified = item.modified.and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok());
        list = list
            .child(
                button_content(
                    format!("project-knowledge-row-{scope}-{}", item.path.display()),
                    &item.title,
                )
                .checked(selected)
                .w_full()
                .h(38.0)
                .px(spacing::MEDIUM)
                .gap(spacing::SMALL)
                .radius(0.0)
                .fill(if selected {
                    color(dark::accent::OCEAN).alpha(0.12)
                } else {
                    rune::Color::TRANSPARENT
                })
                .hover_fill(color(dark::text::PRIMARY).alpha(0.05))
                .help(&item.path.display().to_string())
                .disabled(knowledge.editor.dirty())
                .child(el().absolute(0.0, 0.0).w(2.0).h(38.0).fill(if selected { tint } else { rune::Color::TRANSPARENT }))
                .child(icon_tile(s, &item, kind, 22.0, selected))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(text(&item.title).font(title_font).w_full().truncate_middle())
                        .child(caption(&item.description).font(small).color(color(dark::text::MUTED)).w_full().truncate()),
                )
                .children(framework.map(|name| {
                    caption(name).font(rune::TextStyle::new(10.0, 500.0).family(theme::BODY.family)).color(tint).w(56.0).truncate()
                }))
                .child(
                    row().w(64.0).justify_end().child(
                        caption(byte_size(item.bytes)).font(small_mono).color(color(
                            if item.bytes == 0 { dark::status::WAITING } else { dark::text::MUTED },
                        )),
                    ),
                )
                .child(
                    row().w(62.0).justify_end().child(
                        caption(modified.map_or_else(
                            || "—".into(),
                            |since| super::home::widgets::charts::month_day((since.as_secs() / 86_400) as i64),
                        ))
                        .font(small_mono)
                        .color(color(dark::text::MUTED)),
                    ),
                )
                .on_press(move |s: &mut AppState| {
                    s.project_knowledge
                        .get_mut(&catalog)
                        .unwrap()
                        .open(&catalog.0, item.clone())
                }),
            )
            .child(el().w_full().h(borders::HAIRLINE).fill(color(dark::stroke::SUBTLE).alpha(0.5)));
    }
    list
}

/// Mac `formatByteSize` (`ByteCountFormatter`, file style): `empty`, `20 bytes`, `4 KB`, `1.3 MB`.
fn byte_size(bytes: u64) -> String {
    match bytes {
        0 => "empty".into(),
        1 => "1 byte".into(),
        2..=999 => format!("{bytes} bytes"),
        1_000..=999_999 => format!("{} KB", (bytes as f64 / 1_000.0).round()),
        _ => format!("{:.1} MB", bytes as f64 / 1_000_000.0),
    }
}

/// Mac `KnowledgeItem.framework`: skills carry their agent; rules are plain files.
fn item_agent(item: &Item, kind: Kind) -> Option<AgentKind> {
    match kind {
        Kind::Skills => match knowledge::framework(&item.path)? {
            "Claude" => Some(AgentKind::ClaudeCode),
            "Codex" => Some(AgentKind::CodexCli),
            "Cursor" => Some(AgentKind::CursorAgent),
            "Gemini" | "Antigravity" => Some(AgentKind::Antigravity),
            _ => None,
        },
        Kind::Rules => None,
    }
}

/// Mac `AgentBrand.accentColor(for:)`, else the app accent.
fn item_tint(item: &Item, kind: Kind) -> rune::Color {
    item_agent(item, kind).map_or(color(dark::accent::OCEAN), super::home::widgets::charts::agent_color)
}

/// Mac `KnowledgeIconTile`: a tinted rounded square holding the agent logo or file icon.
fn icon_tile(s: &AppState, item: &Item, kind: Kind, size: f32, highlighted: bool) -> El {
    let tint = item_tint(item, kind);
    let glyph = match item_agent(item, kind) {
        Some(agent) => logo(s, agent, size * 0.62),
        None if kind == Kind::Skills => icon(s, "skills", size * 0.5).pixels_tint(tint),
        None => super::project_files::file_glyph(s, &item.path, false, size * 0.62),
    };
    row()
        .size(size, size)
        .center()
        .radius(size * 0.25)
        .fill(tint.alpha(if highlighted { 0.18 } else { 0.10 }))
        .border(borders::HAIRLINE, tint.alpha(if highlighted { 0.35 } else { 0.15 }))
        .child(glyph)
}

/// Same copy as the Mac `KnowledgeEmptyState`.
fn empty_state(kind: Kind, scope: Scope, searching: bool) -> (&'static str, String, &'static str) {
    let (glyph, plural) = match kind {
        Kind::Skills => ("skills", "Skills"),
        Kind::Rules => ("rules", "Rules"),
    };
    if searching {
        return (
            "search",
            "No Matches".into(),
            match kind {
                Kind::Skills => "No skill matches your search. Try a different term or clear the filter.",
                Kind::Rules => "No rule matches your search. Try a different term or clear the filter.",
            },
        );
    }
    let message = match (kind, scope) {
        (Kind::Skills, Scope::All) => "Add SKILL.md to .claude/skills/, .agents/skills/, .codex/skills/, .cursor/skills/, or .gemini/skills/ (globally or in this project).",
        (Kind::Skills, Scope::Global) => "No global skills found in ~/.claude/skills/, ~/.agents/skills/, ~/.codex/skills/, ~/.cursor/skills/, or ~/.gemini/skills/.",
        (Kind::Skills, Scope::Project) => "No project-scoped skills found in project skills folders.",
        (Kind::Rules, Scope::All) => "No rule instruction files found. Add AGENTS.md, CLAUDE.md, GEMINI.md, or .cursorrules to get started.",
        (Kind::Rules, Scope::Global) => "No global rules found in ~/.claude/ or ~/.agents/.",
        (Kind::Rules, Scope::Project) => "No project-scoped rules found in this workspace root.",
    };
    (glyph, format!("No {plural} Found"), message)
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
    let base = if item.global { knowledge.home.clone().unwrap_or_default() } else { PathBuf::from(root) };
    let full = base.join(&item.path);
    let title_font = rune::TextStyle::new(18.0, 700.0).family(if kind == Kind::Rules { theme::MONO_CAPTION.family } else { theme::BODY.family });
    let meta = rune::TextStyle::new(11.0, 400.0).family(theme::BODY.family);
    let mut chips = row()
        .w_full()
        .center_y()
        .gap(8.0)
        .child(text(&item.title).font(title_font).min_w(0.0).truncate_middle());
    if let (Some(name), Some(_)) = (knowledge::framework(&item.path).filter(|_| kind == Kind::Skills), item_agent(item, kind)) {
        let tint = item_tint(item, kind);
        chips = chips.child(caption(name).font(rune::TextStyle::new(11.0, 600.0).family(theme::BODY.family)).color(tint).px(6.0).py(2.0).radius(8.0).fill(tint.alpha(0.12)));
    }
    chips = chips.child(
        row()
            .center_y()
            .gap(4.0)
            .px(7.0)
            .py(2.0)
            .radius(8.0)
            .fill(color(dark::surfaces::ELEVATED))
            .child(icon(s, if item.global { "globe" } else { "folder" }, 9.0))
            .child(caption(if item.global { "global" } else { "project" }).font(rune::TextStyle::new(11.0, 500.0).family(theme::BODY.family)).color(color(dark::text::SECONDARY))),
    );
    let modified = item.modified.and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok());
    let ribbon = row()
        .center_y()
        .gap(spacing::MEDIUM)
        .child(
            row().center_y().gap(4.0)
                .child(icon(s, "file", 9.0).pixels_tint(color(if item.bytes == 0 { dark::status::WAITING } else { dark::text::MUTED })))
                .child(caption(byte_size(item.bytes)).font(meta).color(color(dark::text::SECONDARY))),
        )
        .children(modified.map(|since| {
            row().center_y().gap(4.0)
                .child(icon(s, "clock", 9.0).pixels_tint(color(dark::text::MUTED)))
                .child(caption(super::home::widgets::compact_age(since.as_secs() as i64 * 1000)).font(meta).color(color(dark::text::SECONDARY)))
        }));
    let external = full.clone();
    let external_key = key.clone();
    let mut header = row()
        .w_full()
        .items_start()
        .gap(spacing::MEDIUM)
        .child(icon_tile(s, item, kind, 44.0, false))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(chips)
                .children((!item.description.is_empty()).then(|| {
                    caption(&item.description).font(rune::TextStyle::new(13.0, 400.0).family(theme::BODY.family)).color(color(dark::text::SECONDARY)).w_full().wrap()
                }))
                .child(ribbon.pt(2.0)),
        )
        .child(
            button_content("project-knowledge-open-external", "Open in default application")
                .help("Open in default system application")
                .border(borders::HAIRLINE, color(dark::stroke::SUBTLE))
                .child(icon(s, "square-arrow-out-up-right", 12.0))
                .on_press(move |s: &mut AppState| {
                    if let Err(error) = super::project_files::open_external(&external) {
                        if let Some(state) = s.project_knowledge.get_mut(&external_key) {
                            state.editor.status = Some(format!("Could not open the file: {error}"));
                        }
                    }
                }),
        );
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
        header = header.child(button_content("project-knowledge-edit", "Edit").border(borders::HAIRLINE, color(dark::stroke::SUBTLE)).child(icon(s, "pencil", 11.0)).child(caption("Edit")).on_press_tx(
            move |s: &mut AppState, tx| {
                let catalog = s.project_knowledge.get_mut(&edit_key).unwrap();
                catalog.editing = true;
                catalog.editor.status = None;
                tx.focus(super::monaco::FOCUS_KEY, true);
            },
        ));
    }
    let mut panel = panel.child(
        header
            .px(spacing::LARGE)
            .py(spacing::MEDIUM)
            .fill(color(dark::surfaces::PANEL))
            .border_sides([0.0, 0.0, borders::HAIRLINE, 0.0], color(dark::stroke::SUBTLE)),
    );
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
    let content = super::markdown::view(knowledge::body(contents)).key("project-knowledge-reader");
    panel.child(
        col()
            .key("project-knowledge-document-scroll")
            .grow(1.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec::default())
            .child(content),
    )
}
