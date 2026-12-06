use super::*;
use flotilla_core::git::{FileDiff, Git};
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Scope {
    #[default]
    Branch,
    Uncommitted,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Mode {
    #[default]
    Inline,
    SideBySide,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Display {
    #[default]
    AllFiles,
    SingleFile,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReviewComment {
    pub(crate) path: String,
    pub(crate) line: Option<usize>,
    pub(crate) body: String,
}

struct DiffLoad {
    session_id: String,
    scope: Scope,
    branch: String,
    files: Result<Vec<FileDiff>, String>,
}

pub(crate) struct ReviewState {
    pub(crate) open: bool,
    pub(crate) session_id: Option<String>,
    pub(crate) repo_path: String,
    pub(crate) branch: String,
    pub(crate) scope: Scope,
    pub(crate) mode: Mode,
    pub(crate) display: Display,
    pub(crate) wrap_lines: bool,
    pub(crate) stale: bool,
    pub(crate) selected_file: Option<String>,
    pub(crate) viewed: HashSet<String>,
    pub(crate) files: Option<Result<Vec<FileDiff>, String>>,
    pub(crate) comments: Vec<ReviewComment>,
    pub(crate) comment_draft: Option<(String, Option<usize>, TextEdit)>,
    pub(crate) send_sheet_open: bool,
    load_rx: Option<Receiver<DiffLoad>>,
}

impl Default for ReviewState {
    fn default() -> Self {
        Self {
            open: false,
            session_id: None,
            repo_path: String::new(),
            branch: String::new(),
            scope: Scope::Branch,
            mode: Mode::Inline,
            display: Display::AllFiles,
            wrap_lines: false,
            stale: false,
            selected_file: None,
            viewed: HashSet::new(),
            files: None,
            comments: Vec::new(),
            comment_draft: None,
            send_sheet_open: false,
            load_rx: None,
        }
    }
}

impl ReviewState {
    pub(crate) fn compile_prompt(&self) -> String {
        let mut out = String::from("Please address the following code review comments:\n\n");
        for (idx, comment) in self.comments.iter().enumerate() {
            if let Some(line) = comment.line {
                out.push_str(&format!("{}. `{}` (line {}): {}\n", idx + 1, comment.path, line, comment.body));
            } else {
                out.push_str(&format!("{}. `{}`: {}\n", idx + 1, comment.path, comment.body));
            }
        }
        out
    }
}

pub(crate) fn can_open(s: &AppState, session_id: &str) -> bool {
    s.sessions.iter().any(|row| {
        row.id == session_id && row.status == Some(SessionStatus::ReadyForReview)
    })
}

pub(crate) fn open(s: &mut AppState, session_id: &str, tx: &mut rune::Tx) {
    let Some(session) = s.sessions.iter().find(|row| row.id == session_id).cloned() else {
        return;
    };
    if session.status != Some(SessionStatus::ReadyForReview) {
        return;
    }
    s.remember_overlay_focus(tx);
    let switching = s.review.session_id.as_deref() != Some(session_id);
    s.review.open = true;
    s.review.session_id = Some(session.id.clone());
    s.review.repo_path = session.working_directory.clone();
    s.review.branch = session
        .worktree
        .as_ref()
        .map_or_else(|| "HEAD".into(), |w| w.branch_name.clone());
    s.review.stale = false;
    s.review.send_sheet_open = false;
    s.review.comment_draft = None;
    if switching {
        s.review.comments.clear();
        s.review.viewed.clear();
        s.review.selected_file = None;
    }
    tx.focus("review-close", true);
    refresh(s);
}

pub(crate) fn sync_session_status(s: &mut AppState) {
    if !s.review.open {
        return;
    }
    let Some(ref id) = s.review.session_id else {
        return;
    };
    if !can_open(s, id) {
        s.review.stale = true;
    }
}

pub(crate) fn refresh(s: &mut AppState) {
    if s.fixture || !s.review.open {
        return;
    }
    let Some(session_id) = s.review.session_id.clone() else {
        return;
    };
    let repo_path = s.review.repo_path.clone();
    let scope = s.review.scope;
    let (tx, rx) = mpsc::channel();
    s.review.load_rx = Some(rx);
    thread::spawn(move || {
        let git = Git::new(None, HashMap::new());
        let branch = git
            .current_branch(repo_path.clone())
            .unwrap_or_else(|_| "HEAD".into());
        let files = match scope {
            Scope::Uncommitted => git
                .diff(repo_path.clone(), false)
                .and_then(|mut unstaged| {
                    let staged = git.diff(repo_path.clone(), true)?;
                    unstaged.extend(staged);
                    Ok(unstaged)
                })
                .map_err(|e| e.to_string()),
            Scope::Branch => git
                .diff(repo_path.clone(), false)
                .and_then(|mut unstaged| {
                    let staged = git.diff(repo_path.clone(), true)?;
                    unstaged.extend(staged);
                    Ok(unstaged)
                })
                .map_err(|e| e.to_string()),
        };
        let _ = tx.send(DiffLoad {
            session_id,
            scope,
            branch,
            files,
        });
    });
}

pub(crate) fn poll(s: &mut AppState) -> bool {
    let Some(rx) = &s.review.load_rx else {
        return false;
    };
    match rx.try_recv() {
        Ok(load) => {
            s.review.load_rx = None;
            if s.review.session_id.as_deref() == Some(&load.session_id)
                && s.review.scope == load.scope
            {
                s.review.branch = load.branch;
                if let Ok(ref files) = load.files {
                    if s.review.selected_file.is_none() {
                        s.review.selected_file = files.first().map(|f| f.path.clone());
                    }
                }
                s.review.files = Some(load.files);
                return true;
            }
            false
        }
        Err(TryRecvError::Disconnected) => {
            s.review.load_rx = None;
            false
        }
        Err(TryRecvError::Empty) => false,
    }
}

pub(super) fn view(s: &AppState) -> El {
    let r = &s.review;
    let header = row()
        .w_full()
        .h(46.0)
        .px(spacing::MEDIUM)
        .center_y()
        .gap(spacing::SMALL)
        .fill(color(dark::surfaces::PANEL))
        .border_sides([0.0, 0.0, borders::THIN, 0.0], color(dark::stroke::SUBTLE))
        .child(text("Session Review").font(theme::LABEL))
        .child(caption(&r.branch).font(theme::MONO_CAPTION))
        .child(
            button("review-scope-branch", "Branch")
                .checked(r.scope == Scope::Branch)
                .on_press(|s: &mut AppState| {
                    s.review.scope = Scope::Branch;
                    refresh(s);
                }),
        )
        .child(
            button("review-scope-uncommitted", "Uncommitted")
                .checked(r.scope == Scope::Uncommitted)
                .on_press(|s: &mut AppState| {
                    s.review.scope = Scope::Uncommitted;
                    refresh(s);
                }),
        )
        .child(
            button("review-mode-inline", "Inline")
                .checked(r.mode == Mode::Inline)
                .on_press(|s: &mut AppState| s.review.mode = Mode::Inline),
        )
        .child(
            button("review-mode-side-by-side", "Side-by-side")
                .checked(r.mode == Mode::SideBySide)
                .on_press(|s: &mut AppState| s.review.mode = Mode::SideBySide),
        )
        .child(
            button("review-display-all", "All Files")
                .checked(r.display == Display::AllFiles)
                .on_press(|s: &mut AppState| s.review.display = Display::AllFiles),
        )
        .child(
            button("review-display-single", "Single File")
                .checked(r.display == Display::SingleFile)
                .on_press(|s: &mut AppState| s.review.display = Display::SingleFile),
        )
        .child(
            button("review-wrap-lines", "Wrap")
                .checked(r.wrap_lines)
                .on_press(|s: &mut AppState| s.review.wrap_lines = !s.review.wrap_lines),
        )
        .child(el().grow(1.0))
        .child(button("review-refresh", "Refresh").on_press(refresh))
        .child(
            button("review-send", &format!("Send ({})", r.comments.len()))
                .disabled(r.comments.is_empty())
                .on_press(|s: &mut AppState| s.review.send_sheet_open = true),
        )
        .child(
            button("review-close", "Close")
                .on_press_tx(AppState::dismiss_overlay),
        );

    let mut modal = col()
        .key("review-window")
        .w(1040.0)
        .max_w(1160.0)
        .h(680.0)
        .max_h(760.0)
        .fill(color(dark::surfaces::CANVAS))
        .radius(radii::LARGE)
        .border(borders::THIN, color(dark::stroke::MEDIUM))
        .on_press(|_: &mut AppState| {})
        .child(header);

    if r.stale {
        modal = modal.child(
            row()
                .key("review-stale-banner")
                .w_full()
                .px(spacing::MEDIUM)
                .py(spacing::X_SMALL)
                .fill(color(dark::surfaces::ELEVATED))
                .child(caption("Session is no longer Ready for Review. Refresh manually to reload.")),
        );
    }

    let body = match &r.files {
        None => col()
            .grow(1.0)
            .center()
            .child(caption("Loading review diff…")),
        Some(Err(err)) => col()
            .grow(1.0)
            .center()
            .padding(spacing::MEDIUM)
            .child(caption(format!("Git error: {err}"))),
        Some(Ok(files)) if files.is_empty() => col()
            .grow(1.0)
            .center()
            .child(text("No Changes to Review"))
            .child(caption("Switch scope or refresh after new edits.")),
        Some(Ok(files)) => {
            let mut file_list = col()
                .key("review-file-list")
                .w(260.0)
                .h_full()
                .border_sides([0.0, borders::THIN, 0.0, 0.0], color(dark::stroke::SUBTLE))
                .scroll(rune::ScrollSpec::default());
            for file in files {
                let path = file.path.clone();
                let selected = r.selected_file.as_deref() == Some(&path);
                let viewed = r.viewed.contains(&path);
                let p_select = path.clone();
                let p_view = path.clone();
                file_list = file_list.child(
                    row()
                        .key(format!("review-file-{path}"))
                        .w_full()
                        .px(spacing::SMALL)
                        .py(6.0)
                        .gap(spacing::X_SMALL)
                        .center_y()
                        .fill(color(if selected {
                            dark::surfaces::ELEVATED
                        } else {
                            dark::surfaces::CANVAS
                        }))
                        .child(
                            button(format!("review-viewed-{path}"), if viewed { "✓" } else { "○" })
                                .on_press(move |s: &mut AppState| {
                                    if !s.review.viewed.remove(&p_view) {
                                        s.review.viewed.insert(p_view.clone());
                                    }
                                }),
                        )
                        .child(
                            button(format!("review-select-{path}"), &path)
                                .grow(1.0)
                                .on_press(move |s: &mut AppState| {
                                    s.review.selected_file = Some(p_select.clone());
                                }),
                        ),
                );
            }

            let mut diff_pane = col()
                .key("review-diff-pane")
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .padding(spacing::MEDIUM)
                .gap(spacing::MEDIUM)
                .scroll(rune::ScrollSpec::default());
            for file in files {
                if r.display == Display::SingleFile
                    && r.selected_file.as_deref() != Some(&file.path)
                {
                    continue;
                }
                let path = file.path.clone();
                let p_comment = path.clone();
                let mut section = col()
                    .key(format!("review-section-{path}"))
                    .w_full()
                    .gap(spacing::SMALL)
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .gap(spacing::SMALL)
                            .child(text(&path).font(theme::LABEL).grow(1.0))
                            .child(
                                button(format!("review-comment-on-{path}"), "Comment")
                                    .on_press(move |s: &mut AppState| {
                                        s.review.comment_draft =
                                            Some((p_comment.clone(), None, TextEdit::new("")));
                                    }),
                            ),
                    )
                    .child(super::inspector::diff_file(file, None));

                for comment in r.comments.iter().filter(|c| c.path == path) {
                    section = section.child(
                        row()
                            .w_full()
                            .padding(spacing::SMALL)
                            .fill(color(dark::surfaces::ELEVATED))
                            .radius(radii::SMALL)
                            .child(caption(&comment.body).wrap()),
                    );
                }

                if let Some((draft_path, _, edit)) = &r.comment_draft {
                    if draft_path == &path {
                        section = section.child(
                            col()
                                .w_full()
                                .gap(spacing::X_SMALL)
                                .padding(spacing::SMALL)
                                .fill(color(dark::surfaces::PANEL))
                                .radius(radii::SMALL)
                                .child(
                                    text_input(edit, theme::BODY)
                                        .placeholder("Add review comment…", color(dark::text::MUTED))
                                        .key("review-comment-editor")
                                        .w_full()
                                        .padding(spacing::SMALL)
                                        .fill(color(dark::surfaces::ELEVATED))
                                        .radius(radii::SMALL)
                                        .on_edit(|s: &mut AppState| {
                                            &mut s
                                                .review
                                                .comment_draft
                                                .as_mut()
                                                .expect("comment_draft exists when editing")
                                                .2
                                        }),
                                )
                                .child(
                                    row()
                                        .gap(spacing::SMALL)
                                        .child(
                                            button("review-comment-submit", "Add Comment")
                                                .disabled(edit.text.trim().is_empty())
                                                .on_press(|s: &mut AppState| {
                                                    if let Some((path, line, edit)) =
                                                        s.review.comment_draft.take()
                                                    {
                                                        let body = edit.text.trim().to_owned();
                                                        if !body.is_empty() {
                                                            s.review.comments.push(ReviewComment {
                                                                path,
                                                                line,
                                                                body,
                                                            });
                                                        }
                                                    }
                                                }),
                                        )
                                        .child(
                                            button("review-comment-cancel", "Cancel").on_press(
                                                |s: &mut AppState| s.review.comment_draft = None,
                                            ),
                                        ),
                                ),
                        );
                    }
                }
                diff_pane = diff_pane.child(section);
            }

            row()
                .grow(1.0)
                .min_h(0.0)
                .w_full()
                .child(file_list)
                .child(diff_pane)
        }
    };

    modal = modal.child(body);

    if r.send_sheet_open {
        let prompt = r.compile_prompt();
        let mut sheet = col()
            .key("review-send-sheet")
            .w_full()
            .padding(spacing::MEDIUM)
            .gap(spacing::SMALL)
            .fill(color(dark::surfaces::PANEL))
            .border_sides([borders::THIN, 0.0, 0.0, 0.0], color(dark::stroke::MEDIUM))
            .child(
                row()
                    .w_full()
                    .center_y()
                    .child(text("Deliver Review Comments").font(theme::LABEL).grow(1.0))
                    .child(
                        button("review-send-cancel", "Cancel")
                            .on_press(|s: &mut AppState| s.review.send_sheet_open = false),
                    ),
            );
        for session in &s.sessions {
            if !s.live.contains(&session.id) {
                continue;
            }
            let target_id = session.id.clone();
            let text_payload = prompt.clone();
            sheet = sheet.child(
                button(
                    format!("review-send-destination-{}", session.id),
                    &format!("Send to {}", session.title),
                )
                .on_press_tx(move |s: &mut AppState, tx| {
                    s.request(Request::DeliverReview {
                        id: target_id.clone(),
                        text: text_payload.clone(),
                    });
                    s.review.comments.clear();
                    s.review.send_sheet_open = false;
                    s.dismiss_overlay(tx);
                }),
            );
        }
        modal = modal.child(sheet);
    }

    modal
}
