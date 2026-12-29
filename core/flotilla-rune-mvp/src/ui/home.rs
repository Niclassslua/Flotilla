use super::*;
use flotilla_core::{
    domain::branch_display_name,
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

pub(super) mod screenshots;
pub(super) mod widgets;
pub(crate) use widgets::{gallery as widget_gallery, handle_key as handle_widget_key};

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
    fn load(git: &Git, root: &str, overview: bool, support: &std::path::Path) -> Self {
        let changes = git.diff_stat(root.into()).ok();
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
        let (mut commits, history_error) = match git.log(root.into(), None, 0, HISTORY_LIMIT) {
            Ok(commits) => (commits, None),
            Err(error) => (Vec::new(), Some(error.to_string())),
        };
        attribute(git, root, support, &mut commits);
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

/// Commit attribution (Mac `HomeInsights` resolver) as the `flotilla-agent` trailer that
/// `contributor` already reads, so every chart counts attributed commits by agent.
fn attribute(git: &Git, root: &str, support: &std::path::Path, commits: &mut [GitCommit]) {
    let Ok(store) = flotilla_core::store::CoreSessionStore::open_path(&support.join("sessions.sqlite")) else {
        return;
    };
    let shas: Vec<String> = commits.iter().map(|commit| commit.sha.clone()).collect();
    let found = flotilla_core::git::attribution::attributions(&store, git, support, &shas, root, &[]);
    for commit in commits.iter_mut() {
        if let Some(attribution) = found.get(&commit.sha) {
            commit.trailers.insert("flotilla-agent".into(), attribution.agent.case_name().into());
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
    importing_workspace: bool,
    pub(crate) grid: widgets::Grid,
}

impl Default for Home {
    fn default() -> Self {
        Self {
            repositories: HashMap::new(),
            worker: None,
            clock: Clock::utc(),
            import_path: None,
            importing_workspace: false,
            grid: widgets::Grid::default(),
        }
    }
}

impl Home {
    pub(crate) fn load_widgets(&mut self, support: &Path) {
        self.grid.load(support);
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
    let mut changed = widgets::poll_feeds(s);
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
        let support = std::path::PathBuf::from(&s.service.tmux.support_dir);
        std::thread::spawn(move || {
            let git = Git::new(None, HashMap::new());
            let repository = Repository::load(&git, &root, overview, &support);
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

/// Weekday-first date order for a POSIX locale name, like the Mac's
/// locale-formatted "Monday, 7. December" / "Monday, December 7".
fn date_format(locale: &str) -> &'static str {
    let tag = locale.split(['.', '@']).next().unwrap_or_default();
    let (language, region) = tag.split_once('_').unwrap_or((tag, ""));
    match (language, region) {
        ("" | "C" | "POSIX", _) | ("en", "US" | "CA" | "PH") => "%A, %B %e",
        ("de" | "da" | "nb" | "nn" | "no" | "fi" | "cs" | "sk" | "pl" | "hu", _) => "%A, %e. %B",
        _ => "%A %e %B",
    }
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
        let locale = ["LC_ALL", "LC_TIME", "LANG"]
            .iter()
            .find_map(|key| std::env::var(key).ok().filter(|value| !value.is_empty()))
            .unwrap_or_default();
        // `date` already translates names for LC_TIME; only the order is ours.
        let output = std::process::Command::new("date")
            .arg(format!("+%z|{}", date_format(&locale)))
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

    /// Seconds since 1970 shifted into local time.
    pub(super) fn shift(&self, seconds: i64) -> i64 {
        seconds.saturating_add(self.offset)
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
        .font(rune::TextStyle::new(size, 600.0).family(theme::BODY.family))
        .wrap()
}

pub(super) fn project_mark(s: &AppState, project: &CoreProjectRecord, size: f32) -> El {
    let mark = match &project.icon {
        Some(CoreProjectIcon::Emoji { value }) => text(value),
        Some(CoreProjectIcon::Custom { data }) if s.assets.is_some() => {
            let image = s.assets.as_ref().unwrap().cache.load_scaled(data.as_slice(), size, 2.0);
            el().size(size, size).clip_rounded(radii::MEDIUM)
                .pixels_fit(image.pixels(), rune::SurfaceFit::Fill)
        }
        Some(CoreProjectIcon::Symbol { name })
            if s.assets
                .as_ref()
                .is_some_and(|assets| assets.icons.contains_key(project_identity::symbol(name))) =>
        {
            icon(s, project_identity::symbol(name), size * 0.6)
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
    let accent = project_accent(project);
    el().size(size, size)
        .center()
        .radius(radii::MEDIUM)
        .fill(theme::color(accent).alpha(0.16))
        .border(borders::HAIRLINE, theme::color(accent).alpha(0.26))
        .child(mark)
}

fn project_accent(project: &CoreProjectRecord) -> u32 {
    project
        .accent_color
        .as_deref()
        .map(|value| value.trim_start_matches('#'))
        .filter(|value| value.len() == 6)
        .and_then(|value| u32::from_str_radix(value, 16).ok())
        .unwrap_or(dark::text::INTERACTIVE)
}

fn plural(count: usize, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

/// A project as the Mac `HomeProjectCard` draws it: name and path, then branch and
/// worktrees with a hint of live sessions, then the repository's loose ends as pills.
fn project_card(s: &AppState, project: &CoreProjectRecord, activity: ProjectActivity) -> El {
    let repo = s.home.repository(project);
    let id = project.id.clone();
    let small = rune::TextStyle::new(12.0, 500.0).family(theme::BODY.family);
    let muted = color(dark::text::MUTED);

    let header = row()
        .w_full()
        .center_y()
        .gap(spacing::MEDIUM)
        .child(project_identity::editable_mark(s, project, 38.0, true))
        .child(
            col()
                .min_w(0.0)
                .grow(1.0)
                .gap(3.0)
                .child(
                    text(&project.name)
                        .font(rune::TextStyle::new(18.0, 600.0).family(theme::BODY.family))
                        .w_full()
                        .truncate(),
                )
                .child(
                    caption(onboarding::tilde(Path::new(&project.root_path)))
                        .font(theme::MONO_CAPTION)
                        .color(muted)
                        .w_full()
                        .truncate_middle(),
                ),
        );

    let mut meta = row().w_full().h(18.0).center_y().gap(spacing::MEDIUM);
    if let Some(branch) = repo.and_then(|repo| repo.branch.clone()) {
        meta = meta.child(
            row()
                .center_y()
                .gap(5.0)
                .shrink()
                .help(&branch)
                .child(icon(s, "git-branch", 11.0))
                .child(
                    caption(branch_display_name(branch))
                        .font(rune::TextStyle { weight: 500.0, ..theme::MONO_CAPTION })
                        .min_w(0.0)
                        .truncate_middle(),
                ),
        );
    }
    let worktrees = repo.map_or(activity.worktrees, |repo| {
        repo.worktrees.iter().filter(|row| !row.tree.is_main_worktree).count()
    });
    if worktrees > 0 {
        meta = meta.child(
            row()
                .center_y()
                .gap(5.0)
                .child(icon(s, "layers", 11.0).pixels_tint(muted))
                .child(caption(plural(worktrees, "worktree")).font(rune::TextStyle { weight: 400.0, ..small }).color(muted)),
        );
    }
    meta = meta.child(el().grow(1.0));
    if activity.needs_you > 0 {
        meta = meta.child(project_signal(format!("{} needs you", activity.needs_you), dark::status::WAITING));
    }
    if activity.working > 0 {
        meta = meta.child(project_signal(format!("{} working", activity.working), dark::status::WORKING));
    }

    let pill = |glyph: &str, label: String, rgb: u32| {
        row()
            .center_y()
            .gap(6.0)
            .h(26.0)
            .px(spacing::SMALL + 2.0)
            .radius(13.0)
            .fill(color(rgb).alpha(0.13))
            .child(icon(s, glyph, 10.0).pixels_tint(color(rgb)))
            .child(text(label).font(small).color(color(rgb)))
    };
    let mut status = row().w_full().flex_wrap().gap(spacing::SMALL);
    match repo {
        Some(Repository { changes: Some(stat), unpushed, .. }) => {
            let unpushed = unpushed.unwrap_or(0);
            if stat.files == 0 && unpushed == 0 {
                status = status.child(pill("check", "Clean".into(), dark::status::WORKING));
            }
            if stat.files > 0 {
                // Line counts only when there are lines: untracked folders and binaries have none.
                let lines = [(stat.additions, '+', dark::diff::ADDED), (stat.deletions, '\u{2212}', dark::diff::REMOVED)];
                status = status.child(
                    pill("pencil", format!("{} uncommitted", stat.files), WARNING).children(
                        lines
                            .into_iter()
                            .filter(|(count, ..)| *count > 0)
                            .map(|(count, sign, rgb)| {
                                text(format!("{sign}{}", widgets::charts::compact(count))).font(small).color(color(rgb))
                            }),
                    ),
                );
            }
            if unpushed > 0 {
                status = status.child(pill("arrow-up", format!("{unpushed} unpushed"), READY));
            }
        }
        Some(_) => status = status.child(caption("Git unavailable").color(muted)),
        None if !s.fixture => status = status.h(26.0).center_y().child(caption("Reading repository…").color(muted)),
        None => {}
    }

    let tint = theme::color(project_accent(project));
    button_content(format!("home-project-{id}"), &project.name)
        .hover_group()
        .w_full()
        .min_w(0.0)
        .max_w(420.0)
        .padding(spacing::LARGE + 2.0)
        .radius(16.0)
        .fill(color(dark::surfaces::PANEL))
        .hover_fill(color(dark::surfaces::PANEL))
        .border(borders::HAIRLINE, rune::Color::WHITE.alpha(0.08))
        .hover_border(tint.alpha(0.55))
        .child(
            col()
                .w_full()
                .min_w(0.0)
                .gap(spacing::MEDIUM)
                .child(header)
                .child(meta)
                .child(status),
        )
        .on_press(move |s: &mut AppState| s.navigate(Destination::Project(id.clone())))
}

/// The Mac's `FlotillaColors.warning` and `statusReady`, which have no design token.
const WARNING: u32 = 0xffcc00;
const READY: u32 = 0x42b8eb;

fn project_signal(label: String, rgb: u32) -> El {
    row()
        .center_y()
        .gap(5.0)
        .child(el().size(6.0, 6.0).radius(3.0).fill(color(rgb)))
        .child(caption(label).font(rune::TextStyle::new(12.0, 500.0).family(theme::BODY.family)))
}

fn import_project(s: &mut AppState) {
    let Some(edit) = &s.home.import_path else {
        return;
    };
    let path = edit.text.trim().to_owned();
    if !path.is_empty() {
        s.request(if s.home.importing_workspace {
            Request::ImportWorkspace { path }
        } else {
            Request::ImportProject { path }
        });
    }
}

pub(super) fn view(s: &AppState, reduced_motion: bool) -> El {
    let clock = &s.home.clock;
    let greeting = match clock.hour(clock.now) {
        5..=11 => "Good morning",
        12..=16 => "Good afternoon",
        17..=22 => "Good evening",
        _ => "Working late",
    };
    let greeting = user_first_name().map_or_else(|| greeting.into(), |name| format!("{greeting}, {name}"));
    let projects = projects_by_activity(&s.projects, &s.sessions, &s.ci_needs_you);
    let add_project = button_content("projects-import", "Add Project")
        .px(spacing::MEDIUM)
        .h(32.0)
        .fill(color(dark::accent::OCEAN))
        .hover_fill(theme::color(0xc03c10))
        .focus_border(color(dark::text::PRIMARY))
        .disabled(!s.ready || s.fixture || s.busy)
        .child(icon(s, "plus", 14.0).pixels_tint(rune::Color::WHITE))
        .child(
            text("Add Project")
                .font(theme::LABEL)
                .color(rune::Color::WHITE),
        )
        .on_press_tx(|s: &mut AppState, tx| {
            s.home.importing_workspace = false;
            s.home.import_path = Some(TextEdit::new(""));
            tx.focus("home-import-path", true);
        });
    let import_workspace = button_content("home-import-workspace", "Import Workspace")
        .px(spacing::MEDIUM)
        .h(32.0)
        .fill(color(dark::surfaces::ELEVATED))
        .border(borders::HAIRLINE, color(dark::stroke::SUBTLE))
        .focus_border(color(dark::text::PRIMARY))
        .disabled(s.fixture || s.busy)
        .child(icon(s, "import", 14.0))
        .child(text("Import Workspace").font(theme::LABEL))
        .on_press_tx(|s: &mut AppState, tx| {
            s.home.importing_workspace = true;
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
                text(projects.len().to_string())
                    .font(rune::TextStyle::new(15.0, 500.0).family(theme::BODY.family))
                    .color(color(dark::text::MUTED))
            })),
    );
    if !empty {
        header = header.child(
            row()
                .gap(spacing::SMALL)
                .child(import_workspace.clone())
                .child(add_project.clone()),
        );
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
                        .child(
                            caption("YOUR WORK STARTS HERE")
                                .font(rune::TextStyle::new(10.0, 700.0).tracking(1.2).family(theme::MONO_CAPTION.family))
                                .color(color(dark::accent::OCEAN)),
                        )
                        .child(heading("Bring your projects aboard", 24.0))
                        .child(caption("Add a local repository to see its branches, changes, and sessions together in one place.").wrap())
                        .child(row().gap(spacing::SMALL).child(add_project).child(import_workspace)),
                )
                .child(
                    // Two tilted cards behind a folder-plus, like the Mac launchpad.
                    el().size(200.0, 150.0)
                        .child(
                            el().pin(Some(14.0), Some(17.0), None, None)
                                .size(172.0, 116.0)
                                .radius(16.0)
                                .border(borders::THIN, color(dark::stroke::MEDIUM))
                                .border_dash(5.0, 5.0)
                                .rotate(-7f32.to_radians()),
                        )
                        .child(
                            el().pin(Some(18.0), Some(21.0), None, None)
                                .size(164.0, 108.0)
                                .radius(14.0)
                                .fill(color(dark::surfaces::ELEVATED))
                                .border(borders::THIN, color(dark::stroke::SUBTLE))
                                .rotate(5f32.to_radians()),
                        )
                        .child(
                            el().pin(Some(80.0), Some(55.0), None, None)
                                .child(icon(s, "folder-plus", 40.0).pixels_tint(color(dark::accent::OCEAN))),
                        ),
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
                    field(edit, "home-import-path", if s.home.importing_workspace { "Workspace folder path" } else { "Project folder path" })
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
                                tx.focus(if s.home.importing_workspace { "home-import-workspace" } else { "projects-import" }, true);
                                true
                            }
                            _ => false,
                        }),
                )
                .child(
                    button("home-import-browse", "Browse…")
                        .disabled(s.busy)
                        .on_press_tx(|_: &mut AppState, tx| {
                            tx.open_folder(rune::FileDialogOptions::default(), |s: &mut AppState, result, _| {
                                match result {
                                    Ok(Some(path)) if s.home.import_path.is_some() => {
                                        s.home.import_path = Some(TextEdit::new(path.to_string_lossy()));
                                    }
                                    Err(error) => s.message = Some(error.to_string()),
                                    _ => {}
                                }
                            });
                        }),
                )
                .child(
                    button("home-import-submit", if s.home.importing_workspace { "Scan and Import" } else { "Add" })
                        .disabled(s.busy || edit.text.trim().is_empty())
                        .on_press(import_project),
                )
                .child(
                    button("home-import-cancel", "Cancel")
                        .disabled(s.busy)
                        .on_press_tx(|s: &mut AppState, tx| {
                            s.home.finish_import();
                            tx.focus(if s.home.importing_workspace { "home-import-workspace" } else { "projects-import" }, true);
                        }),
                ),
        );
    }
    if !s.ready {
        recent = recent.child(caption("Waiting for session storage…").role("status"));
    } else if !empty {
        recent = recent.child(projects.into_iter().fold(
            el().w_full().auto_fill_columns(340.0).gap(spacing::LARGE),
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
        body = body.child(widgets::section(s, reduced_motion));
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

struct Activity {
    contributions: [usize; 371],
    /// Lines added/removed per day, today first, over the widget's window.
    lines: Vec<(i64, i64)>,
    share: HashMap<&'static str, usize>,
    share_lines: HashMap<&'static str, (i64, i64)>,
    hours: [[usize; 24]; 7],
    /// Net lines per week, this week first.
    growth: Vec<i64>,
    today_hours: [usize; 24],
}

impl Activity {
    fn collect<'a>(clock: &Clock, commits: impl Iterator<Item = &'a GitCommit>, window: usize) -> Self {
        let mut activity = Self {
            contributions: [0; 371],
            lines: vec![(0, 0); window.max(1)],
            share: HashMap::new(),
            share_lines: HashMap::new(),
            hours: [[0; 24]; 7],
            growth: vec![0; (window / 7).max(1)],
            today_hours: [0; 24],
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
            if ago == 0 {
                activity.today_hours[clock.hour(stamp)] += 1;
            }
            if ago <= 52 * 7 + weekday(today) {
                activity.contributions[ago] += 1;
            }
            if let Some((added, removed)) = activity.lines.get_mut(ago) {
                *added += commit.stat.additions;
                *removed += commit.stat.deletions;
            }
            if ago < window {
                *activity.share.entry(contributor(commit)).or_default() += 1;
                let lines = activity.share_lines.entry(contributor(commit)).or_default();
                lines.0 += commit.stat.additions;
                lines.1 += commit.stat.deletions;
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
            "pi" => Some("Pi"),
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
        ("pi", _, _) | (_, _, "pi.dev") => "Pi",
        _ => "You",
    }
}


/// First word of the account's full name, else the capitalized username. Looked up once.
fn user_first_name() -> Option<&'static str> {
    static NAME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let user = std::env::var("USER").ok();
        let run = |program: &str, args: &[&str]| {
            std::process::Command::new(program)
                .args(args)
                .output()
                .ok()
                .filter(|output| output.status.success())
                .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        };
        // macOS: `id -F` prints the full name. Linux: GECOS is passwd's fifth field.
        let gecos = if cfg!(target_os = "macos") {
            run("id", &["-F"])
        } else {
            user.as_deref()
                .and_then(|user| run("getent", &["passwd", user]))
                .and_then(|line| line.split(':').nth(4).map(str::to_owned))
        };
        first_name(gecos.as_deref(), user.as_deref())
    })
    .as_deref()
}

fn first_name(gecos: Option<&str>, user: Option<&str>) -> Option<String> {
    let full = gecos.and_then(|gecos| gecos.split(',').next()).map(str::trim);
    if let Some(first) = full.and_then(|full| full.split_whitespace().next()) {
        return Some(first.to_owned());
    }
    let user = user.filter(|user| !user.is_empty())?;
    let mut chars = user.chars();
    Some(chars.next()?.to_uppercase().chain(chars).collect())
}

#[cfg(test)]
mod date_format_tests {
    #[test]
    fn orders_by_locale() {
        assert_eq!(super::date_format("en_US.UTF-8"), "%A, %B %e");
        assert_eq!(super::date_format(""), "%A, %B %e");
        assert_eq!(super::date_format("de_DE.UTF-8"), "%A, %e. %B");
        assert_eq!(super::date_format("en_GB.UTF-8"), "%A %e %B");
    }
}

#[cfg(test)]
mod first_name_tests {
    use super::first_name;

    #[test]
    fn prefers_gecos_first_name_then_capitalized_user() {
        assert_eq!(first_name(Some("Niclas Frey,,,"), Some("niclasfrey")).as_deref(), Some("Niclas"));
        assert_eq!(first_name(Some(""), Some("niclasfrey")).as_deref(), Some("Niclasfrey"));
        assert_eq!(first_name(None, None), None);
    }
}
