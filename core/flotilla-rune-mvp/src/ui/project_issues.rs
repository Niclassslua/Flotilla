use super::{
    project_files::{pane, status},
    *,
};
use flotilla_core::{
    project::issues::{self, IssueDetail, IssueSummary},
    store::CoreProjectRecord,
};
use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Unassigned,
    WithSessions,
}

impl Filter {
    fn includes(self, linked: bool) -> bool {
        self == Self::All || (self == Self::WithSessions) == linked
    }
}

pub(crate) struct Issues {
    root: String,
    search: TextEdit,
    query: String,
    search_after: Instant,
    observed_query: String,
    filter: Filter,
    list: Option<Result<Vec<IssueSummary>, String>>,
    listing: Option<Receiver<Result<Vec<IssueSummary>, String>>>,
    selected: Option<i64>,
    detail: Option<Result<IssueDetail, String>>,
    loading_detail: Option<Receiver<Result<IssueDetail, String>>>,
}

pub(super) fn background<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Receiver<Result<T, String>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(work());
    });
    receiver
}

pub(super) fn receive<T>(
    task: &mut Option<Receiver<Result<T, String>>>,
) -> Option<Result<T, String>> {
    let result = match task.as_ref()?.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => Err("Background operation ended unexpectedly.".into()),
    };
    *task = None;
    Some(result)
}

impl Issues {
    fn new(root: String, fixture: bool) -> Self {
        let mut state = Self {
            root,
            search: TextEdit::new(""),
            query: String::new(),
            search_after: Instant::now(),
            observed_query: String::new(),
            filter: Filter::default(),
            list: None,
            listing: None,
            selected: None,
            detail: None,
            loading_detail: None,
        };
        state.refresh(fixture);
        state
    }

    fn refresh(&mut self, fixture: bool) {
        self.query = self.search.text.trim().to_owned();
        if fixture {
            self.list = Some(Err("GitHub issues are unavailable in this fixture.".into()));
            return;
        }
        let root = self.root.clone();
        let query = self.query.clone();
        self.list = None;
        self.listing = Some(background(move || {
            issues::open_issues(&root, &query).map_err(|error| error.to_string())
        }));
    }

    fn select(&mut self, number: i64) {
        self.selected = Some(number);
        self.detail = None;
        let root = self.root.clone();
        self.loading_detail = Some(background(move || {
            issues::issue_detail(&root, number).map_err(|error| error.to_string())
        }));
    }

    fn poll(&mut self, fixture: bool) -> bool {
        let mut changed = false;
        let query = self.search.text.trim();
        if query != self.observed_query {
            self.observed_query = query.to_owned();
            self.search_after = Instant::now() + Duration::from_millis(300);
        }
        if let Some(result) = receive(&mut self.listing) {
            if query == self.query {
                if let Ok(rows) = &result {
                    if self
                        .selected
                        .is_some_and(|number| !rows.iter().any(|issue| issue.number == number))
                    {
                        self.selected = None;
                        self.detail = None;
                        self.loading_detail = None;
                    }
                }
                self.list = Some(result);
            }
            changed = true;
        }
        if let Some(result) = receive(&mut self.loading_detail) {
            self.detail = Some(result);
            changed = true;
        }
        if self.listing.is_none() && query != self.query && Instant::now() >= self.search_after {
            self.refresh(fixture);
            changed = true;
        }
        changed
    }
}

pub(crate) fn enter(s: &mut AppState, project: &CoreProjectRecord) {
    if !s
        .project_issues
        .get(&project.id)
        .is_some_and(|issues| issues.root == project.root_path)
    {
        s.project_issues.insert(
            project.id.clone(),
            Issues::new(project.root_path.clone(), s.fixture),
        );
    }
}

pub(crate) fn poll(s: &mut AppState) -> bool {
    let mut changed = false;
    for issues in s.project_issues.values_mut() {
        changed |= issues.poll(s.fixture);
    }
    changed
}

fn linked_sessions<'a>(
    s: &'a AppState,
    project: &'a str,
    number: i64,
) -> impl Iterator<Item = &'a CoreSessionRecord> {
    s.sessions.iter().filter(move |session| {
        session.project_id.as_deref() == Some(project)
            && session
                .linked_issue
                .as_ref()
                .is_some_and(|link| link.number == number)
    })
}

pub(crate) fn view(s: &AppState, project: &str) -> El {
    let Some(issues) = s.project_issues.get(project) else {
        return pane("project-issues").child(status("Loading issues…"));
    };
    let refresh_id = project.to_owned();
    let search_id = project.to_owned();
    let mut filters = segmented().key("project-issues-filter");
    for (filter, key, label) in [
        (Filter::All, "project-issues-all", "All"),
        (Filter::Unassigned, "project-issues-unassigned", "No Session"),
        (
            Filter::WithSessions,
            "project-issues-with-sessions",
            "Has Session",
        ),
    ] {
        let id = project.to_owned();
        filters = filters.child(segment(key, label, issues.filter == filter).on_press(
            move |s: &mut AppState| s.project_issues.get_mut(&id).unwrap().filter = filter,
        ));
    }
    let list = col()
        .key("project-issues-list")
        .grow(1.0)
        .min_h(0.0)
        .gap(3.0)
        .scroll(rune::ScrollSpec::default());
    let controls = col()
        .w_full()
        .gap(spacing::SMALL)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(spacing::SMALL)
                .child(
                    field(&issues.search, "project-issues-search", "Search open issues")
                        .grow(1.0)
                        .single_line()
                        .on_edit(move |s: &mut AppState| {
                            &mut s.project_issues.get_mut(&search_id).unwrap().search
                        }),
                )
                .child(
                    button_content("project-issues-refresh", "Refresh")
                        .help("Refresh issues")
                        .fill(rune::Color::TRANSPARENT)
                        .child(icon(s, "rotate-ccw", 12.0))
                        .disabled(issues.listing.is_some())
                        .on_press(move |s: &mut AppState| {
                            s.project_issues
                                .get_mut(&refresh_id)
                                .unwrap()
                                .refresh(s.fixture)
                        }),
                ),
        )
        .child(row().w_full().justify_center().child(filters));
    // Mac `HSplitView`: the detail pane exists only for a selected issue, so a load
    // error or empty list spans the whole pane.
    let selected = issues.selected.filter(|number| {
        matches!(&issues.list, Some(Ok(rows)) if rows.iter().any(|issue| issue.number == *number))
    });
    let left = col()
        .h_full()
        .padding(spacing::MEDIUM)
        .gap(spacing::SMALL)
        .fill(color(dark::surfaces::PANEL))
        .border_sides([0.0, borders::HAIRLINE, 0.0, 0.0], color(dark::stroke::SUBTLE))
        .child(controls)
        .child(issue_rows(s, issues, project, list));
    row()
        .key("project-issues")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(if selected.is_some() { left.w(350.0) } else { left.grow(1.0).min_w(0.0) })
        .children(selected.map(|_| detail(s, issues, project)))
}

fn issue_rows(s: &AppState, issues: &Issues, project: &str, mut list: El) -> El {
    let rows = match &issues.list {
        None => return list.child(status("Loading issues…")),
        Some(Err(error)) => {
            return unavailable(s, "alert-triangle", "Couldn’t Load Issues", error)
                .key("project-issues-error")
        }
        Some(Ok(rows)) => rows,
    };
    let mut empty = true;
    for issue in rows {
        let linked = linked_sessions(s, project, issue.number).count();
        if !issues.filter.includes(linked != 0) {
            continue;
        }
        empty = false;
        let project_id = project.to_owned();
        let number = issue.number;
        let title = format!("#{} {}", number, issue.title);
        let labels = label_names(issue);
        let mut item = button_content(format!("project-issues-row-{number}"), &title)
            .checked(issues.selected == Some(number))
            .on_press(move |s: &mut AppState| {
                s.project_issues
                    .get_mut(&project_id)
                    .unwrap()
                    .select(number)
            });
        let mut content = col().min_w(0.0).gap(3.0).child(text(title).wrap());
        if !labels.is_empty() {
            content = content.child(caption(labels).wrap());
        }
        if linked != 0 {
            content = content.child(caption(format!(
                "{} linked {}",
                linked,
                if linked == 1 { "session" } else { "sessions" }
            )));
        }
        item = item.child(content);
        list = list.child(item);
    }
    if empty {
        let unfiltered = issues.filter == Filter::All && issues.search.text.trim().is_empty();
        let (title, message) = if unfiltered {
            ("No Open Issues", "This repository has no open issues.")
        } else {
            ("No Matching Issues", "Try another search or filter.")
        };
        unavailable(s, "hash", title, message).key("project-issues-empty")
    } else {
        list
    }
}

fn label_names(issue: &IssueSummary) -> String {
    issue
        .labels
        .iter()
        .map(|label| label.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn detail(s: &AppState, issues: &Issues, project: &str) -> El {
    let panel = pane("project-issues-detail");
    let Some(number) = issues.selected else {
        return panel.child(caption("Select an issue to see its details."));
    };
    let issue = match &issues.detail {
        None => return panel.child(status("Loading issue…")),
        Some(Err(error)) => return panel.child(status(error)),
        Some(Ok(issue)) => issue,
    };
    let project_id = project.to_owned();
    let link = issue.link();
    let goal = issue.goal();
    let mut detail = col()
        .key(format!("project-issues-detail-{number}"))
        .w_full()
        .gap(spacing::SMALL)
        .child(text(format!("#{number} {}", issue.summary.title)).wrap());
    if let Some(author) = &issue.summary.author {
        detail = detail.child(caption(format!("Opened by {}", author.login)));
    }
    let labels = label_names(&issue.summary);
    if !labels.is_empty() {
        detail = detail.child(caption(labels).wrap());
    }
    detail = detail
        .child(
            row()
                .gap(spacing::SMALL)
                .child(
                    button("project-issues-open-browser", "Open on GitHub")
                        .href(&issue.summary.url),
                )
                .child(
                    button("project-issues-start-session", "Start Session")
                        .disabled(s.fixture || !s.ready || s.busy)
                        .on_press_tx(move |s: &mut AppState, tx| {
                            s.open_issue_create(&project_id, link.clone(), &goal, tx);
                        }),
                ),
        )
        .child(
            text(if issue.body.is_empty() {
                "No description."
            } else {
                &issue.body
            })
            .wrap(),
        );
    let mut sessions = linked_sessions(s, project, number).peekable();
    if sessions.peek().is_some() {
        detail = detail.child(text("Linked Sessions"));
        for session in sessions {
            let id = session.id.clone();
            detail = detail.child(
                button_content(format!("project-issues-session-{id}"), &session.title)
                    .child(caption(&session.title).wrap())
                    .child(badge(session, true))
                    .on_press(move |s: &mut AppState| s.select(id.clone())),
            );
        }
    }
    panel.child(
        col()
            .grow(1.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec::default())
            .child(detail),
    )
}
