use super::*;
use crate::ui::shell::Presentation;
use flotilla_core::{
    domain::{branch_display_name, can_transition, SessionStatus},
    present::sidebar::{relative_activity, FleetGroup, FleetSmartList},
    session::lifecycle::now_unix_ms,
    store::CoreSessionRecord,
};
use std::collections::{HashMap, HashSet};

const MIN_COLUMN_WIDTH: f32 = 280.0;
const COLUMN_SPACING: f32 = 14.0;
const BOARD_PADDING: f32 = 16.0;
const DRAG_THRESHOLD: f32 = 4.0;
const CONTEXT_MENU_WIDTH: f32 = 180.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BoardColumn {
    pub status: SessionStatus,
    pub slug: &'static str,
    pub title: &'static str,
    pub accent: u32,
}

pub(crate) const BOARD_COLUMNS: [BoardColumn; 4] = [
    BoardColumn {
        status: SessionStatus::Working,
        slug: "working",
        title: "Working",
        accent: dark::status::WORKING,
    },
    BoardColumn {
        status: SessionStatus::WaitingForInput,
        slug: "waiting",
        title: "Waiting",
        accent: dark::status::WAITING,
    },
    BoardColumn {
        status: SessionStatus::ReadyForReview,
        slug: "ready-for-review",
        title: "Ready for Review",
        accent: dark::status::REVIEW,
    },
    BoardColumn {
        status: SessionStatus::Crashed,
        slug: "crashed",
        title: "Crashed",
        accent: dark::status::CRASHED,
    },
];

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BoardDragState {
    pub session_id: String,
    pub origin: SessionStatus,
    pub pointer: [f32; 2],
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BoardContextMenu {
    pub session_id: String,
    pub pointer: [f32; 2],
}

#[derive(Clone, Debug, Default)]
pub(crate) struct BoardState {
    pub container_width: f32,
    pub board_origin: [f32; 2],
    pub column_rects: HashMap<SessionStatus, [f32; 4]>,
    pub drag: Option<BoardDragState>,
    pub context_menu: Option<BoardContextMenu>,
    pub card_rects: HashMap<String, [f32; 4]>,
    pub card_order: HashMap<String, usize>,
}

impl BoardState {
    pub(crate) fn load_order(&mut self, directory: &std::path::Path) {
        self.card_order = std::fs::read(directory.join("board-order.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
    }
}
/// Pure attention-ordering projection mirroring Mac `FleetAttention`.
///
/// Groups sessions into mutually exclusive buckets (`waiting`, `ready_for_review`,
/// `crashed`, `working`) ordered oldest-first by `status_changed_at ?? last_active_at`.
/// Sessions in `ci_needs_you` (the S5 -> S3 hook) are promoted into `waiting` even when
/// their agent status is `Working` or `ReadyForReview`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NeedsYouAttention {
    pub waiting: Vec<String>,
    pub ci_failing: HashSet<String>,
    pub ready_for_review: Vec<String>,
    pub crashed: Vec<String>,
    pub working: Vec<String>,
    pub dock_badge_label: Option<String>,
}

pub(crate) fn attention_since(session: &CoreSessionRecord) -> i64 {
    session
        .status_changed_at_unix_ms
        .unwrap_or(session.last_active_at_unix_ms)
}

pub(crate) fn compute_fleet_attention(
    sessions: &[CoreSessionRecord],
    ci_needs_you: &HashSet<String>,
) -> NeedsYouAttention {
    let mut ordered: Vec<&CoreSessionRecord> = sessions.iter().collect();
    ordered.sort_by(|a, b| {
        attention_since(a)
            .cmp(&attention_since(b))
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut waiting = Vec::new();
    let mut waiting_ids = HashSet::new();
    let mut ci_failing = HashSet::new();
    for session in &ordered {
        let is_ci = ci_needs_you.contains(&session.id);
        if session.status == Some(SessionStatus::WaitingForInput) || is_ci {
            waiting.push(session.id.clone());
            waiting_ids.insert(session.id.as_str());
            if is_ci {
                ci_failing.insert(session.id.clone());
            }
        }
    }

    let mut ready_for_review = Vec::new();
    let mut crashed = Vec::new();
    let mut working = Vec::new();
    for session in &ordered {
        if waiting_ids.contains(session.id.as_str()) {
            continue;
        }
        match session.status {
            Some(SessionStatus::ReadyForReview) => ready_for_review.push(session.id.clone()),
            Some(SessionStatus::Crashed) => crashed.push(session.id.clone()),
            Some(SessionStatus::Working) => working.push(session.id.clone()),
            Some(SessionStatus::WaitingForInput) | None => {}
        }
    }

    let dock_badge_label = (!waiting.is_empty()).then(|| waiting.len().to_string());
    NeedsYouAttention {
        waiting,
        ci_failing,
        ready_for_review,
        crashed,
        working,
        dock_badge_label,
    }
}

/// Returns sessions matching `FleetSmartList::NeedsYou` ordered oldest-first by
/// `status_changed_at ?? last_active_at`, with waiting/CI-failing sessions prioritized
/// ahead of crashed sessions when timestamps tie.
pub(crate) fn needs_you_ordered<'a>(
    sessions: &'a [CoreSessionRecord],
    ci_needs_you: &HashSet<String>,
) -> Vec<&'a CoreSessionRecord> {
    let mut matching: Vec<&CoreSessionRecord> = sessions
        .iter()
        .filter(|session| FleetSmartList::NeedsYou.matches(session, ci_needs_you))
        .collect();
    matching.sort_by(|a, b| {
        attention_since(a)
            .cmp(&attention_since(b))
            .then_with(|| a.id.cmp(&b.id))
    });
    matching
}

pub(crate) fn column_width(container_width: f32) -> f32 {
    if container_width <= 0.0 {
        return MIN_COLUMN_WIDTH;
    }
    let gutters = BOARD_PADDING * 2.0 + COLUMN_SPACING * (BOARD_COLUMNS.len() as f32 - 1.0);
    ((container_width - gutters) / BOARD_COLUMNS.len() as f32).max(MIN_COLUMN_WIDTH)
}

pub(crate) fn lane_sessions<'a>(
    s: &'a AppState,
    status: SessionStatus,
) -> Vec<&'a CoreSessionRecord> {
    let mut sessions: Vec<&CoreSessionRecord> = s
        .scoped_sessions()
        .into_iter()
        .filter(|session| session.status == Some(status))
        .collect();
    if matches!(
        s.destination,
        Destination::SmartList(FleetSmartList::NeedsYou)
    ) {
        sessions.sort_by(|a, b| {
            attention_since(a)
                .cmp(&attention_since(b))
                .then_with(|| a.id.cmp(&b.id))
        });
    } else if s.fixture {
        sessions.sort_by(|a, b| a.id.cmp(&b.id));
    }
    sessions.sort_by_key(|session| {
        s.board
            .card_order
            .get(&session.id)
            .copied()
            .unwrap_or(usize::MAX)
    });
    sessions
}

pub(crate) fn shows_project_name(s: &AppState, rendered: &[&CoreSessionRecord]) -> bool {
    if s.session_group != FleetGroup::All {
        return false;
    }
    let distinct: HashSet<Option<&str>> = rendered
        .iter()
        .map(|session| session.project_id.as_deref())
        .collect();
    distinct.len() > 1
}

pub(crate) fn can_move_to_lane(from: Option<SessionStatus>, to: SessionStatus) -> bool {
    can_transition(from, to)
}

/// Attempts to transition `session_id` to `target` lane.
///
/// Refused moves (`!can_transition(current, target)`) leave the session in its original
/// lane and return `false` without dispatching a transition command.
pub(crate) fn move_session_to_lane(
    s: &mut AppState,
    session_id: &str,
    target: SessionStatus,
) -> bool {
    let Some(index) = s.sessions.iter().position(|row| row.id == session_id) else {
        return false;
    };
    let current = s.sessions[index].status;
    if !can_move_to_lane(current, target) {
        return false;
    }
    if s.fixture {
        s.sessions[index].status = Some(target);
        if target != SessionStatus::WaitingForInput {
            s.sessions[index].waiting_reason = None;
        }
    } else {
        s.request(Request::Transition {
            id: session_id.to_owned(),
            to: target,
        });
    }
    true
}

fn open_session(s: &mut AppState, session_id: String) {
    s.board.context_menu = None;
    s.presentation = Presentation::Focus;
    s.select(session_id);
}

fn column_at_point(
    column_rects: &HashMap<SessionStatus, [f32; 4]>,
    point: [f32; 2],
) -> Option<SessionStatus> {
    BOARD_COLUMNS.iter().find_map(|col| {
        let [x, y, w, h] = column_rects.get(&col.status).copied()?;
        let inside = point[0] >= x && point[0] <= x + w && point[1] >= y && point[1] <= y + h;
        inside.then_some(col.status)
    })
}

fn last_output_line(scrollback: &[u8]) -> Option<String> {
    if scrollback.is_empty() {
        return None;
    }
    let text = String::from_utf8_lossy(scrollback);
    text.lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

pub(crate) fn view(s: &AppState) -> El {
    let col_width = column_width(s.board.container_width);
    let mut all_rendered: Vec<&CoreSessionRecord> = Vec::new();
    let mut grouped: Vec<(BoardColumn, Vec<&CoreSessionRecord>)> =
        Vec::with_capacity(BOARD_COLUMNS.len());
    for col_spec in BOARD_COLUMNS {
        let sessions = lane_sessions(s, col_spec.status);
        all_rendered.extend(sessions.iter().copied());
        grouped.push((col_spec, sessions));
    }
    let show_project = shows_project_name(s, &all_rendered);
    let project_names: HashMap<&str, &str> = if show_project {
        s.projects
            .iter()
            .map(|project| (project.id.as_str(), project.name.as_str()))
            .collect()
    } else {
        HashMap::new()
    };

    let mut columns_row = row()
        .key("board-columns")
        .h_full()
        .padding(BOARD_PADDING)
        .gap(COLUMN_SPACING);

    for (col_spec, sessions) in grouped {
        columns_row = columns_row.child(column_view(
            s,
            col_spec,
            sessions,
            col_width,
            &project_names,
        ));
    }

    let mut board = col()
        .key("board-view")
        .label("Kanban Board")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .fill(color(dark::surfaces::CANVAS))
        .on_layout(|s: &mut AppState, rect| {
            s.board.board_origin = [rect[0], rect[1]];
            s.board.container_width = rect[2];
        })
        .child(
            col()
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .scroll_x()
                .child(columns_row),
        );

    if let Some(menu) = &s.board.context_menu {
        board = board.child(context_menu_overlay(s, menu));
    }

    board
}

fn column_view(
    s: &AppState,
    col_spec: BoardColumn,
    sessions: Vec<&CoreSessionRecord>,
    width: f32,
    project_names: &HashMap<&str, &str>,
) -> El {
    let accent = color(col_spec.accent);
    let count = sessions.len();
    let header =
        row()
            .key(format!("board-column-{}-header", col_spec.slug))
            .label(col_spec.title)
            .w_full()
            .px(4.0)
            .pb(2.0)
            .center_y()
            .gap(7.0)
            .child(el().size(7.0, 7.0).radius(3.5).fill(accent))
            .child(
                text(col_spec.title)
                    .font(rune::TextStyle {
                        weight: 600.0,
                        ..theme::LABEL
                    })
                    .color(color(dark::text::PRIMARY))
                    .min_w(0.0)
                    .grow(1.0)
                    .truncate(),
            )
            .child(
                row()
                    .px(6.0)
                    .py(2.0)
                    .radius(999.0)
                    .fill(accent.alpha(if count == 0 { 0.06 } else { 0.14 }))
                    .child(caption(count.to_string()).font(theme::MONO_CAPTION).color(
                        if count == 0 {
                            color(dark::text::MUTED)
                        } else {
                            accent
                        },
                    )),
            );

    let body = if sessions.is_empty() {
        col()
            .w_full()
            .py(18.0)
            .center()
            .radius(radii::MEDIUM)
            .border(borders::THIN, color(dark::stroke::SUBTLE).alpha(0.5))
            .child(caption("Nothing here").color(color(dark::text::MUTED)))
    } else {
        let mut list = col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec::default())
            .gap(10.0)
            .pb(8.0);
        let show_bottom_slot = s.board.drag.as_ref().is_some_and(|drag| {
            drag.active
                && drag.origin == col_spec.status
                && column_at_point(&s.board.column_rects, drag.pointer) == Some(col_spec.status)
                && sessions.last().is_some_and(|last| {
                    drag.session_id != last.id
                        && s.board
                            .card_rects
                            .get(&last.id)
                            .is_some_and(|rect| drag.pointer[1] >= rect[1] + rect[3] / 2.0)
                })
        });
        for session in sessions {
            let project_name = session
                .project_id
                .as_deref()
                .and_then(|id| project_names.get(id).copied());
            list = list.child(card_view(s, session, col_spec.status, project_name));
        }
        if show_bottom_slot {
            list = list.child(
                el().key(format!("board-column-{}-bottom-slot", col_spec.slug))
                    .w_full()
                    .h(28.0)
                    .radius(radii::MEDIUM)
                    .fill(color(dark::accent::OCEAN).alpha(0.12))
                    .border(borders::MEDIUM, color(dark::accent::OCEAN)),
            );
        }
        list
    };

    let border_color = color(dark::stroke::SUBTLE).alpha(0.8);

    let status = col_spec.status;
    col()
        .key(format!("board-column-{}", col_spec.slug))
        .label(col_spec.title)
        .w(width)
        .h_full()
        .min_h(0.0)
        .padding(10.0)
        .gap(10.0)
        .radius(radii::LARGE)
        .fill(color(dark::surfaces::PANEL))
        .border(borders::THIN, border_color)
        .on_layout(move |s: &mut AppState, rect| {
            s.board.column_rects.insert(status, rect);
        })
        .child(header)
        .child(body)
}

/// Status capsule with the Mac `StatusPresentation.glyph` icon.
fn status_chip(s: &AppState, session: &CoreSessionRecord, ink: rune::Color) -> El {
    use flotilla_core::domain::SessionWaitingReason as Reason;
    let glyph = match (session.status, session.waiting_reason) {
        (Some(SessionStatus::Working), _) => "settings",
        (Some(SessionStatus::WaitingForInput), Some(Reason::Permission)) => "lock-open",
        (Some(SessionStatus::WaitingForInput), Some(Reason::Question)) => "message-circle-question",
        (Some(SessionStatus::WaitingForInput), Some(Reason::PlanApproval)) => "clipboard-list",
        (Some(SessionStatus::WaitingForInput), Some(Reason::Ci)) => "octagon-x",
        (Some(SessionStatus::WaitingForInput), None) => "circle-alert",
        (Some(SessionStatus::ReadyForReview), _) => "circle-check",
        (Some(SessionStatus::Crashed), _) => "octagon-x",
        (None, _) => "circle-dashed",
    };
    let label = present_status(session.status, session.waiting_reason).label;
    row()
        .center_y()
        .gap(4.0)
        .px(8.0)
        .py(4.0)
        .radius(999.0)
        .fill(ink.alpha(0.16))
        .border(borders::HAIRLINE, ink.alpha(0.3))
        .child(icon(s, glyph, 10.0).pixels_tint(ink))
        .child(
            caption(label)
                .font(rune::TextStyle::new(11.0, 600.0).family(theme::BODY.family))
                .color(ink),
        )
}

fn card_view(
    s: &AppState,
    session: &CoreSessionRecord,
    column_status: SessionStatus,
    project_name: Option<&str>,
) -> El {
    let id = &session.id;
    let status = present_status(session.status, session.waiting_reason);
    let status_ink = color(match status.color {
        StatusColor::Working => dark::status::WORKING,
        StatusColor::Waiting => dark::status::WAITING,
        StatusColor::Review => dark::status::REVIEW,
        StatusColor::Crashed => dark::status::CRASHED,
        StatusColor::Unstarted => dark::status::UNSTARTED,
    });
    let ci_failing = s.ci_needs_you.contains(id);
    let is_blocking = matches!(
        session.status,
        Some(SessionStatus::WaitingForInput | SessionStatus::Crashed)
    ) || ci_failing;
    let is_dragging = s
        .board
        .drag
        .as_ref()
        .is_some_and(|drag| drag.active && drag.session_id == *id);
    let insert_before = s.board.drag.as_ref().is_some_and(|drag| {
        drag.active
            && drag.origin == column_status
            && drag.session_id != *id
            && column_at_point(&s.board.column_rects, drag.pointer) == Some(column_status)
            && s.board.card_rects.get(id).is_some_and(|rect| {
                drag.pointer[1] >= rect[1] - 10.0 && drag.pointer[1] < rect[1] + rect[3] / 2.0
            })
    });

    let layout_id = id.clone();
    let mut card = col()
        .key(format!("board-card-{id}"))
        .label(&session.title)
        .role("button")
        .focusable(true)
        .focus_border(color(dark::accent::OCEAN))
        .w_full()
        .padding(14.0)
        .gap(10.0)
        .radius(radii::LARGE)
        .fill(color(dark::surfaces::ELEVATED))
        .hover_fill(color(dark::surfaces::ELEVATED).alpha(0.92))
        // The status colour glows from the top-left corner, like the Mac card.
        .radial_gradient(
            [0.0, 0.0],
            220.0,
            [
                (0.0, status_ink.alpha(if is_blocking { 0.3 } else { 0.17 })),
                (1.0, rune::Color::TRANSPARENT),
            ],
        )
        .border_sides(
            [
                if insert_before {
                    borders::THICK
                } else {
                    borders::THIN
                },
                borders::THIN,
                borders::THIN,
                borders::THIN,
            ],
            if insert_before {
                color(dark::accent::OCEAN)
            } else {
                color(dark::stroke::SUBTLE)
            },
        )
        .opacity(if is_dragging { 0.45 } else { 1.0 });
    card = card.on_layout(move |s: &mut AppState, rect| {
        s.board.card_rects.insert(layout_id.clone(), rect);
    });

    if let Some(project) = project_name {
        card = card.child(
            row()
                .center_y()
                .gap(4.0)
                .child(icon(s, "folder", 10.0))
                .child(
                    caption(project)
                        .color(color(dark::text::MUTED))
                        .min_w(0.0)
                        .grow(1.0)
                        .truncate(),
                ),
        );
    }

    // Band 1: Provenance (agent logo + name + elapsed)
    let provenance = row()
        .w_full()
        .center_y()
        .gap(5.0)
        .child(logo(s, session.agent, 12.0))
        .child(
            caption(session.agent.display_name())
                .min_w(0.0)
                .grow(1.0)
                .truncate(),
        )
        .child(
            caption(relative_activity(
                session.last_active_at_unix_ms,
                now_unix_ms(),
            ))
            .font(theme::MONO_CAPTION)
            .color(color(dark::text::MUTED)),
        );
    card = card.child(provenance);

    // Band 2: Title
    card = card.child(
        text(&session.title)
            .font(rune::TextStyle {
                weight: 500.0,
                ..theme::BODY
            })
            .w_full()
            .wrap(),
    );

    // Band 3: State row (status chip + trailing diff stat + optional CI attention badge)
    let mut state_row = row()
        .w_full()
        .center_y()
        .gap(spacing::SMALL)
        .child(status_chip(s, session, status_ink))
        .child(el().grow(1.0))
        .child(diff_badge(s.diff_stats.get(id)));
    if ci_failing {
        state_row = state_row.child(
            row()
                .key(format!("board-card-{id}-ci"))
                .px(6.0)
                .py(2.0)
                .radius(999.0)
                .fill(color(dark::status::CRASHED).alpha(0.18))
                .child(caption("CI").color(color(dark::status::CRASHED))),
        );
    }
    card = card.child(state_row);

    // Band 4: Optional branch row
    if let Some(worktree) = &session.worktree {
        card = card.child(
            row()
                .w_full()
                .center_y()
                .gap(5.0)
                .child(icon(s, "git-branch", 10.0).pixels_tint(color(dark::text::MUTED)))
                .child(
                    caption(branch_display_name(worktree.branch_name.clone()))
                        .font(theme::MONO_CAPTION)
                        .color(color(dark::text::SECONDARY))
                        .min_w(0.0)
                        .grow(1.0)
                        .truncate(),
                ),
        );
    }

    // Band 5: Divider + last terminal output line
    let output_text = last_output_line(&session.terminal_scrollback);
    card = card
        .child(
            el().w_full()
                .h(borders::HAIRLINE)
                .fill(color(dark::stroke::SUBTLE).alpha(0.5)),
        )
        .child(
            caption(output_text.as_deref().unwrap_or("No output yet"))
                .font(theme::MONO_CAPTION)
                .color(if output_text.is_some() {
                    color(dark::text::SECONDARY)
                } else {
                    color(dark::text::MUTED)
                })
                .w_full()
                .truncate(),
        );

    let open_id = id.clone();
    let menu_id = id.clone();
    let drag_id = id.clone();
    card.on_double_press_tx(move |s: &mut AppState, _tx| {
        open_session(s, open_id.clone());
    })
    .on_secondary_press(move |s: &mut AppState, press, _tx| {
        s.board.context_menu = Some(BoardContextMenu {
            session_id: menu_id.clone(),
            pointer: [press.x, press.y],
        });
    })
    .on_drag(move |s: &mut AppState, drag, _tx| match drag.phase {
        rune::Phase::Down => {
            s.board.context_menu = None;
            s.board.drag = Some(BoardDragState {
                session_id: drag_id.clone(),
                origin: column_status,
                pointer: drag.window_point(),
                active: false,
            });
        }
        rune::Phase::Move => {
            if let Some(state) = s.board.drag.as_mut() {
                state.pointer = drag.window_point();
                if drag.dx.hypot(drag.dy) >= DRAG_THRESHOLD {
                    state.active = true;
                }
            }
        }
        rune::Phase::Up => {
            let Some(state) = s.board.drag.take() else {
                return;
            };
            if !drag.cancelled() && state.active {
                if column_at_point(&s.board.column_rects, drag.window_point()) == Some(state.origin)
                {
                    reorder(s, &state.session_id, state.origin, drag.window_point()[1]);
                }
            }
        }
    })
}

fn reorder(s: &mut AppState, session_id: &str, status: SessionStatus, y: f32) {
    let mut ids: Vec<String> = lane_sessions(s, status)
        .iter()
        .map(|session| session.id.clone())
        .collect();
    let Some(original) = ids.iter().position(|id| id == session_id) else {
        return;
    };
    ids.remove(original);
    let index = ids
        .iter()
        .position(|id| {
            s.board
                .card_rects
                .get(id)
                .is_some_and(|rect| y < rect[1] + rect[3] / 2.0)
        })
        .unwrap_or(ids.len());
    ids.insert(index, session_id.to_owned());
    for (index, id) in ids.into_iter().enumerate() {
        s.board.card_order.insert(id, index);
    }
    if !s.fixture {
        let path = std::path::Path::new(&s.service.tmux.support_dir).join("board-order.json");
        let temp = path.with_extension("tmp");
        let result = serde_json::to_vec(&s.board.card_order)
            .map_err(std::io::Error::other)
            .and_then(|bytes| std::fs::write(&temp, bytes))
            .and_then(|()| std::fs::rename(&temp, &path));
        if let Err(error) = result {
            s.message = Some(format!("Could not save board order: {error}"));
        }
    }
}

fn context_menu_overlay(s: &AppState, menu: &BoardContextMenu) -> El {
    let session_id = menu.session_id.clone();
    let open_id = session_id.clone();
    let restart_id = session_id.clone();
    let delete_id = session_id;

    let left = (menu.pointer[0] - s.board.board_origin[0]).max(8.0);
    let top = (menu.pointer[1] - s.board.board_origin[1]).max(8.0);

    let menu_item = |key: &'static str, label: &'static str, danger: bool| {
        row()
            .key(key)
            .label(label)
            .role("menuitem")
            .focusable(true)
            .w_full()
            .px(spacing::MEDIUM)
            .py(6.0)
            .radius(radii::SMALL)
            .hover_fill(color(dark::stroke::SUBTLE))
            .child(caption(label).color(if danger {
                color(dark::status::CRASHED)
            } else {
                color(dark::text::PRIMARY)
            }))
    };

    let card = col()
        .key("board-context-menu")
        .pin(Some(left), Some(top), None, None)
        .w(CONTEXT_MENU_WIDTH)
        .padding(spacing::X_SMALL)
        .gap(2.0)
        .radius(radii::MEDIUM)
        .fill(color(dark::surfaces::ELEVATED))
        .border(borders::THIN, color(dark::stroke::SUBTLE))
        .on_press(|_: &mut AppState| {})
        .child(
            menu_item("board-menu-open", "Open Session", false).on_press(
                move |s: &mut AppState| {
                    open_session(s, open_id.clone());
                },
            ),
        )
        .child(
            menu_item("board-menu-restart", "Restart Session", false).on_press(
                move |s: &mut AppState| {
                    s.board.context_menu = None;
                    s.request(Request::Restart {
                        id: restart_id.clone(),
                        fresh: false,
                    });
                },
            ),
        )
        .child(
            el().w_full()
                .h(borders::HAIRLINE)
                .my(2.0)
                .fill(color(dark::stroke::SUBTLE)),
        )
        .child(
            menu_item("board-menu-delete", "Delete Session…", true).on_press_tx(
                move |s: &mut AppState, tx| {
                    s.board.context_menu = None;
                    s.open_confirmation(Confirmation::delete(s, delete_id.clone()), tx);
                },
            ),
        );

    el().key("board-context-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(rune::Color::TRANSPARENT)
        .on_press(|s: &mut AppState| s.board.context_menu = None)
        .child(card)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::SessionService;
    use crate::fixture_bytes;
    use flotilla_core::domain::{AgentKind, SessionMode};

    fn fixture_state() -> AppState {
        let fleet = flotilla_core::present::fixture::load(fixture_bytes("mixed-statuses").unwrap())
            .unwrap();
        let mut state = AppState::with_service(SessionService::fixture(fleet));
        state.fixture = true;
        while let Ok(update) = state.service.updates.try_recv() {
            state.apply_update(update);
        }
        state
    }

    fn make_session(
        id: &str,
        status: Option<SessionStatus>,
        changed_at: Option<i64>,
        last_active_at: i64,
    ) -> CoreSessionRecord {
        CoreSessionRecord {
            share: None,
            shared_from: None,
            share_prompt_dismissed_pr: None,
            id: id.into(),
            title: format!("Session {id}"),
            goal: "Goal".into(),
            agent: AgentKind::ClaudeCode,
            model: None,
            effort: None,
            project_id: Some("proj-a".into()),
            working_directory: "/tmp".into(),
            worktree: None,
            status,
            waiting_reason: None,
            status_changed_at_unix_ms: changed_at,
            kanban_column_id: None,
            workflow_stage: None,
            starting_mode: SessionMode::Act,
            agent_session_id: None,
            native_transcript_path: None,
            pending_handoff: None,
            linked_issue: None,
            terminal_scrollback: Vec::new(),
            created_at_unix_ms: 1_000,
            last_active_at_unix_ms: last_active_at,
            is_unreadable: false,
            unreadable_reason: None,
        }
    }

    #[test]
    fn lane_grouping_respects_status_and_scope() {
        let mut s = fixture_state();
        s.destination = Destination::AllSessions;
        s.presentation = Presentation::Board;

        let working = lane_sessions(&s, SessionStatus::Working);
        let waiting = lane_sessions(&s, SessionStatus::WaitingForInput);
        let ready = lane_sessions(&s, SessionStatus::ReadyForReview);
        let crashed = lane_sessions(&s, SessionStatus::Crashed);

        assert!(!working.is_empty());
        assert!(!waiting.is_empty());
        assert!(!ready.is_empty());
        assert!(!crashed.is_empty());
        assert!(working
            .iter()
            .all(|row| row.status == Some(SessionStatus::Working)));
        assert!(waiting
            .iter()
            .all(|row| row.status == Some(SessionStatus::WaitingForInput)));
        assert!(ready
            .iter()
            .all(|row| row.status == Some(SessionStatus::ReadyForReview)));
        assert!(crashed
            .iter()
            .all(|row| row.status == Some(SessionStatus::Crashed)));
    }

    #[test]
    fn legal_and_refused_drag_transitions_match_status_machine() {
        let mut s = fixture_state();
        let crashed_id = s
            .sessions
            .iter()
            .find(|row| row.status == Some(SessionStatus::Crashed))
            .unwrap()
            .id
            .clone();

        // Illegal: Crashed -> ReadyForReview must be refused and keep session in Crashed lane.
        assert!(!move_session_to_lane(
            &mut s,
            &crashed_id,
            SessionStatus::ReadyForReview
        ));
        assert_eq!(
            s.sessions
                .iter()
                .find(|row| row.id == crashed_id)
                .unwrap()
                .status,
            Some(SessionStatus::Crashed)
        );

        // Legal: Crashed -> Working (restart) succeeds.
        assert!(move_session_to_lane(
            &mut s,
            &crashed_id,
            SessionStatus::Working
        ));
        assert_eq!(
            s.sessions
                .iter()
                .find(|row| row.id == crashed_id)
                .unwrap()
                .status,
            Some(SessionStatus::Working)
        );
    }

    #[test]
    fn needs_you_attention_orders_oldest_first_and_promotes_ci_failing() {
        let sessions = vec![
            make_session(
                "w-new",
                Some(SessionStatus::WaitingForInput),
                Some(500),
                900,
            ),
            make_session(
                "w-old",
                Some(SessionStatus::WaitingForInput),
                Some(100),
                800,
            ),
            make_session("r-ci", Some(SessionStatus::ReadyForReview), None, 200),
            make_session("r-ok", Some(SessionStatus::ReadyForReview), Some(50), 50),
            make_session("crashed", Some(SessionStatus::Crashed), Some(300), 300),
        ];
        let ci_needs_you = HashSet::from(["r-ci".to_owned()]);

        let attention = compute_fleet_attention(&sessions, &ci_needs_you);
        assert_eq!(attention.waiting, vec!["w-old", "r-ci", "w-new"]);
        assert_eq!(attention.ready_for_review, vec!["r-ok"]);
        assert_eq!(attention.crashed, vec!["crashed"]);
        assert_eq!(attention.dock_badge_label.as_deref(), Some("3"));

        let ordered = needs_you_ordered(&sessions, &ci_needs_you);
        let ids: Vec<&str> = ordered.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, vec!["w-old", "r-ci", "crashed", "w-new"]);
    }

    #[test]
    fn board_view_renders_columns_cards_and_context_menu() {
        let mut s = fixture_state();
        s.destination = Destination::AllSessions;
        s.presentation = Presentation::Board;
        let first_id = s.sessions[0].id.clone();
        s.board.context_menu = Some(BoardContextMenu {
            session_id: first_id.clone(),
            pointer: [120.0, 120.0],
        });

        let mut rt = rune::Runtime::new(
            s,
            |s, _| view(s),
            (1280.0, 820.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(rt.find("board-view").is_some());
        assert!(rt.find("board-column-working").is_some());
        assert!(rt.find("board-column-waiting").is_some());
        assert!(rt.find("board-column-ready-for-review").is_some());
        assert!(rt.find("board-column-crashed").is_some());
        assert!(rt.find(&format!("board-card-{first_id}")).is_some());
        assert!(rt.find("board-context-menu").is_some());
        assert!(rt.find("board-menu-open").is_some());
        assert!(rt.find("board-menu-restart").is_some());
        assert!(rt.find("board-menu-delete").is_some());
    }

    #[test]
    fn pointer_drag_does_not_change_session_status() {
        let mut s = fixture_state();
        s.destination = Destination::AllSessions;
        s.presentation = Presentation::Board;
        let crashed_id = s
            .sessions
            .iter()
            .find(|row| row.status == Some(SessionStatus::Crashed))
            .unwrap()
            .id
            .clone();

        let mut rt = rune::Runtime::new(
            s,
            |s, _| view(s),
            (1280.0, 820.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);

        let card_pos = rt.find(&format!("board-card-{crashed_id}")).unwrap();
        let ready_col_pos = rt.find("board-column-ready-for-review").unwrap();
        let working_col_pos = rt.find("board-column-working").unwrap();

        // Drag Crashed -> Ready for Review (illegal): must stay Crashed.
        rt.pointer_down(card_pos.0, card_pos.1);
        rt.pointer_move(ready_col_pos.0, ready_col_pos.1);
        rt.pointer_up(ready_col_pos.0, ready_col_pos.1);
        rt.frame(2.0 / 60.0);
        assert_eq!(
            rt.state
                .sessions
                .iter()
                .find(|row| row.id == crashed_id)
                .unwrap()
                .status,
            Some(SessionStatus::Crashed)
        );

        // A cross-column drop must not change session status.
        let card_pos = rt.find(&format!("board-card-{crashed_id}")).unwrap();
        rt.pointer_down(card_pos.0, card_pos.1);
        rt.pointer_move(working_col_pos.0, working_col_pos.1);
        rt.pointer_up(working_col_pos.0, working_col_pos.1);
        rt.frame(3.0 / 60.0);
        assert_eq!(
            rt.state
                .sessions
                .iter()
                .find(|row| row.id == crashed_id)
                .unwrap()
                .status,
            Some(SessionStatus::Crashed)
        );
    }

    #[test]
    fn reorder_persists_order_without_changing_status() {
        let mut state = fixture_state();
        state.destination = Destination::AllSessions;
        let ids: Vec<_> = lane_sessions(&state, SessionStatus::Working)
            .iter()
            .take(2)
            .map(|session| session.id.clone())
            .collect();
        assert_eq!(ids.len(), 2);
        state
            .board
            .card_rects
            .insert(ids[0].clone(), [0.0, 0.0, 200.0, 100.0]);
        reorder(&mut state, &ids[1], SessionStatus::Working, 0.0);
        let reordered: Vec<_> = lane_sessions(&state, SessionStatus::Working)
            .iter()
            .take(2)
            .map(|session| session.id.clone())
            .collect();
        assert_eq!(reordered, vec![ids[1].clone(), ids[0].clone()]);
    }
}
