use super::{
    home::{day_name, heading, panel, Clock, Repository},
    *,
};
use flotilla_core::{
    git::{GitCommit, GitWorktree},
    present::sidebar::relative_activity,
    session::lifecycle::now_unix_ms,
    store::CoreProjectRecord,
};

const WEEK_MS: i64 = 7 * 86_400_000;
const COMMIT_PREVIEW: usize = 30;
const WORKTREE_PREVIEW: usize = 12;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct GitContext {
    pub(crate) changes: bool,
    pub(crate) worktree: Option<String>,
    pub(crate) commit: Option<String>,
}

#[derive(Default)]
pub(crate) struct Overview {
    expanded_worktrees: HashMap<String, bool>,
}

pub(super) fn view(s: &AppState, id: &str) -> El {
    let root = col()
        .key("project-overview")
        .label("Project Overview")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .scroll(rune::ScrollSpec::default());
    let Some(project) = s.projects.iter().find(|project| project.id == id) else {
        return root.child(caption("This project is unavailable.").padding(32.0));
    };
    let sessions: Vec<_> = s
        .sessions
        .iter()
        .filter(|session| session.project_id.as_deref() == Some(id))
        .collect();
    let repo = s.home.repository(project);
    let commits = repo.map_or(&[][..], |repo| repo.commits.as_slice());
    let days = commit_week(s.home.clock(), commits);
    let cutoff = now_unix_ms() - WEEK_MS;
    let active = sessions
        .iter()
        .filter(|session| {
            session
                .last_active_at_unix_ms
                .max(session.created_at_unix_ms)
                >= cutoff
        })
        .count();
    let details = col()
        .w(560.0)
        .min_w(0.0)
        .grow(1.0)
        .child(masthead(
            s,
            project,
            repo,
            days.iter().map(|day| day.count).sum(),
        ))
        .child(
            col()
                .w_full()
                .padding(24.0)
                .items_center()
                .child(
                    col()
                        .w_full()
                        .max_w(820.0)
                        .gap(spacing::MEDIUM)
                        .child(feed(s, project, &sessions, commits, repo)),
                ),
        );
    root.child(
        row()
            .w_full()
            .min_h(0.0)
            .grow(1.0)
            .items_start()
            .child(details)
            .child(
                context(s, project, repo, &sessions, &days, active)
                    .w(344.0)
                    .max_w(344.0)
                    .min_w(0.0),
            ),
    )
}

fn git_link(
    key: impl Into<String>,
    label: &str,
    project: &CoreProjectRecord,
    context: GitContext,
) -> El {
    let id = project.id.clone();
    button_content(key, label).on_press(move |s: &mut AppState| {
        s.navigate(Destination::ProjectGitContext(id.clone(), context.clone()));
    })
}

fn masthead(
    s: &AppState,
    project: &CoreProjectRecord,
    repo: Option<&Repository>,
    commits: usize,
) -> El {
    let branch = repo.and_then(|repo| repo.branch.as_deref());
    let branch_label = branch.map_or_else(|| "—".to_owned(), |b| flotilla_core::domain::branch_display_name(b.to_owned()));
    let mono = rune::TextStyle::new(12.0, 400.0).family(theme::MONO_CAPTION.family);
    let dot = || caption("·").font(mono).color(color(dark::stroke::MEDIUM));
    let segment = |key: &str, label: &str, changes: bool| {
        git_link(key.to_owned(), label, project, GitContext { changes, ..GitContext::default() })
            .padding(0.0)
            .fill(rune::Color::TRANSPARENT)
    };
    let stat = repo.and_then(|repo| repo.changes.clone()).unwrap_or_default();
    let unpushed = repo.and_then(|repo| repo.unpushed).unwrap_or(0);
    // Mac `instrumentRow`: branch · ↑unpushed · churn or clean · files · commits/wk.
    let mut instruments = row()
        .w_full()
        .flex_wrap()
        .center_y()
        .gap(spacing::SMALL)
        .pl(42.0 + spacing::MEDIUM)
        .child(
            segment("project-overview-git", &branch_label, false)
                .gap(5.0)
                .child(icon(s, "git-branch", 11.0))
                .child(caption(&branch_label).font(mono)),
        );
    if unpushed > 0 {
        instruments = instruments.child(dot()).child(
            segment("project-overview-unpushed", &format!("{unpushed} unpushed"), false)
                .child(caption(format!("↑{unpushed}")).font(mono).color(color(dark::status::REVIEW))),
        );
    }
    let clean = stat.additions == 0 && stat.deletions == 0;
    instruments = instruments.children(repo.is_some().then(dot)).children(repo.is_some().then(|| if clean {
        segment("project-overview-diff", "Working tree clean", true).child(caption("clean").font(mono).color(color(dark::status::WORKING)))
    } else {
        segment("project-overview-diff", &format!("+{} −{}", stat.additions, stat.deletions), true)
            .gap(6.0)
            .child(caption(format!("+{}", stat.additions)).font(mono).color(color(dark::diff::ADDED)))
            .child(caption(format!("−{}", stat.deletions)).font(mono).color(color(dark::diff::REMOVED)))
    }));
    if stat.files > 0 {
        let files = quantity(stat.files as usize, "file", "files");
        instruments = instruments.child(dot()).child(segment("project-overview-files", &files, true).child(caption(&files).font(mono)));
    }
    if commits > 0 && repo.is_some_and(|repo| repo.history_error.is_none()) {
        let label = format!("{}/wk", quantity(commits, "commit", "commits"));
        instruments = instruments.child(dot()).child(segment("project-overview-commits", &label, false).child(caption(&label).font(mono)));
    }
    col()
        .key("project-overview-masthead")
        .w_full()
        .gap(spacing::MEDIUM)
        .px(28.0)
        .py(20.0)
        .border_sides([0.0, 0.0, borders::HAIRLINE, 0.0], color(dark::stroke::SUBTLE))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(spacing::MEDIUM)
                .child(super::project_identity::editable_mark(s, project, 42.0, false))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(heading(&project.name, 26.0))
                        .child(
                            caption(&project.root_path)
                                .font(theme::MONO_CAPTION)
                                .w_full()
                                .truncate(),
                        ),
                )
                .child({
                    let id = project.id.clone();
                    button("project-shared-sessions", "Shared Sessions…").on_press_tx(move |s: &mut AppState, tx| {
                        super::share::open_import(s, Some(id.clone()), tx)
                    })
                }),
        )
        .child(instruments)
}

enum Entry<'a> {
    Session(&'a CoreSessionRecord),
    Commit(&'a GitCommit),
}

impl Entry<'_> {
    fn timestamp(&self) -> i64 {
        match self {
            Self::Session(session) => session.last_active_at_unix_ms,
            Self::Commit(commit) => (commit.author_date * 1000.0) as i64,
        }
    }

    fn needs_you(&self) -> bool {
        matches!(self, Self::Session(session) if session.status == Some(SessionStatus::WaitingForInput))
    }
}

fn feed(
    s: &AppState,
    project: &CoreProjectRecord,
    sessions: &[&CoreSessionRecord],
    commits: &[GitCommit],
    repo: Option<&Repository>,
) -> El {
    let mut entries: Vec<_> = sessions
        .iter()
        .map(|session| Entry::Session(session))
        .chain(commits.iter().take(COMMIT_PREVIEW).map(Entry::Commit))
        .collect();
    entries.sort_by_key(|entry| {
        (
            std::cmp::Reverse(entry.needs_you()),
            std::cmp::Reverse(entry.timestamp()),
        )
    });
    let clock = s.home.clock();
    let mut group = "";
    // Only the first session that needs you or is working gets the accent; the rest stay quiet rows.
    let mut hero_shown = false;
    let mut feed = col()
        .key("project-overview-feed")
        .label("Activity")
        .w_full();
    if !s.fixture && repo.is_none() {
        feed = feed.child(caption("Loading commits…").role("status"));
    } else if let Some(error) = repo.and_then(|repo| repo.history_error.as_ref()) {
        feed = feed.child(
            caption("Commit history is unavailable.")
                .role("status")
                .help(error),
        );
    } else if entries.is_empty() {
        feed = feed.child(
            panel()
                .w_full()
                .child(heading("No activity yet", 16.0))
                .child(caption("Sessions and commits for this project will appear here.").wrap()),
        );
    }
    for entry in entries {
        let day = clock.day(entry.timestamp().div_euclid(1000));
        let label = if entry.needs_you() {
            "Needs you"
        } else {
            match clock.today() - day {
                0 => "Today",
                1 => "Yesterday",
                2..=6 => day_name(day),
                _ => "Earlier",
            }
        };
        if label != group {
            let band = section_label(label).pb(spacing::SMALL).pt(if group.is_empty() { 0.0 } else { spacing::LARGE });
            feed = feed.child(if label == "Needs you" { band.color(color(dark::status::WAITING)) } else { band });
            group = label;
        }
        let time = relative_activity(entry.timestamp(), now_unix_ms());
        let hero = !hero_shown
            && matches!(&entry, Entry::Session(session) if matches!(
                session.status,
                Some(SessionStatus::WaitingForInput | SessionStatus::Working)
            ));
        hero_shown |= hero;
        // Mac `node(for:hero:)`: a status dot for sessions (ringed on the hero), a hollow ring for commits.
        let node = match &entry {
            Entry::Session(session) => {
                let ink = status_ink(present_status(session.status, session.waiting_reason).color);
                let size = if hero { 10.0 } else { 8.0 };
                let mut node = el().size(17.0, 17.0).center().radius(8.5);
                if hero {
                    node = node.border(3.0, ink.alpha(0.30));
                }
                node.child(el().size(size, size).radius(size / 2.0).fill(ink))
            }
            Entry::Commit(_) => el().size(17.0, 17.0).center().child(el().size(8.0, 8.0).radius(4.0).border(1.5, color(dark::text::MUTED))),
        };
        feed = feed.child(
            row()
                .w_full()
                .gap(spacing::SMALL)
                .items_stretch()
                .child(
                    row()
                        .w(42.0)
                        .justify_end()
                        .pt(spacing::SMALL)
                        .child(caption(time).font(rune::TextStyle::new(11.0, 400.0).family(theme::MONO_CAPTION.family)).color(color(dark::text::MUTED))),
                )
                .child(
                    col()
                        .w(20.0)
                        .items_center()
                        .child(el().w(1.5).h(6.0).fill(color(dark::stroke::MEDIUM)))
                        .child(node)
                        .child(el().w(1.5).grow(1.0).fill(color(dark::stroke::MEDIUM))),
                )
                .child(entry_row(s, project, entry, hero)),
        );
    }
    if commits.len() > COMMIT_PREVIEW {
        let label = format!(
            "{} earlier commits · Open history",
            commits.len() - COMMIT_PREVIEW
        );
        feed = feed.child(
            git_link(
                "project-overview-history",
                &label,
                project,
                GitContext::default(),
            )
            .child(caption(label)),
        );
    }
    feed
}

fn last_output(scrollback: &[u8]) -> Option<String> {
    use alacritty_terminal::vte::{Parser, Perform};

    #[derive(Default)]
    struct Line(String);

    impl Perform for Line {
        fn print(&mut self, character: char) {
            self.0.push(character);
        }
    }

    scrollback
        .rsplit(|byte| matches!(byte, b'\n' | b'\r'))
        .find_map(|bytes| {
            if bytes.is_empty() {
                return None;
            }
            let mut line = Line::default();
            Parser::new().advance(&mut line, bytes);
            let text = line.0.trim();
            (!text.is_empty()).then(|| text.chars().take(240).collect())
        })
}

fn entry_row(s: &AppState, project: &CoreProjectRecord, entry: Entry<'_>, hero: bool) -> El {
    match entry {
        Entry::Session(session) => {
            let id = session.id.clone();
            let ink = status_ink(present_status(session.status, session.waiting_reason).color);
            let mut title = row()
                .w_full()
                .center_y()
                .gap(spacing::SMALL)
                .child(
                    text(&session.title)
                        .font(rune::TextStyle::new(if hero { 16.0 } else { 14.0 }, 600.0).family(theme::BODY.family))
                        .color(color(if hero { dark::text::PRIMARY } else { dark::text::SECONDARY }))
                        .min_w(0.0)
                        .truncate(),
                );
            if let Some(worktree) = &session.worktree {
                title = title.child(
                    caption(flotilla_core::domain::branch_display_name(worktree.branch_name.clone()))
                        .font(rune::TextStyle::new(10.0, 400.0).family(theme::MONO_CAPTION.family))
                        .color(color(dark::text::MUTED))
                        .max_w(200.0)
                        .truncate_middle(),
                );
            }
            title = title
                .child(el().grow(1.0))
                .children(s.diff_stats.get(&id).map(super::project_git::stat_chips))
                .child(badge(session, false))
                .child(caption(session.agent.display_name()).font(rune::TextStyle::new(11.0, 400.0).family(theme::BODY.family)));
            let live = matches!(session.status, Some(SessionStatus::Working | SessionStatus::WaitingForInput));
            let second = if live {
                last_output(&session.terminal_scrollback).map(|line| caption(line).font(rune::TextStyle::new(11.0, 400.0).family(theme::MONO_CAPTION.family)).color(color(dark::text::MUTED)).w_full().truncate())
            } else {
                (!session.goal.is_empty()).then(|| caption(&session.goal).font(rune::TextStyle::new(12.0, 400.0).family(theme::BODY.family)).color(color(dark::text::MUTED)).w_full().truncate())
            };
            button_content(format!("project-feed-session-{id}"), &session.title)
                .grow(1.0)
                .min_w(0.0)
                .mb(spacing::LARGE)
                .px(if hero { spacing::MEDIUM } else { 0.0 })
                .py(if hero { spacing::SMALL + 2.0 } else { 0.0 })
                .radius(radii::MEDIUM)
                .fill(if hero { ink.alpha(0.10) } else { rune::Color::TRANSPARENT })
                .border(borders::THIN, if hero { ink.alpha(0.28) } else { rune::Color::TRANSPARENT })
                .child(col().w_full().min_w(0.0).gap(if hero { 5.0 } else { 4.0 }).child(title).children(second))
                .on_press(move |s: &mut AppState| s.select(id.clone()))
        }
        Entry::Commit(commit) => git_link(
            format!("project-feed-commit-{}", commit.sha),
            &commit.subject,
            project,
            GitContext {
                commit: Some(commit.sha.clone()),
                ..GitContext::default()
            },
        )
        .grow(1.0)
        .min_w(0.0)
        .padding(0.0)
        .pt(1.0)
        .mb(spacing::LARGE)
        .items_start()
        .fill(rune::Color::TRANSPARENT)
        .child(text(&commit.subject).font(rune::TextStyle::new(13.0, 400.0).family(theme::BODY.family)).color(color(dark::text::SECONDARY)).grow(1.0).min_w(0.0).truncate())
        .child(diff_badge(Some(&commit.stat)))
        .child(caption(&commit.short_sha).font(rune::TextStyle::new(11.0, 400.0).family(theme::MONO_CAPTION.family)).color(color(dark::text::MUTED))),
    }
}

#[derive(Default)]
struct CommitDay<'a> {
    count: usize,
    additions: i64,
    deletions: i64,
    newest: Option<&'a GitCommit>,
}

fn commit_week<'a>(clock: &Clock, commits: &'a [GitCommit]) -> [CommitDay<'a>; 7] {
    let mut days: [CommitDay; 7] = Default::default();
    for commit in commits {
        let ago = clock.today() - clock.day(commit.author_date as i64);
        if (0..7).contains(&ago) {
            let day = &mut days[6 - ago as usize];
            day.count += 1;
            day.additions += commit.stat.additions;
            day.deletions += commit.stat.deletions;
            if day
                .newest
                .is_none_or(|newest| newest.author_date < commit.author_date)
            {
                day.newest = Some(commit);
            }
        }
    }
    days
}

fn section_label(label: &str) -> El {
    caption(label.to_uppercase())
        .font(rune::TextStyle::new(11.0, 600.0).tracking(0.6).family(theme::BODY.family))
        .color(color(dark::text::MUTED))
}

/// Mac `DiffBar`: additions and deletions share the width in proportion.
fn diff_bar(stat: &GitDiffStat, height: f32) -> El {
    row()
        .w_full()
        .h(height)
        .gap(2.0)
        .radius(height / 2.0)
        .fill(color(dark::stroke::SUBTLE))
        .children((stat.additions > 0).then(|| el().grow(stat.additions as f32).h_full().radius(height / 2.0).fill(color(dark::diff::ADDED))))
        .children((stat.deletions > 0).then(|| el().grow(stat.deletions as f32).h_full().radius(height / 2.0).fill(color(dark::diff::REMOVED))))
}

fn count_chip(label: &str, ink: u32) -> El {
    caption(label)
        .font(rune::TextStyle::new(10.0, 500.0).family(theme::MONO_CAPTION.family))
        .color(color(ink))
        .px(5.0)
        .py(2.0)
        .radius(8.0)
        .fill(color(ink).alpha(0.12))
}

fn context(
    s: &AppState,
    project: &CoreProjectRecord,
    repo: Option<&Repository>,
    sessions: &[&CoreSessionRecord],
    days: &[CommitDay; 7],
    active: usize,
) -> El {
    let stat = repo.and_then(|repo| repo.changes.clone()).unwrap_or_default();
    let unpushed = repo.and_then(|repo| repo.unpushed).unwrap_or(0);
    let branch = repo.and_then(|repo| repo.branch.clone()).map_or_else(|| "—".to_owned(), flotilla_core::domain::branch_display_name);
    let mono = |size: f32, weight: f32| rune::TextStyle::new(size, weight).family(theme::MONO_CAPTION.family);
    let mut block = col()
        .w_full()
        .gap(spacing::SMALL)
        .child(row().w_full().center_y().child(section_label("Working tree").grow(1.0)).child(icon(s, "chevron-right", 9.0).pixels_tint(color(dark::text::MUTED))))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(6.0)
                .child(icon(s, "git-branch", 11.0))
                .child(text(&branch).font(mono(13.0, 500.0)).min_w(0.0).truncate_middle())
                .child(el().grow(1.0))
                .children((unpushed > 0).then(|| count_chip(&format!("↑{unpushed}"), dark::status::REVIEW))),
        );
    block = if repo.is_none() {
        block
    } else if stat.additions == 0 && stat.deletions == 0 {
        block.child(
            row()
                .center_y()
                .gap(6.0)
                .child(icon(s, "circle-check", 11.0).pixels_tint(color(dark::status::WORKING)))
                .child(caption("Working tree clean").font(rune::TextStyle::new(12.0, 400.0).family(theme::BODY.family))),
        )
    } else {
        block.child(diff_bar(&stat, 8.0)).child(
            row()
                .w_full()
                .gap(8.0)
                .child(caption(format!("+{}", stat.additions)).font(mono(12.0, 400.0)).color(color(dark::diff::ADDED)))
                .child(caption(format!("−{}", stat.deletions)).font(mono(12.0, 400.0)).color(color(dark::diff::REMOVED)))
                .child(el().grow(1.0))
                .child(caption(quantity(stat.files as usize, "file", "files")).font(mono(12.0, 400.0)).color(color(dark::text::MUTED))),
        )
    };
    let working_tree = git_link(
        "project-working-tree",
        "Working tree",
        project,
        GitContext {
            changes: true,
            ..GitContext::default()
        },
    )
    .w_full()
    .padding(spacing::LARGE)
    .radius(0.0)
    .fill(rune::Color::TRANSPARENT)
    .child(block);
    let section_rule = || el().w_full().h(borders::HAIRLINE).fill(color(dark::stroke::SUBTLE));
    col()
        .key("project-context")
        .label("Project context")
        .h_full()
        .fill(color(dark::surfaces::PANEL))
        .border_sides([0.0, 0.0, 0.0, borders::HAIRLINE], color(dark::stroke::SUBTLE))
        .child(working_tree)
        .child(section_rule())
        .child(worktrees(s, project, repo, sessions).padding(spacing::MEDIUM))
        .child(section_rule())
        .child(week_chart(s.home.clock(), project, days, active).padding(spacing::LARGE))
}

fn week_chart(
    clock: &Clock,
    project: &CoreProjectRecord,
    days: &[CommitDay; 7],
    active: usize,
) -> El {
    let max = days.iter().map(|day| day.count).max().unwrap_or(1).max(1);
    let mut bars = row().w_full().gap(3.0).items_end();
    for (index, day) in days.iter().enumerate() {
        let weekday = day_name(clock.today() - (6 - index) as i64);
        let today = index == 6;
        let label = format!("{} · {}", if today { "Today" } else { weekday }, quantity(day.count, "commit", "commits"));
        let fill = if day.count == 0 {
            color(dark::stroke::MEDIUM)
        } else {
            color(dark::accent::OCEAN).alpha(if today { 0.85 } else { 0.5 })
        };
        let link = git_link(
            format!("project-commit-week-day-{}", 6 - index),
            &label,
            project,
            GitContext {
                changes: false,
                commit: day.newest.map(|commit| commit.sha.clone()),
                worktree: None,
            },
        )
        .grow(1.0)
        .min_w(0.0)
        .padding(0.0)
        .fill(rune::Color::TRANSPARENT)
        .hover_fill(color(dark::accent::OCEAN).alpha(0.10))
        .help(&label)
        .child(
            col()
                .w_full()
                .gap(3.0)
                .items_center()
                .child(col().w_full().h(34.0).justify_end().child(el().w_full().h((34.0 * day.count as f32 / max as f32).max(2.0)).radius(2.0).fill(fill)))
                .child(
                    caption(weekday.chars().next().unwrap_or(' ').to_string())
                        .font(rune::TextStyle::new(9.0, if today { 700.0 } else { 400.0 }).family(theme::BODY.family))
                        .color(color(if today { dark::text::SECONDARY } else { dark::text::MUTED })),
                ),
        );
        bars = bars.child(link);
    }
    let stat = GitDiffStat {
        files: 0,
        additions: days.iter().map(|day| day.additions).sum(),
        deletions: days.iter().map(|day| day.deletions).sum(),
    };
    let body = rune::TextStyle::new(12.0, 400.0).family(theme::BODY.family);
    let value = rune::TextStyle::new(12.0, 500.0).family(theme::MONO_CAPTION.family);
    let week_row = |label: &str, number: String| {
        row()
            .w_full()
            .child(caption(label).font(body).color(color(dark::text::MUTED)).grow(1.0))
            .child(caption(number).font(value))
    };
    let mut chart = col()
        .key("project-commit-week-chart")
        .label("This week")
        .w_full()
        .gap(spacing::SMALL)
        .child(section_label("This week").pb(2.0))
        .child(bars)
        .child(week_row("Commits", days.iter().map(|day| day.count).sum::<usize>().to_string()))
        .child(week_row("Sessions", active.to_string()));
    if stat.additions + stat.deletions > 0 {
        chart = chart.child(
            col()
                .w_full()
                .gap(6.0)
                .pt(1.0)
                .child(
                    row()
                        .w_full()
                        .child(caption("Churn").font(body).color(color(dark::text::MUTED)).grow(1.0))
                        .child(caption(format!("+{}", stat.additions)).font(value).color(color(dark::diff::ADDED)))
                        .child(caption(format!(" −{}", stat.deletions)).font(value).color(color(dark::diff::REMOVED))),
                )
                .child(diff_bar(&stat, 5.0)),
        );
    }
    chart
}

fn quantity(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

fn worktrees(
    s: &AppState,
    project: &CoreProjectRecord,
    repo: Option<&Repository>,
    sessions: &[&CoreSessionRecord],
) -> El {
    let fixture_trees: Vec<_> = if s.fixture {
        sessions
            .iter()
            .filter_map(|session| session.worktree.as_ref())
            .map(|tree| GitWorktree {
                path: tree.worktree_path.clone(),
                branch: tree.branch_name.clone(),
                is_main_worktree: false,
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut trees: Vec<_> = if let Some(repo) = repo {
        repo.worktrees
            .iter()
            .map(|checkout| (&checkout.tree, Some(checkout)))
            .collect()
    } else {
        fixture_trees.iter().map(|tree| (tree, None)).collect()
    };
    let linked_session = |tree: &GitWorktree| {
        sessions.iter().copied().find(|session| {
            session
                .worktree
                .as_ref()
                .map_or(session.working_directory.as_str(), |worktree| {
                    worktree.worktree_path.as_str()
                })
                == tree.path
        })
    };
    trees.sort_by_key(|(tree, _)| {
        (
            !tree.is_main_worktree,
            linked_session(tree).is_none(),
            tree.branch.as_str(),
            tree.path.as_str(),
        )
    });
    trees.dedup_by(|(a, _), (b, _)| a.path == b.path);
    let count = trees.len();
    let attached = trees.iter().filter(|(tree, _)| linked_session(tree).is_some()).count();
    let mut section = col()
        .key("project-worktrees-section")
        .label("Worktrees")
        .w_full()
        .gap(2.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(spacing::SMALL)
                .px(spacing::SMALL)
                .pb(4.0)
                .child(section_label("Worktrees"))
                .child(caption(count.to_string()).font(rune::TextStyle::new(11.0, 400.0).family(theme::MONO_CAPTION.family)).color(color(dark::text::MUTED)))
                .child(el().grow(1.0))
                .children((attached > 0).then(|| count_chip(&format!("{attached} active"), dark::status::WORKING))),
        );
    if let Some(error) = repo.and_then(|repo| repo.worktrees_error.as_ref()) {
        return section.child(
            caption("Worktrees are unavailable.")
                .role("status")
                .help(error),
        );
    }
    if !s.fixture && repo.is_none() {
        return section.child(caption("Loading worktrees…").role("status"));
    }
    if count == 0 {
        return section.child(caption("No worktrees"));
    }
    let expanded = s.project_overview.expanded_worktrees.get(&project.id) == Some(&true);
    for (tree, checkout) in trees
        .into_iter()
        .take(if expanded { count } else { WORKTREE_PREVIEW })
    {
        let branch = flotilla_core::domain::branch_display_name(tree.branch.clone());
        let key = format!("project-worktree-{}", tree.path);
        let session = linked_session(tree);
        let stat = checkout.and_then(|checkout| checkout.changes.clone()).filter(|stat| stat.files > 0);
        let ahead = checkout.and_then(|checkout| checkout.ahead).unwrap_or(0);
        // Mac `WorktreeContextRow`: who works here, else what kind of checkout, else its drift.
        let subtitle = if let Some(session) = session {
            Some(format!("{} · {}", session.title, session.agent.display_name()))
        } else if tree.is_main_worktree {
            Some("Main checkout".to_owned())
        } else {
            stat.as_ref().map(|stat| format!("{} uncommitted", quantity(stat.files as usize, "file", "files")))
        };
        let indicator = if tree.is_main_worktree {
            icon(s, "home", 9.0).pixels_tint(color(dark::accent::OCEAN))
        } else if let Some(session) = session {
            el().size(6.0, 6.0).radius(3.0).fill(status_ink(present_status(session.status, session.waiting_reason).color))
        } else {
            el().size(6.0, 6.0).radius(3.0).border(1.0, color(dark::stroke::MEDIUM))
        };
        let small_mono = rune::TextStyle::new(10.0, 400.0).family(theme::MONO_CAPTION.family);
        let metrics = match &stat {
            Some(stat) if stat.additions + stat.deletions > 0 => Some(
                row()
                    .gap(4.0)
                    .child(caption(format!("+{}", stat.additions)).font(small_mono).color(color(dark::diff::ADDED)))
                    .child(caption(format!("−{}", stat.deletions)).font(small_mono).color(color(dark::diff::REMOVED))),
            ),
            _ if ahead > 0 => Some(row().child(caption(format!("↑{ahead}")).font(small_mono).color(color(dark::status::REVIEW)))),
            _ => None,
        };
        let prominent = session.is_some() || tree.is_main_worktree;
        let mut line = row().w_full().center_y().gap(4.0).child(
            git_link(
                key,
                &branch,
                project,
                GitContext {
                    changes: true,
                    worktree: Some(tree.path.clone()),
                    commit: None,
                },
            )
            .grow(1.0)
            .min_w(0.0)
            .px(spacing::SMALL)
            .py(6.0)
            .gap(spacing::SMALL)
            .fill(rune::Color::TRANSPARENT)
            .hover_fill(color(dark::surfaces::ELEVATED))
            .help(&tree.path)
            .child(row().w(12.0).center().child(indicator))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .gap(6.0)
                            .child(
                                caption(&branch)
                                    .font(rune::TextStyle::new(12.0, 400.0).family(theme::MONO_CAPTION.family))
                                    .color(color(if prominent { dark::text::PRIMARY } else { dark::text::SECONDARY }))
                                    .min_w(0.0)
                                    .truncate_middle(),
                            )
                            .child(el().grow(1.0))
                            .children(metrics),
                    )
                    .children(subtitle.map(|subtitle| {
                        caption(subtitle).font(rune::TextStyle::new(10.0, 400.0).family(theme::BODY.family)).color(color(dark::text::MUTED)).w_full().truncate()
                    })),
            ),
        );
        if let Some(session) = linked_session(tree) {
            let id = session.id.clone();
            let label = format!("Open session {}", session.title);
            line = line.child(
                button_content(format!("project-worktree-session-{}", tree.path), &label)
                    .help(&label)
                    .fill(rune::Color::TRANSPARENT)
                    .child(logo(s, session.agent, 16.0))
                    .on_press(move |s: &mut AppState| s.select(id.clone())),
            );
        }
        section = section.child(line);
    }
    if count > WORKTREE_PREVIEW {
        let project_id = project.id.clone();
        let label = if expanded {
            "Show fewer".into()
        } else {
            format!("Show all {count}")
        };
        section = section.child(
            button("project-worktrees-toggle", &label)
                .checked(expanded)
                .on_press(move |s: &mut AppState| {
                    s.project_overview
                        .expanded_worktrees
                        .insert(project_id.clone(), !expanded);
                }),
        );
    }
    section
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_and_git_links_preserve_the_origin_and_selection_in_history() {
        let fleet =
            flotilla_core::present::fixture::load(crate::fixture_bytes("mixed-statuses").unwrap())
                .unwrap();
        let project_id = fleet.projects[0].id.clone();
        let session_id = fleet
            .sessions
            .iter()
            .find(|session| session.project_id.as_deref() == Some(&project_id))
            .unwrap()
            .id
            .clone();
        let mut state = AppState::with_service(crate::SessionService::fixture(fleet));
        state.fixture = true;
        while let Ok(update) = state.service.updates.try_recv() {
            state.apply_update(update);
        }

        state.navigate(Destination::Home);
        let overview = Destination::Project(project_id.clone());
        let git = Destination::ProjectGitContext(
            project_id.clone(),
            GitContext {
                commit: Some("selected-commit".into()),
                ..GitContext::default()
            },
        );
        state.navigate(overview.clone());
        state.navigate(git.clone());
        assert_eq!(
            state.active_project().map(|project| &project.id),
            Some(&project_id)
        );
        assert!(state.travel(false));
        assert_eq!(state.destination, overview);
        assert!(state.travel(false));
        assert_eq!(state.destination, Destination::Home);
        assert!(state.travel(true));
        assert!(state.travel(true));
        assert_eq!(state.destination, git);

        state.select(session_id.clone());
        state.navigate(overview);
        assert!(state.travel(false));
        assert_eq!(state.selected, Some(session_id));
    }

    #[test]
    fn terminal_preview_uses_latest_printable_line() {
        assert_eq!(
            last_output(b"old\r\n\x1b[32mlatest result\x1b[0m\r\n\x1b[?25h\r\n").as_deref(),
            Some("latest result")
        );
        assert_eq!(last_output(b"\r\n\x1b[?25h\r\n"), None);
    }
}
