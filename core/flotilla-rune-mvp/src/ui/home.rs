use super::*;
use flotilla_core::{
    git::{Git, GitCommit, GitDiffStat, GitWorktree},
    present::sidebar::FleetSmartList,
    session::lifecycle::now_unix_ms,
    store::{CoreProjectIcon, CoreProjectRecord},
};
use std::{
    path::Path,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

const DAY: i64 = 86_400;
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const HISTORY_LIMIT: i64 = 1_500;

pub(super) struct Checkout {
    pub(super) tree: GitWorktree,
    pub(super) changes: Option<GitDiffStat>,
    pub(super) ahead: Option<u32>,
    pub(super) behind: Option<u32>,
}

pub(super) struct Repository {
    pub(super) branch: Option<String>,
    pub(super) changes: Option<GitDiffStat>,
    pub(super) unpushed: Option<usize>,
    pub(super) worktrees: Vec<Checkout>,
    pub(super) commits: Vec<GitCommit>,
    pub(super) history_error: Option<String>,
    pub(super) worktrees_error: Option<String>,
}

impl Repository {
    fn load(git: &Git, root: &str, overview: bool) -> Self {
        let changes = if overview {
            git.diff_stat(root.into()).ok()
        } else {
            git.status(root.into()).ok().map(|entries| GitDiffStat {
                files: entries.len() as i64,
                ..GitDiffStat::default()
            })
        };
        let branch = git.current_branch(root.into()).ok();
        let unpushed = git
            .unpushed_shas(root.into(), None)
            .ok()
            .map(|shas| shas.len());
        let (trees, worktrees_error) = match git.list_worktrees(root.into()) {
            Ok(trees) => (trees, None),
            Err(error) => (Vec::new(), Some(error.to_string())),
        };
        let worktrees = trees
            .into_iter()
            .map(|tree| {
                let stat = if tree.is_main_worktree {
                    changes.clone()
                } else if overview {
                    git.diff_stat(tree.path.clone()).ok()
                } else {
                    None
                };
                let tracking = overview
                    .then(|| git.branch_ahead_behind(tree.branch.clone(), None, tree.path.clone()))
                    .and_then(Result::ok)
                    .flatten();
                Checkout {
                    tree,
                    changes: stat,
                    ahead: tracking.as_ref().map(|counts| counts.ahead),
                    behind: tracking.as_ref().map(|counts| counts.behind),
                }
            })
            .collect();
        let (commits, history_error) = match git.log(root.into(), None, 0, HISTORY_LIMIT) {
            Ok(commits) => (commits, None),
            Err(error) => (Vec::new(), Some(error.to_string())),
        };
        Self {
            branch,
            changes,
            unpushed,
            worktrees,
            commits,
            history_error,
            worktrees_error,
        }
    }
}

struct CachedRepository {
    root: String,
    overview: bool,
    updated: Instant,
    repository: Repository,
}

type RepoResult = (String, CachedRepository);

pub(crate) struct Home {
    repositories: HashMap<String, CachedRepository>,
    worker: Option<Receiver<RepoResult>>,
    clock: Clock,
    import_path: Option<TextEdit>,
    editing: bool,
    adding_widget: bool,
    widgets: Vec<Widget>,
}

impl Default for Home {
    fn default() -> Self {
        Self {
            repositories: HashMap::new(),
            worker: None,
            clock: Clock::utc(),
            import_path: None,
            editing: false,
            adding_widget: false,
            widgets: Widget::DEFAULT.to_vec(),
        }
    }
}

impl Home {
    pub(crate) fn load_widgets(&mut self, support: &Path) {
        if let Ok(saved) = std::fs::read_to_string(support.join("home-widgets")) {
            self.widgets = Widget::ALL
                .into_iter()
                .filter(|widget| saved.lines().any(|id| id == widget.id()))
                .collect();
        }
    }

    pub(crate) fn finish_import(&mut self) {
        self.import_path = None;
    }

    pub(super) fn repository(&self, project: &CoreProjectRecord) -> Option<&Repository> {
        self.repositories
            .get(&project.id)
            .filter(|cached| cached.root == project.root_path)
            .map(|cached| &cached.repository)
    }

    pub(super) fn clock(&self) -> &Clock {
        &self.clock
    }
}

pub(crate) fn poll(s: &mut AppState) -> bool {
    let mut changed = false;
    if let Some(worker) = &s.home.worker {
        loop {
            match worker.try_recv() {
                Ok((id, cached)) => {
                    s.home.repositories.insert(id, cached);
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    s.home.worker = None;
                    break;
                }
            }
        }
    }
    if !s.ready {
        return changed;
    }
    let overview = matches!(s.destination, Destination::Project(_));
    let target: Vec<_> = match &s.destination {
        Destination::Home => s.projects.iter().collect(),
        Destination::Project(id) => s
            .projects
            .iter()
            .filter(|project| &project.id == id)
            .collect(),
        _ => return changed,
    };
    if s.home.clock.updated.elapsed() >= Duration::from_secs(60) || s.home.clock.date.is_empty() {
        s.home.clock = Clock::local();
        changed = true;
    }
    if s.fixture || s.home.worker.is_some() {
        return changed;
    }
    s.home
        .repositories
        .retain(|id, _| s.projects.iter().any(|project| &project.id == id));
    let pending = target.into_iter().find(|project| {
        s.home.repositories.get(&project.id).is_none_or(|cached| {
            cached.root != project.root_path
                || (overview && !cached.overview)
                || cached.updated.elapsed() >= Duration::from_secs(60)
        })
    });
    if let Some(project) = pending {
        let (id, root) = (project.id.clone(), project.root_path.clone());
        let (send, receive) = mpsc::channel();
        s.home.worker = Some(receive);
        std::thread::spawn(move || {
            let git = Git::new(None, HashMap::new());
            let repository = Repository::load(&git, &root, overview);
            let _ = send.send((
                id,
                CachedRepository {
                    root,
                    overview,
                    updated: Instant::now(),
                    repository,
                },
            ));
        });
    }
    changed
}

pub(super) struct Clock {
    updated: Instant,
    date: String,
    now: i64,
    offset: i64,
}

impl Clock {
    fn utc() -> Self {
        Self {
            updated: Instant::now(),
            date: String::new(),
            now: now_unix_ms() / 1000,
            offset: 0,
        }
    }

    fn local() -> Self {
        let mut clock = Self::utc();
        let output = std::process::Command::new("date")
            .arg("+%z|%A, %B %e")
            .output();
        let Some(output) = output.ok().filter(|output| output.status.success()) else {
            clock.date = "Today".into();
            return clock;
        };
        let formatted = String::from_utf8_lossy(&output.stdout);
        if let Some((offset, date)) = formatted.trim().split_once('|') {
            if let Ok(hhmm) = offset.parse::<i64>() {
                clock.offset = (hhmm / 100 * 60 + hhmm % 100) * 60;
            }
            clock.date = date.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        clock
    }

    pub(super) fn day(&self, seconds: i64) -> i64 {
        seconds.saturating_add(self.offset).div_euclid(DAY)
    }

    pub(super) fn today(&self) -> i64 {
        self.day(self.now)
    }

    fn hour(&self, seconds: i64) -> usize {
        (seconds.saturating_add(self.offset).rem_euclid(DAY) / 3600) as usize
    }
}

pub(super) fn weekday(day: i64) -> usize {
    (day + 3).rem_euclid(7) as usize
}

pub(super) fn day_name(day: i64) -> &'static str {
    WEEKDAYS[weekday(day)]
}

#[derive(Clone, Copy, Default)]
struct ProjectActivity {
    latest: Option<i64>,
    needs_you: usize,
    working: usize,
    sessions: usize,
    worktrees: usize,
}

fn projects_by_activity<'a>(
    projects: &'a [CoreProjectRecord],
    sessions: &[CoreSessionRecord],
    ci_needs_you: &std::collections::HashSet<String>,
) -> Vec<(&'a CoreProjectRecord, ProjectActivity)> {
    let mut activity = HashMap::<&str, ProjectActivity>::new();
    for session in sessions {
        if let Some(id) = session.project_id.as_deref() {
            let entry = activity.entry(id).or_default();
            entry.latest = entry.latest.max(Some(session.last_active_at_unix_ms));
            entry.sessions += 1;
            entry.worktrees += usize::from(session.worktree.is_some());
            if FleetSmartList::NeedsYou.matches(session, ci_needs_you) {
                entry.needs_you += 1;
            } else if FleetSmartList::Working.matches(session, ci_needs_you) {
                entry.working += 1;
            }
        }
    }
    let mut ordered: Vec<_> = projects
        .iter()
        .map(|project| {
            (
                project,
                activity
                    .get(project.id.as_str())
                    .copied()
                    .unwrap_or_default(),
            )
        })
        .collect();
    ordered.sort_by(|(a, activity_a), (b, activity_b)| {
        activity_b
            .latest
            .cmp(&activity_a.latest)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
    });
    ordered
}

pub(super) fn heading(label: &str, size: f32) -> El {
    text(label)
        .font(rune::TextStyle::new(size, 650.0).family(theme::BODY.family))
        .wrap()
}

pub(super) fn project_mark(s: &AppState, project: &CoreProjectRecord, size: f32) -> El {
    let mark = match &project.icon {
        Some(CoreProjectIcon::Emoji { value }) => text(value),
        Some(CoreProjectIcon::Symbol { name })
            if s.assets
                .as_ref()
                .is_some_and(|assets| assets.icons.contains_key(name.as_str())) =>
        {
            icon(s, name, size * 0.6)
        }
        _ => text(
            project
                .name
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string(),
        )
        .font(rune::TextStyle::new(size * 0.43, 700.0).family(theme::BODY.family)),
    };
    let accent = project
        .accent_color
        .as_deref()
        .map(|value| value.trim_start_matches('#'))
        .filter(|value| value.len() == 6)
        .and_then(|value| u32::from_str_radix(value, 16).ok())
        .unwrap_or(dark::text::INTERACTIVE);
    el().size(size, size)
        .center()
        .radius(radii::MEDIUM)
        .fill(theme::color(accent).alpha(0.16))
        .border(borders::HAIRLINE, theme::color(accent).alpha(0.26))
        .child(mark)
}

fn project_card(s: &AppState, project: &CoreProjectRecord, activity: ProjectActivity) -> El {
    let repo = s.home.repository(project);
    let id = project.id.clone();
    let mut details = Vec::new();
    if let Some(repo) = repo {
        if let Some(stat) = &repo.changes {
            details.push(if stat.files == 0 {
                "Clean".into()
            } else {
                format!("{} changed", stat.files)
            });
        }
        if let Some(count) = repo.unpushed.filter(|count| *count > 0) {
            details.push(format!("{count} unpushed"));
        }
        let count = repo
            .worktrees
            .iter()
            .filter(|row| !row.tree.is_main_worktree)
            .count();
        if count > 0 {
            details.push(format!("{count} worktrees"));
        }
        if details.is_empty() && repo.branch.is_none() {
            details.push("Git unavailable".into());
        }
    } else if s.fixture {
        if activity.worktrees > 0 {
            details.push(format!("{} worktrees", activity.worktrees));
        }
    } else {
        details.push("Loading repository…".into());
    }
    let mut session_summary = row().gap(spacing::MEDIUM).flex_wrap();
    if activity.needs_you > 0 {
        session_summary = session_summary.child(project_signal(
            match activity.needs_you {
                1 => "1 needs attention".into(),
                count => format!("{count} need attention"),
            },
            dark::status::WAITING,
        ));
    }
    if activity.working > 0 {
        session_summary = session_summary.child(project_signal(
            format!("{} working", activity.working),
            dark::status::WORKING,
        ));
    }
    if activity.needs_you == 0 && activity.working == 0 {
        session_summary = session_summary.child(caption(match activity.sessions {
            0 => "No sessions".into(),
            1 => "1 session".into(),
            count => format!("{count} sessions"),
        }));
    }
    let branch = repo.and_then(|repository| repository.branch.as_deref());
    button_content(format!("home-project-{id}"), &project.name)
        .w(340.0)
        .max_w(420.0)
        .min_w(0.0)
        .grow(1.0)
        .padding(spacing::LARGE)
        .gap(spacing::LARGE)
        .radius(radii::LARGE)
        .fill(color(dark::surfaces::PANEL))
        .border(borders::HAIRLINE, color(dark::stroke::SUBTLE))
        .child(
            col()
                .min_w(0.0)
                .grow(1.0)
                .gap(spacing::SMALL)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(spacing::MEDIUM)
                        .child(project_mark(s, project, 38.0))
                        .child(
                            text(&project.name)
                                .font(rune::TextStyle {
                                    weight: 700.0,
                                    ..theme::BODY
                                })
                                .min_w(0.0)
                                .grow(1.0)
                                .truncate(),
                        )
                        .child(icon(s, "chevron-right", 13.0)),
                )
                .children(branch.map(|branch| {
                    row()
                        .center_y()
                        .gap(spacing::X_SMALL)
                        .min_w(0.0)
                        .child(icon(s, "git", 12.0))
                        .child(
                            caption(branch)
                                .font(theme::MONO_CAPTION)
                                .min_w(0.0)
                                .truncate_middle(),
                        )
                }))
                .children(
                    (!details.is_empty()).then(|| caption(details.join(" · ")).w_full().wrap()),
                )
                .child(
                    el().w_full()
                        .h(borders::HAIRLINE)
                        .fill(color(dark::stroke::SUBTLE)),
                )
                .child(session_summary),
        )
        .on_press(move |s: &mut AppState| s.navigate(Destination::Project(id.clone())))
}

fn project_signal(label: String, rgb: u32) -> El {
    row()
        .center_y()
        .gap(spacing::X_SMALL)
        .child(el().size(6.0, 6.0).radius(3.0).fill(color(rgb)))
        .child(caption(label))
}

fn import_project(s: &mut AppState) {
    let Some(edit) = &s.home.import_path else {
        return;
    };
    let path = edit.text.trim().to_owned();
    if !path.is_empty() {
        s.request(Request::ImportProject { path });
    }
}

pub(super) fn view(s: &AppState) -> El {
    let clock = &s.home.clock;
    let greeting = match clock.hour(clock.now) {
        5..=11 => "Good morning",
        12..=16 => "Good afternoon",
        17..=22 => "Good evening",
        _ => "Working late",
    };
    let name = std::env::var("USER").ok().filter(|name| !name.is_empty());
    let greeting = name.map_or_else(|| greeting.into(), |name| format!("{greeting}, {name}"));
    let projects = projects_by_activity(&s.projects, &s.sessions, &s.ci_needs_you);
    let add_project = button_content("projects-import", "Add Project")
        .px(spacing::MEDIUM)
        .h(32.0)
        .fill(color(dark::accent::OCEAN))
        .hover_fill(theme::color(0xc03c10))
        .focus_border(color(dark::text::PRIMARY))
        .disabled(!s.ready || s.fixture || s.busy)
        .child(icon(s, "plus", 14.0).pixels_tint(rune::Color::BLACK))
        .child(
            text("Add Project")
                .font(theme::LABEL)
                .color(rune::Color::BLACK),
        )
        .on_press_tx(|s: &mut AppState, tx| {
            s.home.import_path = Some(TextEdit::new(""));
            tx.focus("home-import-path", true);
        });
    let empty = s.ready && projects.is_empty();
    let mut header = row().w_full().center_y().justify_between().child(
        row()
            .center_y()
            .gap(spacing::SMALL)
            .child(heading("Projects", 19.0))
            .children((!empty && s.ready).then(|| {
                caption(projects.len().to_string())
                    .px(spacing::X_SMALL)
                    .py(2.0)
                    .radius(radii::SMALL)
                    .fill(color(dark::surfaces::ELEVATED))
            })),
    );
    if !empty {
        header = header.child(add_project.clone());
    }
    let mut recent = col()
        .key("home-recent-projects")
        .w_full()
        .gap(spacing::MEDIUM)
        .child(header);
    if empty {
        recent = recent.child(
            row()
                .key("home-project-empty")
                .w_full()
                .min_h(176.0)
                .center_y()
                .gap(spacing::X_LARGE)
                .padding(32.0)
                .radius(radii::LARGE)
                .fill(color(dark::surfaces::PANEL))
                .border(borders::HAIRLINE, color(dark::stroke::SUBTLE))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(spacing::MEDIUM)
                        .child(heading("Bring your projects aboard", 24.0))
                        .child(caption("Add a local repository to see its branches, changes, and sessions together.").wrap())
                        .child(row().child(add_project)),
                )
                .child(
                    el().size(104.0, 88.0)
                        .center()
                        .radius(radii::LARGE)
                        .fill(color(dark::accent::OCEAN).alpha(0.09))
                        .border(borders::HAIRLINE, color(dark::accent::OCEAN).alpha(0.28))
                        .child(icon(s, "folder", 40.0).pixels_tint(color(dark::accent::OCEAN))),
                ),
        );
    }
    if let Some(edit) = &s.home.import_path {
        recent = recent.child(
            row()
                .w_full()
                .center_y()
                .gap(spacing::SMALL)
                .child(
                    field(edit, "home-import-path", "Project folder path")
                        .single_line()
                        .min_w(0.0)
                        .grow(1.0)
                        .on_edit(|s: &mut AppState| {
                            s.home.import_path.as_mut().expect("visible import field")
                        })
                        .on_input_key(|s: &mut AppState, event, tx| match event.key {
                            rune::Key::Enter => {
                                import_project(s);
                                true
                            }
                            rune::Key::Escape if !s.busy => {
                                s.home.finish_import();
                                tx.focus("projects-import", true);
                                true
                            }
                            _ => false,
                        }),
                )
                .child(
                    button("home-import-submit", "Add")
                        .disabled(s.busy || edit.text.trim().is_empty())
                        .on_press(import_project),
                )
                .child(
                    button("home-import-cancel", "Cancel")
                        .disabled(s.busy)
                        .on_press_tx(|s: &mut AppState, tx| {
                            s.home.finish_import();
                            tx.focus("projects-import", true);
                        }),
                ),
        );
    }
    if !s.ready {
        recent = recent.child(caption("Waiting for session storage…").role("status"));
    } else if !empty {
        recent = recent.child(projects.into_iter().fold(
            row().w_full().flex_wrap().gap(spacing::MEDIUM),
            |cards, (project, count)| cards.child(project_card(s, project, count)),
        ));
    }
    let mut body = col()
        .w_full()
        .max_w(1320.0)
        .px(40.0)
        .pt(30.0)
        .pb(40.0)
        .gap(36.0)
        .child(
            col()
                .key("home-greeting")
                .gap(5.0)
                .child(caption(if clock.date.is_empty() {
                    "Today"
                } else {
                    &clock.date
                }))
                .child(
                    text(&greeting)
                        .font(
                            rune::TextStyle::new(40.0, 750.0)
                                .tracking(-1.0)
                                .family(theme::BODY.family),
                        )
                        .wrap(),
                ),
        )
        .child(recent);
    if !s.projects.is_empty() {
        body = body.child(widgets(s));
    }
    col()
        .key("home-dashboard")
        .label("Home")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .items_center()
        .scroll(rune::ScrollSpec::default())
        .fill(color(dark::surfaces::CANVAS))
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), None)
                .h(460.0)
                .gradient(
                    color(dark::accent::OCEAN).alpha(0.17),
                    rune::Color::TRANSPARENT,
                ),
        )
        .child(body)
}

pub(super) fn panel() -> El {
    col()
        .gap(spacing::SMALL)
        .padding(spacing::MEDIUM)
        .radius(radii::LARGE)
        .fill(color(dark::surfaces::PANEL))
        .border(borders::HAIRLINE, color(dark::stroke::SUBTLE))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Widget {
    Contributions,
    Rhythm,
    Share,
    Hours,
    Growth,
    NeedsYou,
    Review,
}

impl Widget {
    const DEFAULT: [Self; 5] = [
        Self::Contributions,
        Self::Rhythm,
        Self::Share,
        Self::Hours,
        Self::Growth,
    ];
    const ALL: [Self; 7] = [
        Self::Contributions,
        Self::Rhythm,
        Self::Share,
        Self::Hours,
        Self::Growth,
        Self::NeedsYou,
        Self::Review,
    ];

    fn id(self) -> &'static str {
        match self {
            Self::Contributions => "contributions",
            Self::Rhythm => "weekly-rhythm",
            Self::Share => "agent-share",
            Self::Hours => "busiest-hours",
            Self::Growth => "codebase-growth",
            Self::NeedsYou => "needs-you",
            Self::Review => "review-queue",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Contributions => "Contributions",
            Self::Rhythm => "Weekly rhythm",
            Self::Share => "Agent share",
            Self::Hours => "Busiest hours",
            Self::Growth => "Codebase growth",
            Self::NeedsYou => "Needs you",
            Self::Review => "Review queue",
        }
    }
}

fn save_widgets(s: &mut AppState) {
    if s.fixture {
        return;
    }
    let path = Path::new(&s.service.tmux.support_dir).join("home-widgets");
    let temp = path.with_extension("tmp");
    let settings = s
        .home
        .widgets
        .iter()
        .map(|widget| widget.id())
        .collect::<Vec<_>>()
        .join("\n");
    if let Err(error) = std::fs::write(&temp, settings).and_then(|_| std::fs::rename(temp, path)) {
        s.message = Some(format!("Could not save Home widgets: {error}"));
    }
}

fn widgets(s: &AppState) -> El {
    let mut controls = row().w_full().gap(spacing::SMALL).justify_end();
    if s.home.editing {
        controls = controls
            .child(
                button("home-widgets-add", "Add Widget")
                    .on_press(|s: &mut AppState| s.home.adding_widget = !s.home.adding_widget),
            )
            .child(
                button("home-widgets-reset", "Reset").on_press(|s: &mut AppState| {
                    s.home.widgets = Widget::DEFAULT.to_vec();
                    save_widgets(s);
                }),
            )
            .child(
                button("home-widgets-done", "Done").on_press_tx(|s: &mut AppState, tx| {
                    s.home.editing = false;
                    s.home.adding_widget = false;
                    tx.focus("home-widgets-edit", true);
                }),
            );
    } else {
        controls = controls.child(button("home-widgets-edit", "Edit Widgets").on_press_tx(
            |s: &mut AppState, tx| {
                s.home.editing = true;
                tx.focus("home-widgets-done", true);
            },
        ));
    }
    let mut section = col()
        .key("home-widgets-grid")
        .label("Home widgets")
        .w_full()
        .gap(spacing::MEDIUM)
        .child(controls);
    if s.home.adding_widget {
        let mut gallery = row().flex_wrap().gap(spacing::SMALL);
        for widget in Widget::ALL
            .into_iter()
            .filter(|widget| !s.home.widgets.contains(widget))
        {
            gallery = gallery.child(
                button(format!("home-add-{}", widget.id()), widget.title()).on_press(
                    move |s: &mut AppState| {
                        s.home.widgets.push(widget);
                        s.home
                            .widgets
                            .sort_by_key(|item| Widget::ALL.iter().position(|kind| kind == item));
                        s.home.adding_widget = false;
                        save_widgets(s);
                    },
                ),
            );
        }
        if s.home.widgets.len() == Widget::ALL.len() {
            gallery = gallery.child(caption("All available widgets are on Home."));
        }
        section = section.child(gallery);
    }
    let commits = s
        .projects
        .iter()
        .filter_map(|project| s.home.repository(project))
        .flat_map(|repo| repo.commits.iter())
        .filter(|commit| commit.parents.len() < 2);
    let activity = Activity::collect(&s.home.clock, commits);
    let loading = !s.fixture
        && s.projects
            .iter()
            .any(|project| s.home.repository(project).is_none());
    let unavailable = !s.fixture
        && !loading
        && s.projects.iter().all(|project| {
            s.home
                .repository(project)
                .is_some_and(|repo| repo.history_error.is_some())
        });
    if loading || unavailable {
        section = section.child(
            caption(if loading {
                "Loading Git activity…"
            } else {
                "Git activity is unavailable."
            })
            .role("status"),
        );
    }
    if s.home.widgets.is_empty() {
        return section.child(caption("No widgets on Home."));
    }
    let mut compact = row().w_full().flex_wrap().gap(spacing::MEDIUM);
    for &widget in &s.home.widgets {
        let wide = matches!(widget, Widget::Contributions | Widget::Growth);
        let card = widget_card(s, widget, &activity, loading || unavailable);
        if wide {
            section = section.child(compact).child(card.w_full());
            compact = row().w_full().flex_wrap().gap(spacing::MEDIUM);
        } else {
            compact = compact.child(card.w(235.0).grow(1.0).min_w(0.0));
        }
    }
    section.child(compact)
}

struct Activity {
    contributions: [usize; 371],
    rhythm: [(i64, i64); 28],
    share: HashMap<&'static str, usize>,
    hours: [[usize; 24]; 7],
    growth: [i64; 12],
}

impl Activity {
    fn collect<'a>(clock: &Clock, commits: impl Iterator<Item = &'a GitCommit>) -> Self {
        let mut activity = Self {
            contributions: [0; 371],
            rhythm: [(0, 0); 28],
            share: HashMap::new(),
            hours: [[0; 24]; 7],
            growth: [0; 12],
        };
        let today = clock.today();
        let week_start = today - weekday(today) as i64;
        for commit in commits {
            let stamp = commit.author_date as i64;
            let day = clock.day(stamp);
            let ago = today - day;
            if ago < 0 {
                continue;
            }
            let ago = ago as usize;
            if ago <= 52 * 7 + weekday(today) {
                activity.contributions[ago] += 1;
            }
            if let Some((added, removed)) = activity.rhythm.get_mut(ago) {
                *added += commit.stat.additions;
                *removed += commit.stat.deletions;
            }
            if ago < 30 {
                *activity.share.entry(contributor(commit)).or_default() += 1;
                activity.hours[weekday(day)][clock.hour(stamp)] += 1;
            }
            let week = (week_start - day + 6).div_euclid(7) as usize;
            if let Some(net) = activity.growth.get_mut(week) {
                *net += commit.stat.additions - commit.stat.deletions;
            }
        }
        activity
    }
}

fn contributor(commit: &GitCommit) -> &'static str {
    if let Some(trailer) = commit.trailers.get("flotilla-agent") {
        let trailer = trailer.trim().to_ascii_lowercase();
        let name = match trailer.as_str() {
            "claude" | "claude-code" | "claudecode" => Some("Claude Code"),
            "codex" | "codex-cli" | "codexcli" => Some("Codex CLI"),
            "opencode" | "open-code" => Some("OpenCode"),
            "antigravity" => Some("Antigravity"),
            "cursor" | "cursor-agent" | "cursoragent" => Some("Cursor Agent"),
            _ => None,
        };
        if let Some(name) = name {
            return name;
        }
    }
    let identity = commit.author_name.to_ascii_lowercase();
    let email = commit.author_email.to_ascii_lowercase();
    let (local, domain) = email.split_once('@').unwrap_or_default();
    match (identity.as_str(), local, domain) {
        ("claude" | "claude code", _, _) | (_, _, "anthropic.com") => "Claude Code",
        ("codex" | "codex cli", _, _) | (_, "codex", _) => "Codex CLI",
        ("opencode", _, _) | (_, "opencode", _) | (_, _, "opencode.ai") => "OpenCode",
        ("antigravity", _, _) | (_, "antigravity", _) => "Antigravity",
        ("cursor" | "cursor agent", _, _) | (_, "cursor", _) => "Cursor Agent",
        _ => "You",
    }
}

fn widget_card(s: &AppState, widget: Widget, activity: &Activity, pending: bool) -> El {
    let mut label = row()
        .w_full()
        .center_y()
        .justify_between()
        .child(heading(widget.title(), 14.0));
    if s.home.editing {
        label = label.child(
            button(format!("home-remove-{}", widget.id()), "Remove").on_press(
                move |s: &mut AppState| {
                    s.home.widgets.retain(|item| *item != widget);
                    save_widgets(s);
                },
            ),
        );
    }
    let total: usize = activity.contributions.iter().sum();
    let rhythm_added: i64 = activity.rhythm.iter().map(|pair| pair.0).sum();
    let rhythm_removed: i64 = activity.rhythm.iter().map(|pair| pair.1).sum();
    let content = match widget {
        Widget::NeedsYou => session_queue(s, FleetSmartList::NeedsYou),
        Widget::Review => session_queue(s, FleetSmartList::Ready),
        _ if pending && total == 0 => caption("No Git activity to show yet."),
        Widget::Contributions => {
            let today = s.home.clock.today();
            let first = today - weekday(today) as i64 - 52 * 7;
            let mut cells = row().w_full().gap(2.0);
            for week in 0..53 {
                let mut column = col().grow(1.0).min_w(0.0).gap(2.0);
                for day in 0..7 {
                    let ago = today - (first + week * 7 + day);
                    let count = activity.contributions.get(ago as usize).copied();
                    let ink = match count {
                        Some(0) => color(dark::stroke::SUBTLE),
                        Some(count) => {
                            color(dark::accent::OCEAN).alpha((0.25 + 0.15 * count as f32).min(1.0))
                        }
                        None => rune::Color::TRANSPARENT,
                    };
                    let mut cell = el().w_full().h(9.0).radius(2.0).fill(ink);
                    if let Some(count) = count {
                        cell = cell.help(format!(
                            "{} · {ago} days ago · {count} commits",
                            WEEKDAYS[day as usize]
                        ));
                    }
                    column = column.child(cell);
                }
                cells = cells.child(column);
            }
            col()
                .w_full()
                .gap(spacing::SMALL)
                .child(caption(format!("{total} commits in the past year")))
                .child(cells)
        }
        Widget::Rhythm => col()
            .w_full()
            .gap(spacing::SMALL)
            .child(caption(format!(
                "+{rhythm_added} / −{rhythm_removed} lines · last 28 days"
            )))
            .child(bars(
                activity.rhythm.iter().rev().map(|&(add, del)| add + del),
                false,
            )),
        Widget::Share => {
            let total: usize = activity.share.values().sum();
            let mut shares: Vec<_> = activity.share.iter().collect();
            shares.sort_by_key(|(name, count)| (std::cmp::Reverse(**count), **name));
            if total == 0 {
                caption("No commits in the last 30 days.")
            } else {
                shares
                    .into_iter()
                    .fold(col().gap(4.0), |rows, (name, count)| {
                        rows.child(caption(format!(
                            "{name} · {count} ({:.0}%)",
                            *count as f64 / total as f64 * 100.0
                        )))
                    })
            }
        }
        Widget::Hours => col()
            .w_full()
            .gap(spacing::SMALL)
            .child(caption("Commits by local hour · last 30 days"))
            .child(hour_grid(&activity.hours)),
        Widget::Growth => col()
            .w_full()
            .gap(spacing::SMALL)
            .child(caption(format!(
                "{:+} net lines · last 12 weeks",
                activity.growth.iter().sum::<i64>()
            )))
            .child(bars(activity.growth.iter().rev().copied(), true)),
    };
    panel()
        .key(format!("home-widget-{}", widget.id()))
        .child(label)
        .child(content)
}

fn hour_grid(hours: &[[usize; 24]; 7]) -> El {
    let peak = hours.iter().flatten().copied().max().unwrap_or(0).max(1);
    let mut grid = col().w_full().gap(2.0);
    for (weekday, hours) in WEEKDAYS.into_iter().zip(hours) {
        let mut day = row()
            .w_full()
            .gap(2.0)
            .center_y()
            .child(caption(weekday).w(26.0));
        for (hour, &count) in hours.iter().enumerate() {
            let ink = if count == 0 {
                color(dark::stroke::SUBTLE)
            } else {
                color(dark::accent::OCEAN).alpha(0.25 + 0.75 * count as f32 / peak as f32)
            };
            day = day.child(
                el().grow(1.0)
                    .min_w(0.0)
                    .h(8.0)
                    .radius(2.0)
                    .fill(ink)
                    .help(format!("{weekday} {hour:02}:00 · {count} commits")),
            );
        }
        grid = grid.child(day);
    }
    grid
}

fn bars(values: impl Iterator<Item = i64> + Clone, signed: bool) -> El {
    let max = values
        .clone()
        .map(i64::unsigned_abs)
        .max()
        .unwrap_or(1)
        .max(1);
    values.fold(
        row().w_full().h(46.0).items_end().gap(2.0),
        |bars, value| {
            let ink = match value {
                0 => color(dark::stroke::SUBTLE),
                _ if signed && value < 0 => color(dark::diff::REMOVED),
                _ => color(dark::accent::OCEAN),
            };
            bars.child(
                el().grow(1.0)
                    .min_w(0.0)
                    .radius(2.0)
                    .fill(ink)
                    .h(2.0 + 44.0 * value.unsigned_abs() as f32 / max as f32)
                    .help(value.to_string()),
            )
        },
    )
}

fn session_queue(s: &AppState, list: FleetSmartList) -> El {
    let mut sessions = list.filter(&s.sessions, &s.ci_needs_you);
    sessions.sort_by_key(|session| {
        session
            .status_changed_at_unix_ms
            .unwrap_or(session.last_active_at_unix_ms)
    });
    if sessions.is_empty() {
        return caption("No sessions in this queue.");
    }
    sessions
        .into_iter()
        .take(5)
        .fold(col().w_full().gap(4.0), |rows, session| {
            let id = session.id.clone();
            rows.child(
                button(format!("home-{}-session-{id}", list.slug()), &session.title)
                    .on_press(move |s: &mut AppState| s.select(id.clone())),
            )
        })
}
