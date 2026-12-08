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
            active,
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
    active: usize,
    commits: usize,
) -> El {
    let branch = repo.and_then(|repo| repo.branch.as_deref());
    let branch_label = branch.unwrap_or("Git");
    let mut instruments = row()
        .w_full()
        .flex_wrap()
        .center_y()
        .gap(spacing::SMALL)
        .child(
            git_link(
                "project-overview-git",
                branch_label,
                project,
                GitContext::default(),
            )
            .child(icon(s, "git", 13.0))
            .child(caption(branch_label).font(theme::MONO_CAPTION)),
        )
        .child(
            caption(format!("{}/wk", quantity(active, "session", "sessions")))
                .font(theme::MONO_CAPTION),
        );
    if repo.is_some_and(|repo| repo.history_error.is_none()) {
        instruments = instruments.child(
            caption(format!("{}/wk", quantity(commits, "commit", "commits")))
                .font(theme::MONO_CAPTION),
        );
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
                .child(super::project_identity::editable_mark(s, project, 42.0))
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
                ),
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
        .w_full()
        .gap(spacing::X_SMALL);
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
            group = label;
            feed = feed.child(
                caption(label.to_uppercase())
                    .font(theme::MONO_CAPTION)
                    .pt(spacing::SMALL),
            );
        }
        let time = relative_activity(entry.timestamp(), now_unix_ms());
        feed = feed.child(
            row()
                .w_full()
                .gap(spacing::SMALL)
                .items_stretch()
                .child(
                    caption(time)
                        .font(theme::MONO_CAPTION)
                        .w(42.0)
                        .pt(spacing::SMALL),
                )
                .child(
                    el().w(8.0)
                        .border_sides(
                            [0.0, borders::HAIRLINE, 0.0, 0.0],
                            color(dark::stroke::SUBTLE),
                        )
                        .child(el().size(6.0, 6.0).radius(3.0).mt(11.0).ml(4.0).fill(color(
                            if matches!(&entry, Entry::Session(_)) {
                                dark::accent::OCEAN
                            } else {
                                dark::text::MUTED
                            },
                        ))),
                )
                .child({
                    let hero = !hero_shown
                        && matches!(&entry, Entry::Session(session) if matches!(
                            session.status,
                            Some(SessionStatus::WaitingForInput | SessionStatus::Working)
                        ));
                    hero_shown |= hero;
                    entry_row(s, project, entry, hero)
                }),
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
            let mut body = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text(&session.title).w_full().truncate());
            if let Some(line) = last_output(&session.terminal_scrollback) {
                body = body.child(caption(line).font(theme::MONO_CAPTION).w_full().truncate());
            }
            let accent = color(dark::accent::OCEAN);
            button_content(format!("project-feed-session-{id}"), &session.title)
                .grow(1.0)
                .min_w(0.0)
                .padding(spacing::SMALL)
                .fill(if hero {
                    accent.alpha(0.08)
                } else {
                    rune::Color::TRANSPARENT
                })
                .border(
                    borders::HAIRLINE,
                    if hero { accent.alpha(0.3) } else { rune::Color::TRANSPARENT },
                )
                .child(logo(s, session.agent, 15.0))
                .child(body)
                .child(badge(session, false))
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
        .padding(spacing::SMALL)
        .fill(rune::Color::TRANSPARENT)
        .child(text(&commit.subject).grow(1.0).min_w(0.0).truncate())
        .child(diff_badge(Some(&commit.stat)))
        .child(caption(&commit.short_sha).font(theme::MONO_CAPTION)),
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

fn context(
    s: &AppState,
    project: &CoreProjectRecord,
    repo: Option<&Repository>,
    sessions: &[&CoreSessionRecord],
    days: &[CommitDay; 7],
    active: usize,
) -> El {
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
    .justify_between()
    .fill(rune::Color::TRANSPARENT)
    .child(
        col()
            .gap(4.0)
            .min_w(0.0)
            .grow(1.0)
            .child(caption("WORKING TREE").font(theme::MONO_CAPTION))
            .child(
                text(
                    repo.and_then(|repo| repo.branch.as_deref())
                        .unwrap_or("Git"),
                )
                .w_full()
                .truncate(),
            )
            .child(diff_badge(repo.and_then(|repo| repo.changes.as_ref()))),
    )
    .child(icon(s, "chevron-right", 13.0));
    let chart = week_chart(s.home.clock(), project, days, active);
    let section_rule = || el().w_full().h(borders::HAIRLINE).fill(color(dark::stroke::SUBTLE));
    col()
        .key("project-context")
        .label("Project context")
        .h_full()
        .padding(spacing::MEDIUM)
        .gap(spacing::MEDIUM)
        .fill(color(dark::surfaces::PANEL))
        .border_sides([0.0, 0.0, 0.0, borders::HAIRLINE], color(dark::stroke::SUBTLE))
        .child(working_tree)
        .child(section_rule())
        .child(worktrees(s, project, repo, sessions))
        .child(section_rule())
        .child(chart)
}

fn week_chart(
    clock: &Clock,
    project: &CoreProjectRecord,
    days: &[CommitDay; 7],
    active: usize,
) -> El {
    let max = days.iter().map(|day| day.count).max().unwrap_or(1).max(1);
    let mut bars = row().w_full().gap(4.0);
    for (index, day) in days.iter().enumerate() {
        let weekday = day_name(clock.today() - (6 - index) as i64);
        let label = format!("{weekday} · {}", quantity(day.count, "commit", "commits"));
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
        .help(&label)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .items_center()
                .child(
                    col().w_full().h(48.0).justify_end().child(
                        el().w_full()
                            .h(2.0 + 46.0 * day.count as f32 / max as f32)
                            .radius(3.0)
                            .fill(color(if day.count == 0 {
                                dark::stroke::SUBTLE
                            } else {
                                dark::accent::OCEAN
                            })),
                    ),
                )
                .child(caption(weekday)),
        );
        bars = bars.child(link);
    }
    col()
        .key("project-commit-week-chart")
        .label("This week")
        .w_full()
        .gap(spacing::SMALL)
        .child(caption("THIS WEEK").font(theme::MONO_CAPTION))
        .child(bars)
        .child(caption(format!(
            "{} · {}",
            quantity(days.iter().map(|day| day.count).sum(), "commit", "commits"),
            quantity(active, "session", "sessions"),
        )))
        .child(
            caption(format!(
                "+{} / −{} lines",
                days.iter().map(|day| day.additions).sum::<i64>(),
                days.iter().map(|day| day.deletions).sum::<i64>()
            ))
            .font(theme::MONO_CAPTION),
        )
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
    let mut section = col()
        .key("project-worktrees-section")
        .label("Worktrees")
        .w_full()
        .gap(2.0)
        .child(caption(format!("WORKTREES · {count}")).font(theme::MONO_CAPTION).pb(4.0));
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
        let branch = &tree.branch;
        let key = format!("project-worktree-{}", tree.path);
        let mut detail = if tree.is_main_worktree {
            "Main checkout".to_owned()
        } else {
            String::new()
        };
        if let Some(checkout) = checkout {
            if let Some(stat) = checkout.changes.as_ref().filter(|stat| stat.files > 0) {
                detail = format!("{} changed", stat.files);
            } else if checkout.ahead.unwrap_or(0) > 0 || checkout.behind.unwrap_or(0) > 0 {
                detail = format!(
                    "{} ahead · {} behind",
                    checkout.ahead.unwrap_or(0),
                    checkout.behind.unwrap_or(0)
                );
            }
        }
        let mut line = row().w_full().center_y().gap(4.0).child(
            git_link(
                key,
                branch,
                project,
                GitContext {
                    changes: true,
                    worktree: Some(tree.path.clone()),
                    commit: None,
                },
            )
            .grow(1.0)
            .min_w(0.0)
            .fill(rune::Color::TRANSPARENT)
            .help(&tree.path)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(text(branch).w_full().truncate())
                    .child(caption(detail).w_full().truncate()),
            )
            .child(icon(s, "chevron-right", 12.0)),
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
