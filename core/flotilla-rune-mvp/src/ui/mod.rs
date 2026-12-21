pub(crate) mod board;
pub(crate) mod create;
pub(crate) mod grid;
mod handoff;
mod markdown;
pub(crate) mod home;
pub(crate) mod inspector;
pub(crate) mod inspector_branches;
pub(crate) mod inspector_checks;
pub(crate) mod inspector_log;
pub(crate) mod monaco;
pub(crate) mod onboarding;
pub(crate) mod palette;
pub(crate) mod project_files;
pub(crate) mod project_git;
pub(crate) mod project_issues;
pub(crate) mod project_identity;
pub(crate) mod screenshots;
pub(crate) mod project_knowledge;
pub(crate) mod project_overview;
pub(crate) mod review;
mod session;
pub(crate) mod settings;
pub(crate) mod shell;
pub(crate) mod models;
pub(crate) mod tools;
pub(crate) mod sidebar;

use crate::{AppState, Confirmation, Destination, Request};
use flotilla_core::{
    domain::{AgentKind, SessionStatus},
    git::GitDiffStat,
    present::status::{present_status, StatusColor},
    store::CoreSessionRecord,
};
use flotilla_rune_mvp::theme::{self, borders, colors::dark, layout, radii, spacing};
use rune::{col, el, row, text_input, Cx, El, Image, ImageCache, TextEdit, Waker};
use settings::color;
use std::collections::HashMap;

pub(crate) struct Assets {
    logos: HashMap<AgentKind, Image>,
    icons: HashMap<&'static str, Image>,
    large: HashMap<&'static str, Image>,
    pub(crate) cache: std::sync::Arc<ImageCache>,
}
impl Assets {
    pub fn new(waker: Waker) -> Self {
        let cache = std::sync::Arc::new(ImageCache::new(waker));
        let logos = [
            (
                AgentKind::ClaudeCode,
                include_bytes!("../../assets/Claude.png").as_slice(),
            ),
            (
                AgentKind::CodexCli,
                include_bytes!("../../assets/Codex.png").as_slice(),
            ),
            (
                AgentKind::OpenCode,
                include_bytes!("../../assets/OpenCode.png").as_slice(),
            ),
            (
                AgentKind::Antigravity,
                include_bytes!("../../assets/Antigravity.png").as_slice(),
            ),
            (
                AgentKind::CursorAgent,
                include_bytes!("../../assets/Cursor.png").as_slice(),
            ),
        ]
        .into_iter()
        .map(|(agent, bytes)| (agent, cache.load(bytes)))
        .collect();
        macro_rules! icon {
            ($name:literal) => {
                (
                    $name,
                    include_bytes!(concat!("../../assets/lucide/", $name, ".svg")).as_slice(),
                )
            };
        }
        let mut icons: HashMap<&'static str, Image> = [
            icon!("arrow-up"),
            icon!("x"),
            icon!("check"),
            icon!("chevron-right"),
            icon!("chevron-down"),
            icon!("play"),
            icon!("square"),
            icon!("trash-2"),
            icon!("settings"),
            icon!("search"),
            icon!("plus"),
            icon!("folder"),
            icon!("panel-right"),
            icon!("rotate-ccw"),
            icon!("plug"),
            icon!("home"),
            icon!("git"),
            icon!("issues"),
            icon!("skills"),
            icon!("rules"),
            icon!("grid"),
            icon!("board"),
            icon!("command"),
            icon!("coffee"),
            icon!("panel-left"),
            icon!("chevron-left"),
            icon!("terminal"),
            icon!("alert-triangle"),
            icon!("hand"),
            icon!("circle-check"),
            icon!("scissors"),
            icon!("scan"),
            icon!("flame"),
            icon!("sun"),
            icon!("clock"),
            icon!("shield"),
            icon!("grid-3x3"),
            icon!("activity"),
            icon!("chart-pie"),
            icon!("trending-up"),
            icon!("minus"),
            icon!("sliders-horizontal"),
            icon!("move-diagonal-2"),
            icon!("folder-search"),
            icon!("layout-grid"),
            icon!("pencil"),
            icon!("globe"),
            icon!("app-window"),
            icon!("layers"),
            icon!("git-branch"),
            icon!("file-search"),
            icon!("git-commit-horizontal"),
            icon!("file"),
            icon!("hash"),
            icon!("arrow-up-down"),
            icon!("palette"),
            icon!("bell"),
            icon!("cpu"),
            icon!("users"),
            icon!("circle-arrow-down"),
            icon!("lock-open"),
            icon!("message-circle-question"),
            icon!("clipboard-list"),
            icon!("octagon-x"),
            icon!("circle-alert"),
            icon!("circle-dashed"),
            icon!("folder-plus"),
            icon!("paperclip"),
            icon!("wrench"),
            icon!("network"),
            icon!("history"),
            icon!("import"),
            icon!("square-arrow-out-up-right"),
            icon!("rotate-cw"),
            icon!("copy"),
            icon!("sparkles"),
            icon!("circle-plus"),
            icon!("circle-minus"),
            icon!("git-pull-request"),
            icon!("circle-arrow-up"),
            icon!("notebook-text"),
            icon!("cloud"),
            icon!("tag"),
            icon!("navigation"),
            icon!("arrow-up-right"),
            icon!("eye"),
            icon!("copy-plus"),
            icon!("copy-slash"),
            icon!("bell-ring"),
            icon!("arrow-left-right"),
            icon!("badge-check"),
            icon!("smartphone"),
            icon!("send"),
            icon!("circle-user"),
            icon!("lock"),
            icon!("circle-x"),
            icon!("ellipsis"),
            icon!("signal"),
            icon!("wifi"),
            icon!("battery-full"),
            icon!("file-text"),
            icon!("square-terminal"),
        ]
        .into_iter()
        .map(|(name, bytes)| (name, cache.svg(bytes, layout::sidebar::ICON_SIZE, 2.0)))
        .collect();
        // Onboarding's tool columns draw 30 pt glyphs; the sidebar size would blur.
        let large = [icon!("git-branch"), icon!("square-terminal"), icon!("badge-check")]
            .into_iter()
            .map(|(name, bytes)| (name, cache.svg(bytes, 32.0, 2.0)))
            .collect();
        icons.insert(
            "sailboat",
            cache.load(include_bytes!("../../assets/sailboat.fill.png").as_slice()),
        );
        Self { logos, icons, large, cache }
    }
}

fn graphic(image: Option<&Image>, size: f32) -> El {
    let shape = el().w(size).h(size);
    image.map_or_else(
        || el().w(size).h(size),
        |image| shape.pixels(image.pixels()),
    )
}

pub(crate) fn logo(s: &AppState, agent: AgentKind, size: f32) -> El {
    graphic(
        s.assets
            .as_ref()
            .and_then(|assets| assets.logos.get(&agent)),
        size,
    )
}

fn icon(s: &AppState, name: &str, size: f32) -> El {
    graphic(
        s.assets.as_ref().and_then(|assets| {
            (size > 20.0)
                .then(|| assets.large.get(name))
                .flatten()
                .or_else(|| assets.icons.get(name))
        }),
        size,
    )
    .pixels_tint(color(dark::text::SECONDARY))
}

fn text(value: impl Into<String>) -> El {
    rune::text(value)
        .font(theme::BODY)
        .color(color(dark::text::PRIMARY))
}

fn caption(value: impl Into<String>) -> El {
    text(value)
        .font(theme::CAPTION)
        .color(color(dark::text::SECONDARY))
}

fn button(key: impl Into<String>, label: &str) -> El {
    button_content(key, label).child(caption(label))
}

fn button_content(key: impl Into<String>, label: &str) -> El {
    row()
        .key(key)
        .label(label)
        .role("button")
        .focusable(true)
        .center_y()
        .gap(spacing::X_SMALL)
        .padding(spacing::X_SMALL)
        .radius(radii::SMALL)
        .fill(color(dark::surfaces::ELEVATED))
        .hover_fill(color(dark::stroke::SUBTLE))
        .focus_border(color(dark::accent::OCEAN))
}

/// Opens the menu of the pop-up button keyed `anchor`, as a Mac menu-style `Picker` does: the
/// option titled `current` is checked and laid over the button. `choose` gets the picked value.
fn pop_up<T: 'static>(
    tx: &mut rune::Tx,
    anchor: &str,
    options: Vec<(String, T)>,
    current: &str,
    choose: impl FnOnce(&mut AppState, T) + 'static,
) {
    if options.is_empty() {
        return;
    }
    let selected = options.iter().position(|(title, _)| title == current);
    let menu = rune::PopupMenu::picker(
        options.iter().enumerate().map(|(i, (title, _))| (i.to_string(), title.clone())),
        &selected.map(|i| i.to_string()).unwrap_or_default(),
    );
    tx.popup_menu(menu, anchor, move |s: &mut AppState, picked, _| {
        let index = picked.and_then(|id| id.parse::<usize>().ok());
        if let Some((_, value)) = index.and_then(|i| options.into_iter().nth(i)) {
            choose(s, value);
        }
    });
}

/// Where Rune has no native menus (Linux), it hands them to the app; this draws them under
/// their anchor. Esc goes through `on_key`, a click outside through the modal.
pub(crate) fn popup_menu(req: &rune::PopupMenuRequest) -> El {
    fn close(s: &mut AppState, tx: &mut rune::Tx, picked: Option<&str>) {
        s.popup_menu = None;
        tx.resolve_popup_menu(picked);
    }
    let mut items = col()
        .role("menu")
        .focus_group()
        .shrink()
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .gap(1.0);
    for entry in req.menu().entries() {
        items = match entry {
            rune::PopupEntry::Item(item) => {
                let id = item.id().to_owned();
                items.child(
                    row()
                        .key(format!("popup-menu-item-{id}"))
                        .label(item.title())
                        .role("menuitem")
                        .focusable(true)
                        .checked(item.is_checked())
                        .disabled(!item.is_enabled())
                        .w_full()
                        .px(spacing::SMALL)
                        .py(5.0)
                        .gap(spacing::X_SMALL)
                        .radius(radii::SMALL)
                        .hover_fill(color(dark::accent::OCEAN))
                        .focus_highlight(color(dark::accent::OCEAN))
                        .child(text(if item.is_checked() { "✓" } else { "" }).w(12.0))
                        .child(text(item.title()))
                        .on_press_tx(move |s: &mut AppState, tx| close(s, tx, Some(&id))),
                )
            }
            rune::PopupEntry::Separator => items.child(
                el().w_full().h(borders::HAIRLINE).my(3.0).fill(color(dark::stroke::SUBTLE)),
            ),
            _ => items,
        };
    }
    let menu = col()
        .key("popup-menu")
        .min_w(req.min_width())
        .min_h(0.0)
        .padding(spacing::X_SMALL)
        .radius(radii::MEDIUM)
        .fill(color(dark::surfaces::ELEVATED))
        .border(borders::THIN, color(dark::stroke::SUBTLE))
        .shadow(6.0, 18.0, rune::Color::BLACK.alpha(0.35))
        .child(items)
        .modal_tx(true, |s: &mut AppState, tx| close(s, tx, None));
    match req.anchor() {
        rune::PopupAnchor::Key(key) => menu
            .focus_return(key.clone())
            .anchored_fit(key.clone(), rune::Side::Bottom, rune::Align::Start, 4.0),
        _ => menu.pin(Some(req.point().x), Some(req.point().y), None, None),
    }
}

/// Track for a row of `segment`s, like a Mac segmented picker.
fn segmented() -> El {
    row()
        .center_y()
        .gap(2.0)
        .padding(2.0)
        .radius(radii::SMALL + 2.0)
        .fill(color(dark::surfaces::ELEVATED))
}

fn segment(key: impl Into<String>, label: &str, selected: bool) -> El {
    button_content(key, label)
        .checked(selected)
        .grow(1.0)
        .center()
        .py(3.0)
        .fill(if selected {
            color(dark::stroke::MEDIUM)
        } else {
            rune::Color::TRANSPARENT
        })
        .child(caption(label).color(color(if selected {
            dark::text::PRIMARY
        } else {
            dark::text::SECONDARY
        })))
}

/// Centered icon, title and message, like `ContentUnavailableView`.
fn unavailable(s: &AppState, glyph: &str, title: &str, message: &str) -> El {
    col()
        .label(title)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .padding(spacing::LARGE)
        .gap(spacing::SMALL)
        .child(icon(s, glyph, 28.0).pixels_tint(color(dark::text::MUTED)))
        .child(text(title).font(rune::TextStyle::new(15.0, 600.0).family(theme::BODY.family)))
        .child(caption(message).max_w(300.0).wrap())
}

fn icon_button(s: &AppState, key: &str, label: &str, name: &str) -> El {
    button_content(key, label)
        .child(icon(s, name, layout::sidebar::ICON_SIZE))
        .child(caption(label))
}

fn field(edit: &TextEdit, key: &'static str, label: &'static str) -> El {
    text_input(edit, theme::BODY)
        .key(key)
        .label(label)
        .w_full()
        .padding(spacing::SMALL)
        .fill(color(dark::surfaces::PANEL))
        .radius(radii::SMALL)
        .border(borders::THIN, color(dark::stroke::SUBTLE))
        .color(color(dark::text::PRIMARY))
        .placeholder(label, color(dark::text::SECONDARY))
}

fn status_ink(status: StatusColor) -> rune::Color {
    color(match status {
        StatusColor::Working => dark::status::WORKING,
        StatusColor::Waiting => dark::status::WAITING,
        StatusColor::Review => dark::status::REVIEW,
        StatusColor::Crashed => dark::status::CRASHED,
        StatusColor::Unstarted => dark::status::UNSTARTED,
    })
}

fn status_dot(session: &CoreSessionRecord, ink: rune::Color) -> El {
    let dot = layout::badge::STATUS_DOT_SIZE;
    let mut indicator = el().w(dot).h(dot).radius(dot / 2.0).fill(ink);
    if session.status == Some(SessionStatus::Working) {
        indicator = indicator.looping(rune::LoopSpec::opacity(
            f64::from(theme::motion::pulse::DURATION),
            0.0,
            0.5,
            1.0,
        ));
    }
    indicator
}

fn badge(session: &CoreSessionRecord, compact: bool) -> El {
    let status = present_status(session.status, session.waiting_reason);
    let ink = status_ink(status.color);
    let mut badge = row()
        .center_y()
        .gap(spacing::X_SMALL)
        .child(status_dot(session, ink))
        .child(caption(status.label).color(ink));
    if !compact {
        badge = badge
            .h(layout::badge::BADGE_HEIGHT)
            .padding(layout::badge::BADGE_PADDING)
            .radius(layout::badge::BADGE_HEIGHT / 2.0)
            .fill(ink.alpha(0.18));
    }
    badge
}

fn diff_badge(stat: Option<&GitDiffStat>) -> El {
    let mut badge = row().center_y().gap(spacing::X_SMALL);
    if let Some(stat) = stat {
        if stat.additions > 0 {
            badge = badge.child(
                caption(format!("+{}", stat.additions))
                    .font(theme::MONO_CAPTION)
                    .color(color(dark::diff::ADDED)),
            );
        }
        if stat.deletions > 0 {
            badge = badge.child(
                caption(format!("−{}", stat.deletions))
                    .font(theme::MONO_CAPTION)
                    .color(color(dark::diff::REMOVED)),
            );
        }
    }
    badge
}

pub(crate) fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    settings::apply_appearance(
        &s.settings.values.appearance,
        cx.system_dark(),
        s.fixture_appearance.as_ref(),
        s.fixture,
    );
    let mut root = col()
        .w_full()
        .h_full()
        .fill(color(dark::surfaces::CANVAS))
        .on_paste(|s: &mut AppState, text: &str, tx| {
            if monaco::paste(s, text, tx) {
                return;
            }
            if !s.creating
                && s.confirmation.is_none()
                && !s.palette.open
                && !s.settings.open
                && !s.review.open
                && s.handoff.is_none()
                && s.project_identity.is_none()
                && !s.screenshots.preview_open()
                && !s.onboarding.is_open()
            {
                if let Some(terminal) = s.focused_terminal(tx.focused()) {
                    terminal.paste(text);
                }
            }
        });
    let mut detail = row()
        .grow(1.0)
        .min_w(0.0)
        .w_full()
        .child(shell::destination(s, cx.is_reduced_motion()));
    if s.inspector_open && s.selected.is_some() {
        detail = detail.child(inspector::view(s));
    }
    let mut panes = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pl(layout::shell::RAIL_WIDTH);
    if s.navigator_visible {
        panes = panes.child(sidebar::view(s));
    }
    root = root
        .child(shell::global_bar(s))
        .child(
            panes.child(
                col()
                    .key("detail-column")
                    .grow(1.0)
                    .min_w(0.0)
                    .h_full()
                    .child(shell::banners(s))
                    .child(detail.min_h(0.0)),
            ),
        )
        .child(shell::rail(s));
    if s.onboarding.is_open() {
        // A sheet: no click-outside dismissal, Esc goes through the sheet's own key handler.
        root = root.child(
            col()
                .key("modal-backdrop")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(color(dark::surfaces::CANVAS).alpha(0.72))
                .center()
                .on_press(|_: &mut AppState| {})
                .child(onboarding::view(s, cx.is_reduced_motion()).modal_tx(false, |s: &mut AppState, _| onboarding::skip(s))),
        );
    } else if s.creating
        || s.confirmation.is_some()
        || s.palette.open
        || s.settings.open
        || s.review.open
        || s.session_actions.is_some()
        || s.home.grid.gallery_open()
        || s.project_identity.is_some()
        || s.screenshots.preview_open()
    {
        let modal = if s.settings.open {
            settings::view(s)
        } else if s.review.open {
            review::view(s)
        } else if s.session_actions.is_some() {
            session::actions(s)
        } else if s.project_identity.is_some() {
            project_identity::view(s)
        } else if s.screenshots.preview_open() {
            screenshots::preview(s)
        } else if s.home.grid.gallery_open() {
            home::widget_gallery(s, cx.is_reduced_motion())
        } else if s.creating {
            create::view(s)
        } else if s.palette.open {
            palette::view(s)
        } else {
            confirmation(s).role("dialog")
        };
        let modal = modal.modal_tx(
            s.creating
                || s.palette.open
                || s.settings.open
                || s.review.open
                || s.session_actions.is_some()
                || s.home.grid.gallery_open()
                || s.project_identity.is_some()
                || s.screenshots.preview_open(),
            AppState::dismiss_overlay,
        );
        root = root.child(
            col()
                .key("modal-backdrop")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(color(dark::surfaces::CANVAS).alpha(0.72))
                .center()
                .on_press(|_: &mut AppState| {})
                .child(modal),
        );
    } else if s.handoff.is_some() {
        // Mac anchors the handoff menu to the agent chip instead of a centered sheet.
        root = root.child(
            handoff::view(s)
                .anchored("session-handoff", rune::Side::Bottom, rune::Align::Start, 6.0)
                .modal_tx(true, AppState::dismiss_overlay),
        );
    }
    if let Some(req) = &s.popup_menu {
        root = root.child(popup_menu(req));
    }
    root
}

fn confirmation(s: &AppState) -> El {
    let cancel = |key| button(key, "Cancel").on_press_tx(AppState::dismiss_overlay);
    let panel = col()
        .w(layout::modal::WIDTH)
        .padding(spacing::X_LARGE)
        .gap(spacing::MEDIUM)
        .fill(color(dark::surfaces::ELEVATED))
        .radius(radii::LARGE)
        .border(borders::THIN, color(dark::stroke::SUBTLE));
    match s.confirmation.as_ref().unwrap() {
        Confirmation::ProjectFile { root, operation } => project_files::dialog(panel, s, root, operation),
        Confirmation::DiscardChange { target, path, untracked } => {
            let (target, path, untracked) = (target.clone(), path.clone(), *untracked);
            panel.key("discard-change-confirmation")
                .child(text(if untracked { "Delete untracked file?" } else { "Discard unstaged changes?" }))
                .child(caption(&path).wrap())
                .child(caption(if untracked {
                    "This permanently deletes the file."
                } else {
                    "The working file will be restored from the index. Staged changes will be kept."
                }).wrap())
                .child(row().justify_end().gap(spacing::SMALL)
                    .child(cancel("cancel-discard-change"))
                    .child(button("confirm-discard-change", if untracked { "Delete File" } else { "Discard Changes" })
                        .fill(color(dark::status::CRASHED).alpha(0.25))
                        .on_press_tx(move |s: &mut AppState, tx| {
                            s.dismiss_overlay(tx);
                            inspector::discard(s, &target, &path, untracked);
                        })))
        }
        Confirmation::ProjectDiscard { project_id, path, untracked } => {
            let (project_id, path, untracked) = (project_id.clone(), path.clone(), *untracked);
            panel.key("discard-change-confirmation")
                .child(text(format!("Discard changes to {path}?")).wrap())
                .child(caption(if untracked {
                    "This file will be deleted. This cannot be undone."
                } else {
                    "Local changes to this file will be lost. This cannot be undone."
                }).wrap())
                .child(row().justify_end().gap(spacing::SMALL)
                    .child(cancel("cancel-discard-change"))
                    .child(button("confirm-discard-change", "Discard")
                        .fill(color(dark::status::CRASHED).alpha(0.25))
                        .on_press_tx(move |s: &mut AppState, tx| {
                            s.dismiss_overlay(tx);
                            project_git::discard(s, &project_id, &path, untracked);
                        })))
        }
        Confirmation::RestartFresh(id) => {
            let id = id.clone();
            panel
                .key("restart-fresh-confirmation")
                .child(text("Start a fresh conversation? The running agent will stop.").wrap())
                .child(
                    row()
                        .gap(spacing::SMALL)
                        .justify_end()
                        .child(cancel("cancel-restart-fresh-session"))
                        .child(
                            button("confirm-restart-fresh-session", "Restart Fresh").on_press_tx(
                                move |s: &mut AppState, tx| {
                                    s.dismiss_overlay(tx);
                                    s.request(Request::Restart {
                                        id: id.clone(),
                                        fresh: true,
                                    });
                                },
                            ),
                        ),
                )
        }
        Confirmation::Delete(id) => {
            let has_worktree = s
                .sessions
                .iter()
                .any(|session| &session.id == id && session.worktree.is_some());
            let action = |key, label, remove_worktree, delete_branch| {
                let id = id.clone();
                button(key, label).on_press_tx(move |s: &mut AppState, tx| {
                    s.dismiss_overlay(tx);
                    s.request(Request::Delete {
                        id: id.clone(),
                        remove_worktree,
                        delete_branch,
                    });
                })
            };
            let git = &s.settings.values.git;
            let keep = action(
                "confirm-delete-session",
                "Delete session, keep files",
                false,
                false,
            );
            let mut buttons = col().gap(spacing::SMALL);
            if has_worktree {
                let worktree = action(
                    "confirm-delete-worktree",
                    if git.delete_branch_with_worktree {
                        "Delete session, worktree and branch"
                    } else {
                        "Delete session and worktree"
                    },
                    true,
                    git.delete_branch_with_worktree,
                );
                if git.worktree_on_session_delete
                    == flotilla_core::settings::CoreWorktreeOnSessionDelete::Remove
                {
                    buttons = buttons.child(worktree).child(keep);
                } else {
                    buttons = buttons.child(keep).child(worktree);
                }
            } else {
                buttons = buttons.child(keep);
            }
            panel
                .key("delete-confirmation")
                .child(text("Delete this session? Its agent will stop."))
                .child(buttons)
                .child(cancel("cancel-delete-session"))
        }
    }
}
