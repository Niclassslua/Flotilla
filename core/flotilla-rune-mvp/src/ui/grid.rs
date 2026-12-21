use super::*;
use crate::ui::shell::Presentation;
use flotilla_core::{
    agents::agent_descriptor,
    domain::{branch_display_name, SessionStatus},
    store::CoreSessionRecord,
};
use rune::{Phase, Tx, WheelEvent};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

const MIN_DIMENSION: usize = 1;
const MAX_DIMENSION: usize = 4;
const MINIMUM_TILE_HEIGHT: f32 = 180.0;
const GUTTER: f32 = spacing::MEDIUM;
const PADDING: f32 = spacing::MEDIUM;
const TILE_HEADER_HEIGHT: f32 = 28.0;
const TILE_RADIUS: f32 = 8.0;
const DEFAULT_DIM_INTENSITY: f32 = 0.4;
const MAX_DIM_INTENSITY: f32 = 0.8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GridDimensions {
    pub columns: usize,
    pub rows: usize,
}

impl Default for GridDimensions {
    fn default() -> Self {
        Self {
            columns: 3,
            rows: 2,
        }
    }
}

impl GridDimensions {
    pub(crate) fn new(columns: usize, rows: usize) -> Self {
        Self {
            columns: columns.clamp(MIN_DIMENSION, MAX_DIMENSION),
            rows: rows.clamp(MIN_DIMENSION, MAX_DIMENSION),
        }
    }

    pub(crate) fn capacity(self) -> usize {
        self.columns * self.rows
    }

    pub(crate) fn label(self) -> String {
        format!("{}×{}", self.columns, self.rows)
    }

    pub(crate) fn can_zoom_in(self) -> bool {
        self.columns > MIN_DIMENSION
    }

    pub(crate) fn can_zoom_out(self) -> bool {
        self.columns < MAX_DIMENSION
    }

    pub(crate) fn zoomed_in(self) -> Self {
        Self::new(self.columns.saturating_sub(1), self.rows)
    }

    pub(crate) fn zoomed_out(self) -> Self {
        Self::new(self.columns + 1, self.rows)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GridPicker {
    Dimensions,
    Dim,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GridDragState {
    pub session_id: String,
    pub pointer: [f32; 2],
    pub active: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct GridPreferences {
    columns: usize,
    rows: usize,
    dim_enabled: bool,
    dim_intensity: f32,
}

pub(crate) struct GridState {
    pub dimensions: GridDimensions,
    pub picker: Option<GridPicker>,
    pub hover_dimensions: Option<GridDimensions>,
    pub dim_enabled: bool,
    pub dim_intensity: f32,
    pub container_height: f32,
    pub tile_rects: HashMap<String, [f32; 4]>,
    pub drag: Option<GridDragState>,
}

impl Default for GridState {
    fn default() -> Self {
        Self {
            dimensions: GridDimensions::default(),
            picker: None,
            hover_dimensions: None,
            dim_enabled: false,
            dim_intensity: DEFAULT_DIM_INTENSITY,
            container_height: 0.0,
            tile_rects: HashMap::new(),
            drag: None,
        }
    }
}

impl GridState {
    pub(crate) fn load(&mut self, directory: &Path) {
        let Ok(bytes) = std::fs::read(directory.join("grid-preferences.json")) else {
            return;
        };
        let Ok(prefs) = serde_json::from_slice::<GridPreferences>(&bytes) else {
            return;
        };
        self.dimensions = GridDimensions::new(prefs.columns, prefs.rows);
        self.dim_enabled = prefs.dim_enabled;
        self.dim_intensity = prefs.dim_intensity.clamp(0.0, MAX_DIM_INTENSITY);
    }

    pub(crate) fn save(&self, s: &AppState) {
        if s.fixture {
            return;
        }
        let path = Path::new(&s.service.tmux.support_dir).join("grid-preferences.json");
        let prefs = GridPreferences {
            columns: self.dimensions.columns,
            rows: self.dimensions.rows,
            dim_enabled: self.dim_enabled,
            dim_intensity: self.dim_intensity,
        };
        if let Ok(bytes) = serde_json::to_vec(&prefs) {
            let tmp = path.with_extension("tmp");
            if std::fs::write(&tmp, bytes).is_ok() {
                let _ = std::fs::rename(tmp, path);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ResolvedGridLayout {
    pub column_count: usize,
    pub tile_height: f32,
}

pub(crate) fn resolve_grid_layout(
    container_height: f32,
    session_count: usize,
    dimensions: GridDimensions,
) -> ResolvedGridLayout {
    if session_count == 0 {
        return ResolvedGridLayout {
            column_count: dimensions.columns,
            tile_height: MINIMUM_TILE_HEIGHT,
        };
    }
    let available_height = (container_height - PADDING * 2.0).max(1.0);
    let column_count = dimensions
        .columns
        .clamp(1, MAX_DIMENSION)
        .min(session_count);
    let needed_rows = session_count.div_ceil(column_count);
    let row_count = needed_rows.clamp(1, dimensions.rows);
    let ideal_height = (available_height - (row_count - 1) as f32 * GUTTER) / row_count as f32;
    ResolvedGridLayout {
        column_count,
        tile_height: ideal_height.max(MINIMUM_TILE_HEIGHT),
    }
}

pub(crate) fn tile_terminal_key(session_id: &str) -> String {
    format!("grid-terminal-{session_id}")
}

pub(crate) fn session_id_for_terminal_key(key: Option<&str>) -> Option<&str> {
    key.and_then(|value| value.strip_prefix("grid-terminal-"))
}

pub(crate) fn member_ids(s: &AppState) -> HashSet<&str> {
    let known: HashSet<&str> = s.sessions.iter().map(|row| row.id.as_str()).collect();
    s.grid_membership
        .iter()
        .map(String::as_str)
        .filter(|id| known.contains(id))
        .collect()
}

pub(crate) fn is_member(s: &AppState, session_id: &str) -> bool {
    s.grid_membership.iter().any(|id| id == session_id)
}

pub(crate) fn visible_sessions<'a>(s: &'a AppState) -> Vec<&'a CoreSessionRecord> {
    let scoped = s.scoped_sessions();
    let capacity = s.grid.dimensions.capacity();
    let mut visible = Vec::with_capacity(capacity.min(s.grid_membership.len()));
    for id in &s.grid_membership {
        if visible.len() >= capacity {
            break;
        }
        if let Some(session) = scoped.iter().find(|row| &row.id == id) {
            visible.push(*session);
        }
    }
    visible
}

pub(crate) fn can_add_all(s: &AppState) -> bool {
    let scoped = s.scoped_sessions();
    if scoped.is_empty() {
        return false;
    }
    let members = member_ids(s);
    if members.len() >= s.grid.dimensions.capacity() {
        return false;
    }
    scoped.iter().any(|row| !members.contains(row.id.as_str()))
}

pub(crate) fn add_all(s: &mut AppState) {
    let known: HashSet<String> = s.sessions.iter().map(|row| row.id.clone()).collect();
    s.grid_membership.retain(|id| known.contains(id));
    let capacity = s.grid.dimensions.capacity();
    let candidate_ids: Vec<String> = s
        .scoped_sessions()
        .into_iter()
        .map(|row| row.id.clone())
        .collect();
    for id in candidate_ids {
        if s.grid_membership.len() >= capacity {
            break;
        }
        if !s.grid_membership.contains(&id) {
            s.grid_membership.push(id);
        }
    }
    s.attach_terminals();
}

pub(crate) fn empty(s: &mut AppState) {
    s.grid_membership.clear();
}

pub(crate) fn toggle_membership(s: &mut AppState, session_id: &str) {
    let known: HashSet<String> = s.sessions.iter().map(|row| row.id.clone()).collect();
    s.grid_membership.retain(|id| known.contains(id));
    if let Some(pos) = s.grid_membership.iter().position(|id| id == session_id) {
        s.grid_membership.remove(pos);
    } else if known.contains(session_id) && s.grid_membership.len() < s.grid.dimensions.capacity() {
        s.grid_membership.push(session_id.to_owned());
        s.attach_terminals();
    }
}

pub(crate) fn active_session_id(s: &AppState) -> Option<String> {
    let visible = visible_sessions(s);
    if visible.is_empty() {
        return None;
    }
    if let Some(focused) = s.focused_session_id.as_deref() {
        if visible.iter().any(|row| row.id == focused) {
            return Some(focused.to_owned());
        }
    }
    if let Some(selected) = s.selected.as_deref() {
        if visible.iter().any(|row| row.id == selected) {
            return Some(selected.to_owned());
        }
    }
    visible.first().map(|row| row.id.clone())
}

pub(crate) fn activate_tile(s: &mut AppState, session_id: &str, tx: &mut Tx) {
    if !s.sessions.iter().any(|row| row.id == session_id) {
        return;
    }
    s.focused_session_id = Some(session_id.to_owned());
    s.selected = Some(session_id.to_owned());
    s.attach_terminals();
    if s.terminals.contains_key(session_id) {
        tx.focus(tile_terminal_key(session_id), true);
    }
}

pub(crate) fn focus_session_from_tile(s: &mut AppState, session_id: &str, tx: &mut Tx) {
    if !s.sessions.iter().any(|row| row.id == session_id) {
        return;
    }
    s.focused_session_id = Some(session_id.to_owned());
    s.selected = Some(session_id.to_owned());
    s.grid.picker = None;
    s.set_presentation(Presentation::Focus);
    if s.terminals.contains_key(session_id) {
        tx.focus("session-terminal", true);
    }
}

pub(crate) fn handle_key(s: &mut AppState, ev: &rune::KeyEvent, _tx: &mut Tx) -> bool {
    if s.destination.is_collection() && s.presentation == Presentation::Grid {
        if s.grid.picker.is_some() && matches!(ev.key, rune::Key::Escape) {
            s.grid.picker = None;
            s.grid.hover_dimensions = None;
            return true;
        }
        if ev.is_command('-') && s.grid.dimensions.can_zoom_out() {
            s.grid.dimensions = s.grid.dimensions.zoomed_out();
            s.grid.save(s);
            s.attach_terminals();
            return true;
        }
        if (ev.is_command('=') || ev.is_command('+')) && s.grid.dimensions.can_zoom_in() {
            s.grid.dimensions = s.grid.dimensions.zoomed_in();
            s.grid.save(s);
            s.attach_terminals();
            return true;
        }
    }
    if ev.is_command('2') && ev.mods.ctrl && (ev.mods.cmd || ev.mods.shift) {
        s.toggle_presentation(Presentation::Grid);
        return true;
    }
    false
}

fn bar_chip(key: &str, label: &str, active: bool, enabled: bool) -> El {
    let mut chip = button_content(key, label)
        .h(26.0)
        .min_w(28.0)
        .px(7.0)
        .center()
        .radius(radii::SMALL)
        .fill(if active {
            color(dark::accent::OCEAN).alpha(0.16)
        } else {
            rune::Color::TRANSPARENT
        })
        .border(
            borders::THIN,
            if active {
                color(dark::accent::OCEAN).alpha(0.5)
            } else {
                rune::Color::TRANSPARENT
            },
        )
        .hover_fill(if enabled {
            color(dark::surfaces::ELEVATED)
        } else {
            rune::Color::TRANSPARENT
        })
        .help(label)
        .disabled(!enabled)
        .opacity(if enabled { 1.0 } else { 0.4 });
    if !enabled {
        chip = chip.focusable(false);
    }
    chip
}

pub(crate) fn controls(s: &AppState) -> El {
    let dims_label = s.grid.dimensions.label();
    let dims_open = s.grid.picker == Some(GridPicker::Dimensions);
    let layout_picker = bar_chip(
        "grid-layout-picker",
        &format!("Grid layout: {dims_label}"),
        dims_open,
        true,
    )
    .child(icon(s, "grid", 13.0))
    .child(
        caption(&dims_label)
            .font(theme::MONO_CAPTION)
            .color(if dims_open {
                color(dark::accent::OCEAN)
            } else {
                color(dark::text::PRIMARY)
            }),
    )
    .on_press(|s: &mut AppState| {
        s.grid.hover_dimensions = None;
        s.grid.picker = if s.grid.picker == Some(GridPicker::Dimensions) {
            None
        } else {
            Some(GridPicker::Dimensions)
        };
    });

    let dim_active = s.grid.dim_enabled || s.grid.picker == Some(GridPicker::Dim);
    let dim_button = bar_chip(
        "grid-dim-button",
        "Dim unfocused sessions",
        dim_active,
        true,
    )
    .checked(s.grid.dim_enabled)
    .child(icon(s, "eye", 13.0).pixels_tint(if s.grid.dim_enabled {
        color(dark::accent::OCEAN)
    } else {
        color(dark::text::SECONDARY)
    }))
    .on_press(|s: &mut AppState| {
        s.grid.picker = if s.grid.picker == Some(GridPicker::Dim) {
            None
        } else {
            Some(GridPicker::Dim)
        };
    });

    let add_all_enabled = can_add_all(s);
    let add_all_button = bar_chip(
        "grid-add-all-button",
        &format!("Add all sessions that fit ({dims_label})"),
        false,
        add_all_enabled,
    )
    .child(icon(s, "copy-plus", 13.0))
    .on_press(add_all);

    let empty_enabled = !member_ids(s).is_empty();
    let empty_button = bar_chip("grid-empty-button", "Empty grid", false, empty_enabled)
        .child(icon(s, "copy-slash", 13.0))
        .on_press(empty);

    row()
        .key("grid-controls")
        .center_y()
        .gap(spacing::X_SMALL)
        .child(layout_picker)
        .child(dim_button)
        .child(
            el().w(1.0)
                .h(16.0)
                .mx(2.0)
                .fill(color(dark::stroke::SUBTLE)),
        )
        .child(add_all_button)
        .child(empty_button)
}

pub(crate) fn sidebar_toggle(s: &AppState, session_id: &str) -> Option<El> {
    if !s.destination.is_collection() || s.presentation != Presentation::Grid {
        return None;
    }
    let member = is_member(s, session_id);
    let at_capacity = !member && member_ids(s).len() >= s.grid.dimensions.capacity();
    let id = session_id.to_owned();
    let label = if member {
        "Remove from Grid"
    } else {
        "Add to Grid"
    };
    let mut toggle = button_content(format!("session-grid-toggle-{session_id}"), label)
        .size(22.0, 22.0)
        .padding(0.0)
        .center()
        .radius(radii::SMALL)
        .checked(member)
        .help(label)
        .fill(if member {
            color(dark::accent::OCEAN).alpha(0.2)
        } else {
            color(dark::surfaces::PANEL)
        })
        .border(
            borders::THIN,
            if member {
                color(dark::accent::OCEAN).alpha(0.6)
            } else {
                color(dark::stroke::SUBTLE)
            },
        )
        .disabled(at_capacity)
        .opacity(if at_capacity { 0.35 } else { 1.0 })
        .child(
            icon(s, if member { "check" } else { "plus" }, 12.0).pixels_tint(if member {
                color(dark::accent::OCEAN)
            } else {
                color(dark::text::SECONDARY)
            }),
        );
    if !at_capacity {
        toggle = toggle.on_press(move |s: &mut AppState| toggle_membership(s, &id));
    }
    Some(toggle)
}

pub(crate) fn view(s: &AppState) -> El {
    let scoped = s.scoped_sessions();
    let visible = visible_sessions(s);
    let active_id = active_session_id(s);

    let body = if scoped.is_empty() {
        let scope = s.session_scope();
        let (title, description, show_new) = if scope.is_everything() {
            (
                "Your grid starts here".to_owned(),
                "Launch a coding agent, then bring your sessions together in one view.".to_owned(),
                true,
            )
        } else {
            (
                "Nothing in this view".to_owned(),
                scope.empty_description(),
                false,
            )
        };
        empty_state(s, &title, &description, show_new)
    } else if visible.is_empty() {
        empty_state(
            s,
            "No sessions in the grid",
            &format!(
                "Select sessions from the sidebar, or add as many as fit {}.",
                s.grid.dimensions.label()
            ),
            false,
        )
    } else {
        let layout = resolve_grid_layout(s.grid.container_height, visible.len(), s.grid.dimensions);
        let mut grid_col = col()
            .key("grid-view")
            .label("Session grid")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec::default())
            .padding(PADDING)
            .gap(GUTTER)
            .on_layout(|s: &mut AppState, [_, _, _, height]| {
                if (s.grid.container_height - height).abs() > 0.5 {
                    s.grid.container_height = height;
                }
            })
            .on_wheel(|s: &mut AppState, ev: WheelEvent, _| {
                if !(ev.mods.cmd || ev.mods.ctrl) || ev.dy.abs() < 0.1 {
                    return false;
                }
                if ev.dy > 0.0 && s.grid.dimensions.can_zoom_in() {
                    s.grid.dimensions = s.grid.dimensions.zoomed_in();
                    s.grid.save(s);
                    s.attach_terminals();
                    return true;
                }
                if ev.dy < 0.0 && s.grid.dimensions.can_zoom_out() {
                    s.grid.dimensions = s.grid.dimensions.zoomed_out();
                    s.grid.save(s);
                    s.attach_terminals();
                    return true;
                }
                false
            });
        for chunk in visible.chunks(layout.column_count) {
            let mut tile_row = row().w_full().gap(GUTTER);
            for session in chunk {
                let is_active = active_id.as_deref() == Some(session.id.as_str());
                tile_row = tile_row.child(tile_view(s, session, is_active, layout.tile_height));
            }
            for _ in chunk.len()..layout.column_count {
                tile_row = tile_row.child(el().grow(1.0).min_w(0.0));
            }
            grid_col = grid_col.child(tile_row);
        }
        grid_col
    };

    let mut container = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(color(dark::surfaces::CANVAS))
        .child(body);
    if let Some(picker) = s.grid.picker {
        container = container
            .child(
                el().key("grid-popover-backdrop")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .fill(rune::Color::TRANSPARENT)
                    .on_press(|s: &mut AppState| {
                        s.grid.picker = None;
                        s.grid.hover_dimensions = None;
                    }),
            )
            .child(popover_overlay(s, picker));
    }

    container
}

fn empty_state(s: &AppState, title: &str, description: &str, show_new_session: bool) -> El {
    let mut content = col()
        .key("grid-empty-state")
        .label(title)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .padding(spacing::XX_LARGE)
        .gap(spacing::LARGE)
        .child(
            el().size(64.0, 64.0)
                .center()
                .radius(radii::LARGE)
                .fill(color(dark::accent::OCEAN).alpha(0.08))
                .border(borders::THIN, color(dark::accent::OCEAN).alpha(0.18))
                .child(icon(s, "grid", 26.0).pixels_tint(color(dark::accent::OCEAN))),
        )
        .child(
            col()
                .max_w(340.0)
                .center()
                .gap(spacing::SMALL)
                .child(
                    text(title)
                        .font(rune::TextStyle::new(20.0, 600.0).family(theme::BODY.family))
                        .wrap(),
                )
                .child(caption(description).wrap()),
        );
    if show_new_session {
        content = content.child(
            icon_button(s, "grid-empty-state-new-session", "New Session", "plus")
                .px(spacing::MEDIUM)
                .py(spacing::SMALL)
                .fill(color(dark::accent::OCEAN))
                .on_press_tx(AppState::open_create),
        );
    }
    content
}

fn tile_at_point(rects: &HashMap<String, [f32; 4]>, point: [f32; 2]) -> Option<String> {
    rects
        .iter()
        .find(|(_, [x, y, w, h])| {
            point[0] >= *x && point[0] <= *x + *w && point[1] >= *y && point[1] <= *y + *h
        })
        .map(|(id, _)| id.clone())
}

pub(crate) fn reorder_tile(s: &mut AppState, source_id: &str, target_id: &str) {
    if source_id == target_id {
        return;
    }
    let Some(from) = s.grid_membership.iter().position(|id| id == source_id) else {
        return;
    };
    let Some(to) = s.grid_membership.iter().position(|id| id == target_id) else {
        return;
    };
    let item = s.grid_membership.remove(from);
    s.grid_membership.insert(to, item);
}

fn tile_view(s: &AppState, session: &CoreSessionRecord, is_active: bool, height: f32) -> El {
    let needs_input = session.status == Some(SessionStatus::WaitingForInput);
    let drop_target = s.grid.drag.as_ref().is_some_and(|drag| {
        drag.active
            && drag.session_id != session.id
            && tile_at_point(&s.grid.tile_rects, drag.pointer).as_deref() == Some(session.id.as_str())
    });
    let border_color = if drop_target || is_active {
        color(dark::accent::OCEAN)
    } else if needs_input {
        color(dark::status::WAITING).alpha(0.8)
    } else {
        color(dark::stroke::SUBTLE)
    };
    let border_width = if drop_target {
        borders::THICK
    } else if is_active || needs_input {
        borders::MEDIUM
    } else {
        borders::THIN
    };
    let opacity = if s.grid.dim_enabled && !is_active {
        (1.0 - s.grid.dim_intensity).clamp(0.2, 1.0)
    } else {
        1.0
    };
    let rect_id = session.id.clone();

    col()
        .key(format!("grid-tile-{}", session.id))
        .label(&session.title)
        .grow(1.0)
        .min_w(0.0)
        .h(height)
        .radius(TILE_RADIUS)
        .clip_rounded(TILE_RADIUS)
        .fill(color(dark::surfaces::TERMINAL))
        .border(border_width, border_color)
        .opacity(opacity)
        .on_layout(move |s: &mut AppState, rect| {
            s.grid.tile_rects.insert(rect_id.clone(), rect);
        })
        .child(tile_bar(s, session, is_active))
        .child(tile_body(s, session, is_active))
}

fn tile_bar(s: &AppState, session: &CoreSessionRecord, is_active: bool) -> El {
    let id = &session.id;
    let activate_id = id.clone();
    let focus_id = id.clone();
    let remove_id = id.clone();

    let mut identity = row()
        .center_y()
        .gap(spacing::X_SMALL)
        .min_w(0.0)
        .grow(1.0)
        .child(badge(session, true))
        .child(logo(s, session.agent, 13.0))
        .child(
            text(&session.title)
                .font(rune::TextStyle {
                    weight: if is_active { 600.0 } else { 500.0 },
                    ..theme::LABEL
                })
                .min_w(0.0)
                .max_w(160.0)
                .truncate(),
        )
        .child(diff_badge(s.diff_stats.get(id)));

    if let Some(worktree) = &session.worktree {
        let branch = branch_display_name(worktree.branch_name.clone());
        identity = identity.child(
            row()
                .center_y()
                .gap(2.0)
                .min_w(0.0)
                .child(icon(s, "git", 11.0))
                .child(
                    caption(branch)
                        .font(theme::MONO_CAPTION)
                        .max_w(90.0)
                        .truncate_middle(),
                ),
        );
    }

    let dir_path = session
        .worktree
        .as_ref()
        .map_or(session.working_directory.as_str(), |w| {
            w.worktree_path.as_str()
        });
    let dir_name = Path::new(dir_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(dir_path);
    let worktree_label = branch_display_name(dir_name.to_owned());
    identity = identity.child(
        row()
            .center_y()
            .gap(2.0)
            .min_w(0.0)
            .child(icon(s, "folder", 11.0))
            .child(
                caption(worktree_label)
                    .font(theme::MONO_CAPTION)
                    .max_w(75.0)
                    .truncate_middle(),
            ),
    );

    let tile_action = |key: String, label: &str, glyph: &str| {
        button_content(key, label)
            .size(22.0, 22.0)
            .padding(0.0)
            .center()
            .fill(rune::Color::TRANSPARENT)
            .help(label)
            .child(icon(s, glyph, 12.0))
    };

    let actions = row()
        .center_y()
        .gap(2.0)
        .child(
            tile_action(format!("grid-tile-{id}-focus"), "Open in Focus", "square").on_press_tx(
                move |s: &mut AppState, tx| {
                    focus_session_from_tile(s, &focus_id, tx);
                },
            ),
        )
        .child(
            tile_action(
                format!("grid-tile-{id}-remove"),
                "Remove from Grid",
                theme::icon_map::XMARK,
            )
            .on_press(move |s: &mut AppState| {
                toggle_membership(s, &remove_id);
            }),
        );

    let drag_id = id.clone();
    row()
        .key(format!("session-bar-{id}"))
        .w_full()
        .h(TILE_HEADER_HEIGHT)
        .center_y()
        .gap(spacing::SMALL)
        .px(spacing::SMALL)
        .fill(color(dark::surfaces::PANEL))
        .border_sides([0.0, 0.0, borders::THIN, 0.0], color(dark::stroke::SUBTLE))
        .on_press_tx(move |s: &mut AppState, tx| {
            activate_tile(s, &activate_id, tx);
        })
        .on_drag(move |s: &mut AppState, drag, _tx| match drag.phase {
            Phase::Down => {
                s.grid.drag = Some(GridDragState {
                    session_id: drag_id.clone(),
                    pointer: drag.window_point(),
                    active: false,
                });
            }
            Phase::Move => {
                if let Some(state) = s.grid.drag.as_mut() {
                    state.pointer = drag.window_point();
                    if drag.dx.hypot(drag.dy) >= 4.0 {
                        state.active = true;
                    }
                }
            }
            Phase::Up => {
                let state = s.grid.drag.take();
                if let Some(state) = state.filter(|state| state.active && !drag.cancelled()) {
                    if let Some(target_id) =
                        tile_at_point(&s.grid.tile_rects, drag.window_point())
                    {
                        reorder_tile(s, &state.session_id, &target_id);
                    }
                }
            }
        })
        .child(identity)
        .child(actions)
}

fn tile_body(s: &AppState, session: &CoreSessionRecord, is_active: bool) -> El {
    let id = &session.id;
    let mut body = col()
        .key(format!("grid-tile-{id}-body"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(spacing::X_SMALL)
        .fill(color(dark::surfaces::TERMINAL));

    if let Some(terminal) = s.terminals.get(id) {
        if let Some(error) = s.terminal_errors.get(id) {
            body = body.child(caption(error));
        }
        body = body.child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(terminal.element_with_key::<AppState>(tile_terminal_key(id), &agent_descriptor(session.agent).multiline_newline)),
        );
        if !is_active {
            let activate_id = id.clone();
            body = body.child(
                el().key(format!("grid-tile-{id}-overlay"))
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .fill(rune::Color::TRANSPARENT)
                    .on_press_tx(move |s: &mut AppState, tx| {
                        activate_tile(s, &activate_id, tx);
                    }),
            );
        }
    } else if s.live.contains(id) {
        body = body.center().child(caption(
            s.terminal_errors
                .get(id)
                .map(String::as_str)
                .unwrap_or("Connecting to terminal…"),
        ));
    } else {
        let restart_id = id.clone();
        let exit = s.exited_sessions.get(id).copied();
        let crashed = exit.is_some_and(|code| code.is_none_or(|v| v != 0))
            || session.status == Some(SessionStatus::Crashed);
        let (title, detail) = super::session::recovery_state(exit, crashed);
        let can_restart = s.ready && !s.fixture && !s.busy;
        body = body.center().child(
            col()
                .center()
                .gap(spacing::SMALL)
                .child(text(title).font(theme::LABEL))
                .child(caption(detail))
                .child(
                    icon_button(
                        s,
                        &format!("grid-tile-{id}-restart"),
                        "Restart Session",
                        "rotate-ccw",
                    )
                    .disabled(!can_restart)
                    .opacity(if can_restart { 1.0 } else { 0.45 })
                    .on_press(move |s: &mut AppState| {
                        s.request(Request::Restart {
                            id: restart_id.clone(),
                            fresh: false,
                        });
                    }),
                ),
        );
    }

    body
}

fn popover_overlay(s: &AppState, picker: GridPicker) -> El {
    let card = col()
        .pin(None, Some(8.0), Some(12.0), None)
        .padding(spacing::MEDIUM)
        .gap(spacing::SMALL)
        .fill(color(dark::surfaces::ELEVATED))
        .radius(radii::MEDIUM)
        .border(borders::THIN, color(dark::stroke::SUBTLE))
        .on_press(|_: &mut AppState| {});

    match picker {
        GridPicker::Dimensions => {
            let preview = s.grid.hover_dimensions.unwrap_or(s.grid.dimensions);
            let mut rows_col = col().gap(5.0);
            for row_idx in MIN_DIMENSION..=MAX_DIMENSION {
                let mut cells_row = row().gap(5.0);
                for col_idx in MIN_DIMENSION..=MAX_DIMENSION {
                    let selected = col_idx <= preview.columns && row_idx <= preview.rows;
                    let candidate = GridDimensions::new(col_idx, row_idx);
                    cells_row = cells_row.child(
                        button_content(
                            format!("grid-layout-picker-cell-{col_idx}x{row_idx}"),
                            &format!("{col_idx}×{row_idx}"),
                        )
                        .size(26.0, 26.0)
                        .padding(0.0)
                        .radius(4.0)
                        .fill(if selected {
                            color(dark::text::PRIMARY).alpha(0.14)
                        } else {
                            color(dark::surfaces::PANEL)
                        })
                        .border(
                            if selected { 1.5 } else { 1.0 },
                            if selected {
                                color(dark::text::PRIMARY)
                            } else {
                                color(dark::stroke::SUBTLE)
                            },
                        )
                        .on_pointer_move_local(move |s: &mut AppState, _, _| {
                            s.grid.hover_dimensions = Some(candidate);
                        })
                        .on_press(move |s: &mut AppState| {
                            s.grid.dimensions = candidate;
                            s.grid.picker = None;
                            s.grid.hover_dimensions = None;
                            s.grid.save(s);
                            s.attach_terminals();
                        }),
                    );
                }
                rows_col = rows_col.child(cells_row);
            }
            card.key("grid-layout-popover").child(rows_col).child(
                row().w_full().center().child(
                    caption(preview.label())
                        .font(theme::MONO_CAPTION)
                        .color(color(dark::text::SECONDARY)),
                ),
            )
        }
        GridPicker::Dim => {
            let enabled = s.grid.dim_enabled;
            let pct = (s.grid.dim_intensity * 100.0).round() as i32;
            let width = 184.0_f32;
            let position = (s.grid.dim_intensity / MAX_DIM_INTENSITY).clamp(0.0, 1.0);
            let slider = el()
                .key("grid-dim-slider")
                .role("slider")
                .label("Dim intensity")
                .focusable(enabled)
                .disabled(!enabled)
                .range_value(
                    f64::from(s.grid.dim_intensity),
                    0.0,
                    f64::from(MAX_DIM_INTENSITY),
                )
                .range_step(0.05)
                .a11y_value(format!("{pct}%"))
                .size(width, 24.0)
                .opacity(if enabled { 1.0 } else { 0.45 })
                .on_step(|s: &mut AppState, steps, _| {
                    s.grid.dim_intensity =
                        (s.grid.dim_intensity + steps as f32 * 0.05).clamp(0.0, MAX_DIM_INTENSITY);
                    s.grid.save(s);
                })
                .on_set_value(|s: &mut AppState, value, _| {
                    s.grid.dim_intensity = (value as f32).clamp(0.0, MAX_DIM_INTENSITY);
                    s.grid.save(s);
                })
                .on_drag(move |s: &mut AppState, drag, tx| match drag.phase {
                    rune::Phase::Down => {
                        drag.data = s.grid.dim_intensity;
                        s.grid.dim_intensity = (drag.x / width).clamp(0.0, 1.0) * MAX_DIM_INTENSITY;
                    }
                    rune::Phase::Move => {
                        s.grid.dim_intensity = (drag.x / width).clamp(0.0, 1.0) * MAX_DIM_INTENSITY;
                        tx.instant();
                    }
                    rune::Phase::Up if drag.cancelled() => s.grid.dim_intensity = drag.data,
                    rune::Phase::Up => {
                        s.grid.save(s);
                    }
                })
                .child(
                    el().size(width, 4.0)
                        .absolute(0.0, 10.0)
                        .radius(2.0)
                        .fill(color(dark::stroke::MEDIUM)),
                )
                .child(
                    el().size(width * position, 4.0)
                        .absolute(0.0, 10.0)
                        .radius(2.0)
                        .fill(color(dark::accent::OCEAN)),
                )
                .child(
                    el().size(14.0, 14.0)
                        .absolute((width - 14.0) * position, 5.0)
                        .radius(7.0)
                        .fill(color(dark::text::PRIMARY)),
                );
            card.key("grid-dim-popover")
                .w(220.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(spacing::SMALL)
                        .child(text("Dim unfocused").font(theme::LABEL).grow(1.0))
                        .child(
                            button("grid-dim-toggle", if enabled { "On" } else { "Off" })
                                .checked(enabled)
                                .fill(if enabled {
                                    color(dark::accent::OCEAN).alpha(0.2)
                                } else {
                                    color(dark::surfaces::PANEL)
                                })
                                .on_press(|s: &mut AppState| {
                                    s.grid.dim_enabled = !s.grid.dim_enabled;
                                    s.grid.save(s);
                                }),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(caption("Intensity").grow(1.0))
                        .child(caption(format!("{pct}%")).font(theme::MONO_CAPTION)),
                )
                .child(slider)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::SessionService;
    use crate::fixture_bytes;
    use flotilla_core::present::sidebar::FleetGroup;

    fn fixture_state(name: &str) -> AppState {
        let fleet = flotilla_core::present::fixture::load(fixture_bytes(name).unwrap()).unwrap();
        let mut state = AppState::with_service(SessionService::fixture(fleet));
        state.fixture = true;
        while let Ok(update) = state.service.updates.try_recv() {
            state.apply_update(update);
        }
        state.navigate(Destination::AllSessions);
        state.set_presentation(Presentation::Grid);
        state
    }

    #[test]
    fn grid_layout_clamps_columns_and_computes_tile_height() {
        let dims = GridDimensions::new(3, 2);
        let one = resolve_grid_layout(800.0, 1, dims);
        assert_eq!(one.column_count, 1);
        assert!((one.tile_height - 776.0).abs() < 0.01);

        let two = resolve_grid_layout(800.0, 2, dims);
        assert_eq!(two.column_count, 2);
        assert!((two.tile_height - 776.0).abs() < 0.01);

        let six = resolve_grid_layout(800.0, 6, dims);
        assert_eq!(six.column_count, 3);
        assert!((six.tile_height - 382.0).abs() < 0.01);

        let cramped = resolve_grid_layout(300.0, 12, GridDimensions::new(3, 4));
        assert_eq!(cramped.tile_height, MINIMUM_TILE_HEIGHT);
    }

    #[test]
    fn add_all_and_empty_respect_scope_capacity_and_preserve_other_groups() {
        let mut state = fixture_state("mixed-statuses");
        state.grid.dimensions = GridDimensions::new(2, 1); // capacity = 2
        let project_id = state.projects[0].id.clone();
        let mut outside = state.sessions[0].clone();
        outside.id = "outside-session".into();
        outside.project_id = None;
        state.sessions.push(outside.clone());

        state.grid_membership = vec![outside.id.clone()];
        state.set_session_group(FleetGroup::Project(project_id));

        assert!(can_add_all(&state));
        add_all(&mut state);
        assert_eq!(state.grid_membership.len(), 2);
        assert_eq!(state.grid_membership[0], outside.id);
        assert!(!can_add_all(&state));

        empty(&mut state);
        assert!(state.grid_membership.is_empty());
        assert!(can_add_all(&state));
    }

    #[test]
    fn sidebar_toggle_adds_removes_and_respects_capacity() {
        let mut state = fixture_state("mixed-statuses");
        state.grid.dimensions = GridDimensions::new(1, 1); // capacity = 1
        let s1 = state.sessions[0].id.clone();
        let s2 = state.sessions[1].id.clone();

        assert!(sidebar_toggle(&state, &s1).is_some());
        toggle_membership(&mut state, &s1);
        assert!(is_member(&state, &s1));

        // At capacity: adding s2 is a no-op.
        toggle_membership(&mut state, &s2);
        assert!(!is_member(&state, &s2));

        // Removing s1 frees capacity for s2.
        toggle_membership(&mut state, &s1);
        assert!(!is_member(&state, &s1));
        toggle_membership(&mut state, &s2);
        assert!(is_member(&state, &s2));

        state.set_presentation(Presentation::Focus);
        assert!(sidebar_toggle(&state, &s2).is_none());
    }

    #[test]
    fn grid_view_renders_empty_states_populated_tiles_and_popovers() {
        let empty_state = fixture_state("empty");
        let _ = view(&empty_state);
        let _ = controls(&empty_state);

        let mut populated = fixture_state("mixed-statuses");
        let _ = view(&populated); // "No sessions in the grid"

        add_all(&mut populated);
        populated.grid.dim_enabled = true;
        populated.grid.dim_intensity = 0.6;
        let _ = view(&populated);

        populated.grid.picker = Some(GridPicker::Dimensions);
        let _ = view(&populated);
        let _ = controls(&populated);

        populated.grid.picker = Some(GridPicker::Dim);
        let _ = view(&populated);
        let _ = controls(&populated);
    }

    #[test]
    fn terminal_key_routing_distinguishes_multiple_panes() {
        let k1 = tile_terminal_key("sess-a");
        let k2 = tile_terminal_key("sess-b");
        assert_ne!(k1, k2);
        assert_eq!(session_id_for_terminal_key(Some(&k1)), Some("sess-a"));
        assert_eq!(session_id_for_terminal_key(Some(&k2)), Some("sess-b"));
        assert_eq!(session_id_for_terminal_key(Some("session-terminal")), None);
    }

    #[test]
    fn multiple_live_panes_route_input_resize_and_preserve_focus() {
        use crate::Terminal;
        use flotilla_core::runtime::tmux::{tmux_session_name, TmuxConfig, TmuxServerLifetime};
        use std::os::unix::fs::PermissionsExt;
        use std::process::Command;
        use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

        if Command::new("tmux").arg("-V").output().is_err() {
            return;
        }
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::path::PathBuf::from(format!("/tmp/rune-grid-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tmux = TmuxConfig {
            socket_name: "grid-test".into(),
            support_dir: dir.to_string_lossy().into_owned(),
            lifetime: TmuxServerLifetime::Daemon,
            fallback_if_unavailable: false,
            tmux_tmp_dir: Some(dir.to_string_lossy().into_owned()),
        };
        let script = dir.join("agent.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\nwhile IFS= read -r line; do\n case \"$line\" in size) printf 'SIZE:'; stty size;; *) printf 'ECHO:%s\\n' \"$line\";; esac\ndone\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

        let tmux_cmd = |args: &[&str]| {
            Command::new("tmux")
                .env("TMUX_TMPDIR", &dir)
                .env_remove("TMUX")
                .env_remove("TMUX_PANE")
                .args(["-L", &tmux.socket_name])
                .args(args)
                .output()
                .unwrap()
        };

        let mut state = fixture_state("mixed-statuses");
        state.fixture = false;
        let id1 = state.sessions[0].id.clone();
        let id2 = state.sessions[1].id.clone();
        for id in [&id1, &id2] {
            let name = tmux_session_name(id.clone());
            let out = tmux_cmd(&[
                "new-session",
                "-d",
                "-s",
                &name,
                "--",
                "/bin/sh",
                script.to_str().unwrap(),
            ]);
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        let _ = tmux_cmd(&["set-option", "-g", "status", "off"]);

        let t1 = Terminal::attach(&id1, &tmux, "tmux").unwrap();
        let t2 = Terminal::attach(&id2, &tmux, "tmux").unwrap();
        state.live = HashSet::from([id1.clone(), id2.clone()]);
        state.terminals.insert(id1.clone(), t1);
        state.terminals.insert(id2.clone(), t2);
        state.grid_membership = vec![id1.clone(), id2.clone()];
        state.focused_session_id = Some(id2.clone());
        state.selected = Some(id2.clone());

        // Render Grid with both live panes.
        let _ = view(&state);

        // Route input to pane 1 only.
        state
            .focused_terminal(Some(&tile_terminal_key(&id1)))
            .expect("pane 1")
            .paste("hello-pane-one\n");
        // Resize pane 1 to 60 cols x 12 rows, pane 2 to 100 cols x 20 rows (8.4 x 19.6 pt cells).
        assert!(state
            .focused_terminal(Some(&tile_terminal_key(&id1)))
            .unwrap()
            .resize(60.5 * 8.4, 240.0));
        assert!(state
            .focused_terminal(Some(&tile_terminal_key(&id2)))
            .unwrap()
            .resize(100.5 * 8.4, 400.0));
        let wait_size = |id: &str, cols: &str| {
            let name = tmux_session_name(id.to_owned());
            let deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < deadline {
                let out = tmux_cmd(&["display-message", "-t", &name, "-p", "#{pane_width}"]);
                if String::from_utf8_lossy(&out.stdout).trim() == cols {
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        };
        wait_size(&id1, "60");
        wait_size(&id2, "100");
        state
            .focused_terminal(Some(&tile_terminal_key(&id1)))
            .unwrap()
            .paste("size\n");
        state
            .focused_terminal(Some(&tile_terminal_key(&id2)))
            .unwrap()
            .paste("size\n");

        let capture = |id: &str| {
            let name = tmux_session_name(id.to_owned());
            let out = tmux_cmd(&["capture-pane", "-t", &name, "-p"]);
            String::from_utf8_lossy(&out.stdout).into_owned()
        };

        let has_size = |capture: &str| {
            capture
                .lines()
                .any(|line| line.starts_with("SIZE:") && line.trim().len() > "SIZE:".len())
        };
        let deadline = Instant::now() + Duration::from_secs(3);
        let (mut c1, mut c2) = (String::new(), String::new());
        while Instant::now() < deadline {
            c1 = capture(&id1);
            c2 = capture(&id2);
            if c1.contains("ECHO:hello-pane-one") && has_size(&c1) && has_size(&c2) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(c1.contains("ECHO:hello-pane-one"), "pane 1 output: {c1}");
        assert!(
            !c2.contains("ECHO:hello-pane-one"),
            "pane 2 leaked input: {c2}"
        );
        assert!(
            c1.contains("SIZE:12 60") || c1.contains("SIZE:11 60"),
            "pane 1 size: {c1}"
        );
        assert!(
            c2.contains("SIZE:20 100") || c2.contains("SIZE:19 100"),
            "pane 2 size: {c2}"
        );

        // Switching from Grid to Focus preserves the focused tile's session.
        state.set_presentation(Presentation::Focus);
        assert_eq!(state.selected.as_deref(), Some(id2.as_str()));
        assert!(state.selected_terminal().is_some());

        let _ = tmux_cmd(&["kill-server"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reorder_tile_moves_session_within_membership() {
        let mut state = fixture_state("mixed-statuses");
        let ids: Vec<String> = state.sessions.iter().take(3).map(|s| s.id.clone()).collect();
        assert_eq!(ids.len(), 3);
        state.grid_membership = ids.clone();

        reorder_tile(&mut state, &ids[0], &ids[2]);
        assert_eq!(state.grid_membership, vec![ids[1].clone(), ids[2].clone(), ids[0].clone()]);

        let layout = resolve_grid_layout(800.0, 3, GridDimensions::new(2, 2));
        assert!(layout.tile_height > MINIMUM_TILE_HEIGHT);
    }
}
