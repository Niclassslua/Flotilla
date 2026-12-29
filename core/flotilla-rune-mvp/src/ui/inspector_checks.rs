use super::*;
use flotilla_core::ci::{
    self, CheckState, CiStatus, Fixture, LocalTip, LogId, PollProblem, Snapshot, Verdict,
};
use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Instant,
};

#[derive(Default)]
pub(crate) struct Checks {
    pub(crate) fixture: Option<Fixture>,
    entries: HashMap<String, Entry>,
}

#[derive(Clone, PartialEq, Eq)]
struct Target {
    path: String,
    branch: String,
}

impl Target {
    fn for_session(session: &CoreSessionRecord) -> Option<Self> {
        let worktree = session.worktree.as_ref()?;
        (!session.is_unreadable && !worktree.branch_name.is_empty()).then(|| Self {
            path: worktree.worktree_path.clone(),
            branch: worktree.branch_name.clone(),
        })
    }
}

struct Entry {
    target: Target,
    snapshot: Snapshot,
    poll: Option<Receiver<PollResult>>,
    logs: HashMap<LogId, Log>,
    expanded: Option<LogId>,
    fix_preview: Option<(String, TextEdit)>,
    sending: Option<String>,
    fixing: bool,
    awaiting: bool,
    send_error: Option<String>,
    /// Check name of a blocking failure that appeared since the last poll, for notification.
    new_failure: Option<String>,
    polled: bool,
}

struct PollResult {
    tip: Option<Option<LocalTip>>,
    status: Option<Result<Option<CiStatus>, PollProblem>>,
}

enum Log {
    Loading(Receiver<Result<String, PollProblem>>),
    Ready(Result<String, PollProblem>),
}

impl Entry {
    fn new(target: Target, snapshot: Snapshot) -> Self {
        Self {
            target,
            snapshot,
            poll: None,
            logs: HashMap::new(),
            expanded: None,
            fix_preview: None,
            sending: None,
            fixing: false,
            awaiting: false,
            send_error: None,
            new_failure: None,
            polled: false,
        }
    }

    fn collect(&mut self, now: Instant) -> bool {
        let mut changed = false;
        match self.poll.as_ref().map(Receiver::try_recv) {
            Some(Ok(result)) => {
                self.poll = None;
                let before = self.snapshot.clone();
                let commit = before.status().map(|status| status.commit.as_str());
                if let Some(tip) = result.tip {
                    self.snapshot.record_tip(tip, now);
                }
                if let Some(status) = result.status {
                    self.snapshot.record_poll(status, now);
                }
                if commit != self.snapshot.status().map(|status| status.commit.as_str()) {
                    self.expanded = None;
                    self.fix_preview = None;
                    self.logs.clear();
                    self.send_error = None;
                }
                if let Some(current) = self.snapshot.status() {
                    if self.polled && is_new_failure(before.status(), current) {
                        self.new_failure = first_blocking_failure(current);
                    }
                }
                self.polled = true;
                changed |= self.snapshot != before;
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.poll = None;
                self.snapshot.record_poll(
                    Err(PollProblem::Other("CI worker stopped unexpectedly".into())),
                    now,
                );
                changed = true;
            }
            _ => {}
        }
        for log in self.logs.values_mut() {
            if let Log::Loading(rx) = log {
                let result = match rx.try_recv() {
                    Ok(result) => result,
                    Err(TryRecvError::Empty) => continue,
                    Err(TryRecvError::Disconnected) => {
                        Err(PollProblem::Other("Log worker stopped unexpectedly".into()))
                    }
                };
                *log = Log::Ready(result);
                changed = true;
            }
        }
        changed
    }

    fn start_poll(&mut self, now: Instant) {
        let target = self.target.clone();
        let mut snapshot = self.snapshot.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let tip = snapshot.probe_due(now).then(|| ci::local_tip(&target.path));
            if let Some(tip) = &tip {
                snapshot.record_tip(tip.clone(), now);
            }
            let status = snapshot.poll_due(now).then(|| {
                let sha = snapshot.tip.as_ref().map_or("", |tip| tip.sha.as_str());
                ci::ci_status(&target.path, &target.branch, sha)
            });
            let _ = tx.send(PollResult { tip, status });
        });
        self.poll = Some(rx);
    }
}

/// The app's tick projects attention from the same snapshots used by the drawer and badges.
pub(crate) fn poll(s: &mut AppState) -> bool {
    let now = Instant::now();
    let mut changed = false;
    s.checks.entries.retain(|id, entry| {
        let keep = s
            .sessions
            .iter()
            .find(|session| &session.id == id)
            .and_then(Target::for_session)
            .as_ref()
            == Some(&entry.target);
        changed |= !keep;
        keep
    });
    let selected = s.selected.as_deref();
    for session in &s.sessions {
        let Some(target) = Target::for_session(session) else {
            continue;
        };
        let seeded = s
            .checks
            .fixture
            .filter(|_| Some(session.id.as_str()) == selected);
        if s.fixture && seeded.is_none() {
            continue;
        }
        s.checks
            .entries
            .entry(session.id.clone())
            .or_insert_with(|| {
                changed = true;
                let mut snapshot =
                    seeded.map_or_else(Snapshot::default, |fixture| fixture.snapshot(now));
                if !s.fixture && s.ready {
                    snapshot.restore_dismissal(
                        std::path::Path::new(&s.service.tmux.support_dir),
                        &session.id,
                    );
                }
                Entry::new(target, snapshot)
            });
    }

    let mut due = Vec::new();
    let mut in_flight = 0;
    let mut attention = std::collections::HashSet::new();
    for session in &s.sessions {
        let Some(entry) = s.checks.entries.get_mut(&session.id) else {
            continue;
        };
        // Follows the Settings toggle live, not just for entries created after it.
        let show_early = s.settings.values.git.show_ci_before_session_commits;
        changed |= entry.snapshot.show_before_first_commit != show_early;
        entry.snapshot.show_before_first_commit = show_early;
        changed |= entry.collect(now);
        if let Some(check) = entry.new_failure.take() {
            let prefs = &s.settings.values.notifications;
            if prefs.ci_failed_enabled && crate::desktop::should_deliver(prefs, s.window_active) {
                crate::desktop::notify("CI Failed", &format!("{check} failed on {}.", session.title));
            }
        }
        let fixing = entry.snapshot.fixing(session.status, now);
        let awaiting = entry.snapshot.awaiting_ci(now);
        changed |= entry.fixing != fixing || entry.awaiting != awaiting;
        entry.fixing = fixing;
        entry.awaiting = awaiting;
        if entry.snapshot.needs_you(session.status, now) {
            attention.insert(session.id.clone());
        }
        if entry.poll.is_some() {
            in_flight += 1;
        } else if s.ready
            && !s.fixture
            && (entry.snapshot.probe_due(now) || entry.snapshot.poll_due(now))
        {
            due.push(&session.id);
        }
    }
    for id in due.into_iter().take(4usize.saturating_sub(in_flight)) {
        s.checks.entries.get_mut(id).unwrap().start_poll(now);
        changed = true;
    }
    changed |= attention != s.ci_needs_you;
    s.ci_needs_you = attention;
    changed
}

/// Like Mac `CIStatusStore.isNewFailure`: needs a baseline, so launching never replays old failures.
fn is_new_failure(previous: Option<&CiStatus>, current: &CiStatus) -> bool {
    current.actionable()
        && current.blocking_failure()
        && previous.is_none_or(|previous| {
            !previous.blocking_failure() || previous.commit != current.commit
        })
}

fn first_blocking_failure(status: &CiStatus) -> Option<String> {
    status
        .checks
        .iter()
        .find(|check| check.state == CheckState::Failing && check.required != Some(false))
        .map(|check| check.name.clone())
}

pub(crate) fn delivered(s: &mut AppState, id: &str, error: Option<String>) {
    if let Some(entry) = s.checks.entries.get_mut(id) {
        if let Some(commit) = entry.sending.take() {
            if error.is_none() {
                entry.snapshot.start_fix(commit, Instant::now());
            }
            entry.send_error = error;
        }
    }
}

fn current_entry<'a>(s: &'a mut AppState, id: &str, commit: &str) -> Option<&'a mut Entry> {
    if s.selected.as_deref() != Some(id)
        || !s.inspector_open
        || s.inspector_tab != super::inspector::Tab::Checks
    {
        return None;
    }
    let entry = s.checks.entries.get_mut(id)?;
    (entry.snapshot.status()?.commit == commit).then_some(entry)
}

fn open_fix_preview(s: &mut AppState, id: &str, commit: &str) {
    let fixture = s.fixture;
    let live = s.live.contains(id);
    let status = s
        .sessions
        .iter()
        .find(|session| session.id == id)
        .and_then(|session| session.status);
    if !s.ready || s.busy || (!fixture && !live) {
        return;
    }
    let Some(entry) = current_entry(s, id, commit) else {
        return;
    };
    if entry.sending.is_some() || entry.snapshot.fixing(status, Instant::now()) {
        return;
    }
    let Some(prompt) = entry.snapshot.status().and_then(|result| {
        result.fix_prompt(&entry.target.branch, |log| match entry.logs.get(&log) {
            Some(Log::Ready(Ok(text))) => Some(text.clone()),
            _ => None,
        })
    }) else {
        return;
    };
    entry.send_error = None;
    entry.fix_preview = Some((commit.into(), TextEdit::new(prompt)));
}

fn send_fix_preview(s: &mut AppState, id: &str, commit: &str) {
    let fixture = s.fixture;
    let live = s.live.contains(id);
    let status = s
        .sessions
        .iter()
        .find(|session| session.id == id)
        .and_then(|session| session.status);
    if !s.ready || s.busy || (!fixture && !live) {
        return;
    }
    let Some(entry) = current_entry(s, id, commit) else {
        return;
    };
    if entry.sending.is_some() || entry.snapshot.fixing(status, Instant::now()) {
        return;
    }
    let Some(prompt) = entry
        .fix_preview
        .as_ref()
        .filter(|(c, edit)| c == commit && !edit.text.trim().is_empty())
        .map(|(_, edit)| edit.text.clone())
    else {
        return;
    };
    entry.fix_preview = None;
    entry.send_error = None;
    if fixture {
        entry.snapshot.start_fix(commit.into(), Instant::now());
        return;
    }
    match s.service.send(Request::DeliverCiFix {
        id: id.into(),
        text: prompt,
    }) {
        Ok(()) => {
            s.busy = true;
            s.checks.entries.get_mut(id).unwrap().sending = Some(commit.into());
        }
        Err(error) => s.checks.entries.get_mut(id).unwrap().send_error = Some(error),
    }
}

fn dismiss(s: &mut AppState, id: &str, commit: &str) {
    let support = (!s.fixture).then(|| std::path::PathBuf::from(&s.service.tmux.support_dir));
    let Some(entry) = current_entry(s, id, commit) else {
        return;
    };
    let mut snapshot = entry.snapshot.clone();
    snapshot.dismiss(commit);
    if let Some(support) = support {
        if let Err(error) = snapshot.save_dismissal(&support, id) {
            entry.send_error = Some(format!("Couldn’t save the dismissal: {error}"));
            return;
        }
    }
    entry.send_error = None;
    entry.snapshot = snapshot;
}

fn toggle_log(s: &mut AppState, id: &str, commit: &str, log: LogId) {
    let fixture = s.fixture;
    let Some(entry) = current_entry(s, id, commit) else {
        return;
    };
    if entry.expanded == Some(log) {
        entry.expanded = None;
        return;
    }
    entry.expanded = Some(log);
    if matches!(
        entry.logs.get(&log),
        Some(Log::Loading(_) | Log::Ready(Ok(_)))
    ) {
        return;
    }
    let value = if fixture {
        Log::Ready(Ok(
            "error: expected the build to produce a release binary".into()
        ))
    } else {
        let path = entry.target.path.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(ci::check_log_excerpt(&path, log));
        });
        Log::Loading(rx)
    };
    entry.logs.insert(log, value);
}

fn verdict_color(verdict: Verdict) -> rune::Color {
    color(match verdict {
        Verdict::Failing | Verdict::Conflict => dark::status::CRASHED,
        Verdict::Running => dark::status::WAITING,
        Verdict::Passing | Verdict::CommitPassing | Verdict::ReadyToMerge => dark::diff::ADDED,
        _ => dark::text::SECONDARY,
    })
}

fn badge_label(snapshot: &Snapshot) -> String {
    let suffix = if snapshot.stale() { " · Stale" } else { "" };
    format!("{}{suffix}", snapshot.verdict().title())
}

fn verdict_glyph(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Failing | Verdict::Conflict => "×",
        Verdict::Running => "◷",
        Verdict::Passing | Verdict::CommitPassing | Verdict::ReadyToMerge | Verdict::Merged => "✓",
        _ => "−",
    }
}

/// The session branch's pull request number while it is open.
pub(crate) fn open_pull_request(s: &AppState, id: &str) -> Option<i64> {
    let pr = s.checks.entries.get(id)?.snapshot.status()?.pull_request.as_ref()?;
    (pr.state == "OPEN").then_some(pr.number as i64)
}

pub(crate) fn tab_dot(s: &AppState, id: &str) -> Option<El> {
    let entry = s.checks.entries.get(id)?;
    entry.snapshot.status()?;
    Some(
        el().key("checks-tab-badge")
            .size(6.0, 6.0)
            .radius(3.0)
            .fill(verdict_color(entry.snapshot.verdict())),
    )
}

pub(crate) fn badge(s: &AppState, id: &str) -> Option<El> {
    let entry = s.checks.entries.get(id)?;
    entry.snapshot.status()?;
    Some(
        caption(badge_label(&entry.snapshot))
            .key(format!("navigator-ci-{id}"))
            .color(verdict_color(entry.snapshot.verdict()))
            .truncate(),
    )
}

pub(crate) fn focus_badge(s: &AppState, id: &str) -> Option<El> {
    let entry = s.checks.entries.get(id)?;
    entry.snapshot.status()?;
    let label = badge_label(&entry.snapshot);
    let verdict = entry.snapshot.verdict();
    let id = id.to_owned();
    Some(
        button_content(format!("session-ci-{id}"), &label)
            .help(format!("{label} · Show Checks"))
            .size(24.0, 24.0)
            .padding(0.0)
            .center()
            .child(text(verdict_glyph(verdict)).color(verdict_color(verdict)))
            .on_press_tx(move |s: &mut AppState, tx| {
                if s.selected.as_deref() == Some(id.as_str()) {
                    s.inspector_tab = super::inspector::Tab::Checks;
                    if !s.inspector_open {
                        super::inspector::toggle(s, tx);
                    }
                }
            }),
    )
}

pub(crate) fn view(s: &AppState) -> El {
    let mut panel = col()
        .key("inspector-checks")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(spacing::MEDIUM)
        .gap(spacing::SMALL);
    let Some(id) = s.selected.as_ref() else {
        return panel;
    };
    if s.sessions
        .iter()
        .find(|session| &session.id == id)
        .and_then(Target::for_session)
        .is_none()
    {
        return panel
            .center()
            .child(
                text("No Branch to Check")
                    .key("checks-verdict")
                    .font(theme::LABEL),
            )
            .child(caption("Checks are available for worktree sessions.").wrap());
    }
    let entry = s.checks.entries.get(id);
    let snapshot = entry.map(|entry| &entry.snapshot);
    let verdict = snapshot.map_or(Verdict::NoChecks, Snapshot::verdict);
    let label = if snapshot.is_some_and(|snapshot| !snapshot.loaded) {
        "Loading checks…"
    } else if entry.is_some_and(|entry| entry.awaiting)
        && snapshot.and_then(Snapshot::status).is_none()
    {
        "Waiting for CI"
    } else {
        verdict.title()
    };
    let mut header = row()
        .w_full()
        .center_y()
        .gap(spacing::SMALL)
        .children(
            snapshot
                .and_then(Snapshot::status)
                .map(|_| text(verdict_glyph(verdict)).color(verdict_color(verdict))),
        )
        .child(
            text(label)
                .key("checks-verdict")
                .color(verdict_color(verdict)),
        )
        .child(el().grow(1.0));
    if entry.is_some_and(|entry| entry.poll.is_some()) {
        header = header.child(caption("Refreshing…").key("checks-refresh"));
    } else if entry.is_some() {
        let id = id.clone();
        header = header.child(button("checks-refresh", "Refresh").on_press(
            move |s: &mut AppState| {
                if s.selected.as_ref() == Some(&id) {
                    if let Some(entry) = s.checks.entries.get_mut(&id) {
                        entry.snapshot.refresh();
                    }
                }
            },
        ));
    }
    panel = panel.child(header);
    let Some(entry) = entry else {
        return panel;
    };
    if entry.snapshot.older_commit() {
        let result = entry.snapshot.status().unwrap();
        let tip = entry.snapshot.tip.as_ref().unwrap();
        panel = panel.child(
            caption(format!(
                "Older commit {} · Local tip {}",
                ci::short_sha(&result.commit),
                ci::short_sha(&tip.sha)
            ))
            .key("checks-older-commit")
            .color(color(dark::status::WAITING))
            .wrap(),
        );
    }
    if let Some(problem) = &entry.snapshot.problem {
        let message = if entry.snapshot.stale() {
            format!("Last known result · {problem}")
        } else {
            problem.to_string()
        };
        panel = panel.child(caption(message).key("checks-poll-problem").wrap());
    }
    let Some(status) = entry.snapshot.status() else {
        if entry.snapshot.problem.is_none() && entry.snapshot.loaded {
            let message = if entry.snapshot.waiting_for_first_commit() {
                "CI appears after the session’s first commit."
            } else if verdict == Verdict::NotPushed {
                "Push this commit to see its checks."
            } else if entry.awaiting {
                "Checks appear as soon as GitHub starts them."
            } else {
                "GitHub reports no checks for this commit."
            };
            panel = panel.child(caption(message).wrap());
        }
        return panel;
    };

    let num_failures = status
        .checks
        .iter()
        .filter(|check| {
            check.state == CheckState::Failing
                && (!status.blocking_failure() || check.required != Some(false))
        })
        .count();
    if entry.fixing || entry.sending.is_some() {
        panel = panel.child(
            caption(if entry.sending.is_some() {
                "Sending fix prompt…"
            } else {
                "Fixing CI…"
            })
            .key("checks-fixing"),
        );
    } else if status.actionable() && num_failures > 0 {
        let fix_id = id.clone();
        let fix_commit = status.commit.clone();
        let mut actions = row().w_full().gap(spacing::SMALL);
        if (s.live.contains(id) || s.fixture) && !s.busy {
            let noun = if num_failures == 1 {
                "failure"
            } else {
                "failures"
            };
            actions = actions.child(
                button("checks-fix", &format!("Fix {num_failures} {noun}"))
                    .on_press(move |s: &mut AppState| open_fix_preview(s, &fix_id, &fix_commit)),
            );
        }
        if status.blocking_failure() && !entry.snapshot.dismissed() {
            let (id, commit) = (id.clone(), status.commit.clone());
            actions = actions.child(button("checks-dismiss", "Dismiss").on_press(
                move |s: &mut AppState| {
                    dismiss(s, &id, &commit);
                },
            ));
        }
        panel = panel.child(actions);
        if let Some((preview_commit, edit)) = &entry.fix_preview {
            if preview_commit == &status.commit {
                let send_id = id.clone();
                let send_commit = status.commit.clone();
                let edit_id = id.clone();
                let cancel_id = id.clone();
                panel = panel.child(
                    col()
                        .key("checks-fix-preview")
                        .w_full()
                        .gap(spacing::X_SMALL)
                        .padding(spacing::SMALL)
                        .fill(color(dark::surfaces::PANEL))
                        .border(borders::THIN, color(dark::stroke::SUBTLE))
                        .radius(radii::SMALL)
                        .child(caption("Fix prompt preview").font(theme::LABEL))
                        .child(
                            text_input(edit, theme::MONO_CAPTION)
                                .key("checks-fix-preview-editor")
                                .w_full()
                                .min_h(96.0)
                                .padding(spacing::SMALL)
                                .fill(color(dark::surfaces::ELEVATED))
                                .radius(radii::SMALL)
                                .on_edit(move |s: &mut AppState| {
                                    &mut s
                                        .checks
                                        .entries
                                        .get_mut(&edit_id)
                                        .expect("checks entry exists")
                                        .fix_preview
                                        .as_mut()
                                        .expect("fix_preview exists")
                                        .1
                                }),
                        )
                        .child(
                            row()
                                .gap(spacing::SMALL)
                                .child(
                                    button("checks-fix-send", "Send Fix")
                                        .disabled(edit.text.trim().is_empty())
                                        .on_press(move |s: &mut AppState| {
                                            send_fix_preview(s, &send_id, &send_commit);
                                        }),
                                )
                                .child(
                                    button("checks-fix-cancel", "Cancel").on_press(
                                        move |s: &mut AppState| {
                                            if let Some(entry) = s.checks.entries.get_mut(&cancel_id)
                                            {
                                                entry.fix_preview = None;
                                            }
                                        },
                                    ),
                                ),
                        ),
                );
            }
        }
    }
    if let Some(error) = &entry.send_error {
        panel = panel.child(
            caption(error)
                .key("checks-send-error")
                .color(color(dark::status::CRASHED))
                .wrap(),
        );
    }

    let mut list = col()
        .key("checks-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default());
    let mut checks: Vec<_> = status.checks.iter().collect();
    checks.sort_by(|a, b| (&a.state, &a.workflow, &a.name).cmp(&(&b.state, &b.workflow, &b.name)));
    for (index, check) in checks.into_iter().enumerate() {
        let (glyph, ink) = match check.state {
            CheckState::Failing => ("×", dark::status::CRASHED),
            CheckState::Pending => ("◷", dark::status::WAITING),
            CheckState::Passing => ("✓", dark::diff::ADDED),
            CheckState::Skipped => ("−", dark::text::SECONDARY),
        };
        let mut detail = check.conclusion.clone();
        if let Some(duration) = check.duration {
            let seconds = duration.as_secs();
            detail.push_str(&format!(" · {}m {:02}s", seconds / 60, seconds % 60));
        }
        let key = format!("checks-row-{index}");
        let mut item = if let Some(log) = check.log.filter(|_| check.state == CheckState::Failing) {
            let (id, commit) = (id.clone(), status.commit.clone());
            button_content(
                key,
                &format!("{} · {detail} · Show failure log", check.name),
            )
            .on_press(move |s: &mut AppState| toggle_log(s, &id, &commit, log))
        } else {
            row()
                .key(key)
                .center_y()
                .gap(spacing::X_SMALL)
                .padding(spacing::X_SMALL)
        };
        item = item.w_full().child(caption(glyph).color(color(ink))).child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(&check.name).truncate())
                .child(caption(detail).truncate()),
        );
        list = list.child(item);
        if let Some(log) = check.log.filter(|&log| entry.expanded == Some(log)) {
            let text = match entry.logs.get(&log) {
                Some(Log::Ready(Ok(text))) if text.is_empty() => {
                    "No failure log is available.".into()
                }
                Some(Log::Ready(Ok(text))) => text.clone(),
                Some(Log::Ready(Err(error))) => error.to_string(),
                _ => "Loading failure log…".into(),
            };
            list = list.child(
                caption(text)
                    .key(format!("checks-excerpt-{index}"))
                    .font(theme::MONO_CAPTION)
                    .padding(spacing::SMALL)
                    .wrap_anywhere(),
            );
        }
    }
    panel.child(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(commit: &str, failing: bool) -> CiStatus {
        CiStatus {
            commit: commit.into(),
            checks: vec![ci::Check {
                name: "build".into(),
                workflow: "CI".into(),
                state: if failing { CheckState::Failing } else { CheckState::Passing },
                conclusion: String::new(),
                duration: None,
                url: None,
                log: None,
                required: None,
            }],
            pull_request: None,
        }
    }

    #[test]
    fn new_failure_only_on_transition() {
        assert!(is_new_failure(None, &status("a", true)));
        assert!(is_new_failure(Some(&status("a", false)), &status("a", true)));
        assert!(is_new_failure(Some(&status("a", true)), &status("b", true)));
        assert!(!is_new_failure(Some(&status("a", true)), &status("a", true)));
        assert!(!is_new_failure(None, &status("a", false)));
        assert_eq!(first_blocking_failure(&status("a", true)).as_deref(), Some("build"));
    }
}
