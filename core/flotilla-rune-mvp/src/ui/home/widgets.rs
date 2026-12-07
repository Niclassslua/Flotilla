//! Home widget grid: Mac `HomeWidgetKind`, `HomeWidgetGridGeometry`, `HomeWidgetPacker`,
//! `HomeWidgetCard` and the widget contents, at each widget's default size.

use super::*;
use flotilla_core::store::{CorePermissionLogStore, CorePermissionPatternCount};
use std::collections::HashSet;

const GAP: f32 = 16.0;
const CARD_PADDING: f32 = 14.0;
const CARD_RADIUS: f32 = 20.0;
pub(super) const DEFAULT_GRID_WIDTH: f32 = 1240.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Size {
    Small,
    Medium,
    Large,
    Wide,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Widget {
    NeedsYou,
    Review,
    LooseEnds,
    Screenshots,
    Streak,
    Today,
    Hours,
    HotFiles,
    Permissions,
    Contributions,
    Rhythm,
    Share,
    Growth,
}

impl Widget {
    pub(super) const DEFAULT: [Self; 5] = [
        Self::Contributions,
        Self::Rhythm,
        Self::Share,
        Self::Hours,
        Self::Growth,
    ];
    /// Mac gallery order.
    const ALL: [Self; 13] = [
        Self::NeedsYou,
        Self::Review,
        Self::LooseEnds,
        Self::Screenshots,
        Self::Streak,
        Self::Today,
        Self::Hours,
        Self::HotFiles,
        Self::Permissions,
        Self::Contributions,
        Self::Rhythm,
        Self::Share,
        Self::Growth,
    ];

    /// Persisted in `home-widgets`; stable once shipped.
    fn id(self) -> &'static str {
        match self {
            Self::Contributions => "contributions",
            Self::Rhythm => "weekly-rhythm",
            Self::Share => "agent-share",
            Self::Hours => "busiest-hours",
            Self::Growth => "codebase-growth",
            Self::NeedsYou => "needs-you",
            Self::Review => "review-queue",
            Self::LooseEnds => "loose-ends",
            Self::Screenshots => "agent-screenshots",
            Self::Streak => "streak",
            Self::Today => "today",
            Self::HotFiles => "hot-files",
            Self::Permissions => "top-permissions",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs you",
            Self::Review => "Ready for review",
            Self::LooseEnds => "Loose ends",
            Self::Screenshots => "Agent screenshots",
            Self::Streak => "Streak",
            Self::Today => "Today",
            Self::Hours => "Busiest hours",
            Self::HotFiles => "Hot files",
            Self::Permissions => "Top permissions",
            Self::Contributions => "Contributions",
            Self::Rhythm => "Weekly rhythm",
            Self::Share => "Agent share",
            Self::Growth => "Codebase growth",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Self::NeedsYou => "hand",
            Self::Review => "circle-check",
            Self::LooseEnds => "scissors",
            Self::Screenshots => "scan",
            Self::Streak | Self::HotFiles => "flame",
            Self::Today => "sun",
            Self::Hours => "clock",
            Self::Permissions => "shield",
            Self::Contributions => "grid-3x3",
            Self::Rhythm => "activity",
            Self::Share => "chart-pie",
            Self::Growth => "trending-up",
        }
    }

    /// Mac `defaultSize`.
    fn size(self) -> Size {
        match self {
            Self::Review | Self::Screenshots => Size::Large,
            Self::Contributions | Self::Growth => Size::Wide,
            Self::Streak => Size::Small,
            _ => Size::Medium,
        }
    }

    fn span(self, columns: usize) -> (usize, usize) {
        match self.size() {
            Size::Small => (1, 1),
            Size::Medium => (2.min(columns), 1),
            Size::Large => (2.min(columns), 2),
            Size::Wide => (columns, 1),
        }
    }
}

pub(super) fn load(support: &Path) -> Option<Vec<Widget>> {
    let saved = std::fs::read_to_string(support.join("home-widgets")).ok()?;
    Some(
        saved
            .lines()
            .filter_map(|id| Widget::ALL.into_iter().find(|widget| widget.id() == id))
            .collect(),
    )
}

fn save(s: &mut AppState) {
    if s.fixture {
        return;
    }
    let path = Path::new(&s.service.tmux.support_dir).join("home-widgets");
    let temp = path.with_extension("tmp");
    let ids = s.home.widgets.iter().map(|widget| widget.id()).collect::<Vec<_>>().join("\n");
    if let Err(error) = std::fs::write(&temp, ids).and_then(|_| std::fs::rename(temp, path)) {
        s.message = Some(format!("Could not save Home widgets: {error}"));
    }
}

/// Square cells, 2–6 columns of 160–220 pt, centred when capped.
struct Geometry {
    columns: usize,
    cell: f32,
    origin: f32,
}

impl Geometry {
    fn new(width: f32) -> Self {
        let fitted = ((width.max(0.0) + GAP) / (160.0 + GAP)) as usize;
        let columns = fitted.clamp(2, 6);
        let cell = ((width - (columns - 1) as f32 * GAP) / columns as f32)
            .min(220.0)
            .max(1.0);
        let used = cell * columns as f32 + GAP * (columns - 1) as f32;
        Self {
            columns,
            cell,
            origin: ((width - used) / 2.0).max(0.0),
        }
    }

    fn extent(&self, span: usize) -> f32 {
        span as f32 * self.cell + span.saturating_sub(1) as f32 * GAP
    }
}

/// Dense first-fit from the top-left, like `HomeWidgetPacker.pack`: `(column, row)` per span.
fn pack(spans: &[(usize, usize)], columns: usize) -> Vec<(usize, usize)> {
    let mut taken = HashSet::new();
    spans
        .iter()
        .map(|&(width, height)| {
            let width = width.clamp(1, columns);
            let fits = |taken: &HashSet<(usize, usize)>, column: usize, row: usize| {
                (row..row + height).all(|r| (column..column + width).all(|c| !taken.contains(&(c, r))))
            };
            let mut row = 0;
            loop {
                if let Some(column) = (0..=columns - width).find(|&column| fits(&taken, column, row)) {
                    for r in row..row + height {
                        for c in column..column + width {
                            taken.insert((c, r));
                        }
                    }
                    return (column, row);
                }
                row += 1;
            }
        })
        .collect()
}

// MARK: - Colors and type

fn style(size: f32, weight: f32) -> rune::TextStyle {
    rune::TextStyle::new(size, weight).family(theme::BODY.family)
}

fn mono(size: f32, weight: f32) -> rune::TextStyle {
    rune::TextStyle::new(size, weight).family(theme::MONO_CAPTION.family)
}

fn primary() -> rune::Color {
    color(dark::text::PRIMARY)
}

fn secondary() -> rune::Color {
    primary().alpha(0.72)
}

fn tertiary() -> rune::Color {
    primary().alpha(0.44)
}

fn accent() -> rune::Color {
    color(dark::accent::OCEAN)
}

fn label(value: impl Into<String>, size: f32, weight: f32, ink: rune::Color) -> El {
    rune::text(value).font(style(size, weight)).color(ink)
}

fn thousands(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn all_clear(s: &AppState, message: &str) -> El {
    col()
        .w_full()
        .grow(1.0)
        .center()
        .gap(4.0)
        .child(icon(s, "circle-check", 20.0).pixels_tint(color(dark::status::REVIEW)))
        .child(label(message, 13.0, 400.0, secondary()))
}

fn loading() -> El {
    col()
        .w_full()
        .grow(1.0)
        .center()
        .child(label("Loading…", 12.0, 400.0, tertiary()))
}

// MARK: - Section

pub(super) fn section(s: &AppState) -> El {
    let mut controls = row().w_full().gap(spacing::SMALL).justify_end();
    if s.home.editing {
        controls = controls
            .child(
                button("home-widgets-add", "Add Widget")
                    .on_press(|s: &mut AppState| s.home.adding_widget = !s.home.adding_widget),
            )
            .child(button("home-widgets-reset", "Reset").on_press(|s: &mut AppState| {
                s.home.widgets = Widget::DEFAULT.to_vec();
                save(s);
            }))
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
                        s.home.adding_widget = false;
                        save(s);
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
    let loading_repos = !s.fixture
        && s.projects
            .iter()
            .any(|project| s.home.repository(project).is_none());
    let unavailable = !s.fixture
        && !loading_repos
        && s.projects.iter().all(|project| {
            s.home
                .repository(project)
                .is_some_and(|repo| repo.history_error.is_some())
        });
    if loading_repos || unavailable {
        section = section.child(
            caption(if loading_repos {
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
    let geometry = Geometry::new(s.home.grid_width);
    let spans: Vec<_> = s.home.widgets.iter().map(|widget| widget.span(geometry.columns)).collect();
    let places = pack(&spans, geometry.columns);
    let rows = places
        .iter()
        .zip(&spans)
        .map(|(&(_, row), &(_, height))| row + height)
        .max()
        .unwrap_or(0);
    let pitch = geometry.cell + GAP;
    let mut grid = el()
        .key("home-widgets-layout")
        .w_full()
        .h(geometry.extent(rows))
        .on_layout(|s: &mut AppState, [_, _, width, _]| {
            if (s.home.grid_width - width).abs() > 0.5 {
                s.home.grid_width = width;
            }
        });
    for ((&widget, &(column, row)), &(width, height)) in
        s.home.widgets.iter().zip(&places).zip(&spans)
    {
        grid = grid.child(
            card(s, widget, &activity, loading_repos || unavailable)
                .pin(
                    Some(geometry.origin + column as f32 * pitch),
                    Some(row as f32 * pitch),
                    None,
                    None,
                )
                .w(geometry.extent(width))
                .h(geometry.extent(height)),
        );
    }
    section.child(grid)
}

/// `HomeWidgetCard`: surface, hairline edge, glyph + title header, clipped content.
fn card(s: &AppState, widget: Widget, activity: &Activity, pending: bool) -> El {
    let count = match widget {
        Widget::NeedsYou => Some(FleetSmartList::NeedsYou.filter(&s.sessions, &s.ci_needs_you).len()),
        Widget::Review => Some(FleetSmartList::Ready.filter(&s.sessions, &s.ci_needs_you).len()),
        _ => None,
    };
    let mut header = row()
        .w_full()
        .h(16.0)
        .center_y()
        .gap(5.0)
        .child(icon(s, widget.glyph(), 11.0).pixels_tint(accent()))
        .child(label(widget.title(), 13.0, 600.0, primary()).truncate());
    if let Some(count) = count.filter(|count| *count > 0) {
        header = header.child(label(count.to_string(), 12.0, 500.0, tertiary()));
    }
    header = header.child(el().grow(1.0));
    if s.home.editing {
        header = header.child(
            button_content(format!("home-remove-{}", widget.id()), &format!("Remove {}", widget.title()))
                .size(18.0, 18.0)
                .center()
                .radius(9.0)
                .fill(primary().alpha(0.1))
                .child(icon(s, "x", 11.0))
                .on_press(move |s: &mut AppState| {
                    s.home.widgets.retain(|item| *item != widget);
                    save(s);
                }),
        );
    }
    col()
        .key(format!("home-widget-{}", widget.id()))
        .padding(CARD_PADDING)
        .gap(spacing::SMALL + 2.0)
        .radius(CARD_RADIUS)
        .clip_rounded(CARD_RADIUS)
        .fill(color(dark::surfaces::PANEL))
        .border(
            borders::THIN,
            primary().alpha(if s.home.editing { 0.16 } else { 0.08 }),
        )
        .child(header)
        .child(
            content(s, widget, activity, pending)
                .w_full()
                .grow(1.0)
                .min_h(0.0),
        )
}

fn content(s: &AppState, widget: Widget, activity: &Activity, pending: bool) -> El {
    let total: usize = activity.contributions.iter().sum();
    let rhythm_added: i64 = activity.rhythm.iter().map(|pair| pair.0).sum();
    let rhythm_removed: i64 = activity.rhythm.iter().map(|pair| pair.1).sum();
    match widget {
        Widget::NeedsYou => session_queue(s, FleetSmartList::NeedsYou),
        Widget::Review => session_queue(s, FleetSmartList::Ready),
        Widget::LooseEnds => loose_ends(s),
        Widget::Screenshots => screenshots(s),
        Widget::HotFiles => hot_files(s),
        Widget::Permissions => permissions(s),
        _ if pending && total == 0 => loading(),
        Widget::Streak => streak(s, activity),
        Widget::Today => today(s, activity),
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
                        Some(count) => accent().alpha((0.25 + 0.15 * count as f32).min(1.0)),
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
                all_clear(s, "No commits in the last 30 days.")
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
    }
}

// MARK: - Streak (small)

fn current_streak(contributions: &[usize]) -> usize {
    let start = usize::from(contributions[0] == 0);
    contributions[start..].iter().take_while(|count| **count > 0).count()
}

fn longest_streak(contributions: &[usize], window: usize) -> usize {
    let (mut longest, mut run) = (0, 0);
    for ago in (0..=window.min(contributions.len() - 1)).rev() {
        run = if contributions[ago] > 0 { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    longest
}

fn streak(s: &AppState, activity: &Activity) -> El {
    let today = s.home.clock.today();
    let current = current_streak(&activity.contributions);
    let best = longest_streak(&activity.contributions, 52 * 7 + weekday(today));
    let mut week = row().w_full();
    for (offset, letter) in ["M", "T", "W", "T", "F", "S", "S"].into_iter().enumerate() {
        let ago = weekday(today) as i64 - offset as i64;
        let fill = if ago < 0 {
            primary().alpha(0.03)
        } else if activity.contributions[ago as usize] > 0 {
            accent()
        } else {
            primary().alpha(0.1)
        };
        week = week.child(
            col()
                .grow(1.0)
                .items_center()
                .gap(3.0)
                .child(el().size(11.0, 11.0).radius(5.5).fill(fill))
                .child(label(letter, 8.0, 500.0, tertiary())),
        );
    }
    col()
        .w_full()
        .child(el().grow(1.0))
        .child(label(
            current.to_string(),
            40.0,
            700.0,
            if current > 0 { primary() } else { tertiary() },
        ))
        .child(
            row()
                .w_full()
                .child(label("day streak", 12.0, 400.0, secondary()))
                .child(el().grow(1.0).min_w(4.0))
                .child(label(format!("best {best}d"), 12.0, 400.0, tertiary())),
        )
        .child(el().grow(1.0).min_h(6.0))
        .child(week)
}

// MARK: - Today (medium)

fn today(s: &AppState, activity: &Activity) -> El {
    let clock = &s.home.clock;
    let commits = activity.contributions[0];
    let (added, removed) = activity.rhythm[0];
    let started = s
        .sessions
        .iter()
        .filter(|session| clock.day(session.created_at_unix_ms / 1000) == clock.today())
        .count();
    let peak = activity.today_hours.iter().copied().max().unwrap_or(0).max(1);
    let mut sparkline = row().w_full().h(22.0).items_end().gap(2.0);
    for &count in &activity.today_hours {
        sparkline = sparkline.child(
            row().grow(1.0).justify_center().child(
                el().w(4.0)
                    .h((22.0 * count as f32 / peak as f32).max(2.0))
                    .radius(1.5)
                    .fill(if count == 0 { primary().alpha(0.08) } else { accent() }),
            ),
        );
    }
    col()
        .w_full()
        .gap(4.0)
        .child(
            row()
                .items_end()
                .gap(4.0)
                .child(label(commits.to_string(), 32.0, 700.0, primary()))
                .child(
                    label(if commits == 1 { "commit" } else { "commits" }, 12.0, 400.0, secondary())
                        .pb(6.0),
                ),
        )
        .child(
            row()
                .gap(4.0)
                .child(rune::text(format!("+{}", thousands(added))).font(mono(11.0, 500.0)).color(color(dark::diff::ADDED)))
                .child(rune::text(format!("−{}", thousands(removed))).font(mono(11.0, 500.0)).color(color(dark::diff::REMOVED))),
        )
        .child(
            row()
                .center_y()
                .gap(3.0)
                .child(icon(s, "terminal", 9.0).pixels_tint(tertiary()))
                .child(label(
                    format!("{started} session{} started", if started == 1 { "" } else { "s" }),
                    11.0,
                    400.0,
                    tertiary(),
                )),
        )
        .child(el().grow(1.0))
        .child(sparkline)
}

// MARK: - Loose ends (medium)

fn loose_ends(s: &AppState) -> El {
    let rows: Vec<_> = s
        .projects
        .iter()
        .filter_map(|project| {
            let repo = s.home.repository(project)?;
            let changed = repo.changes.as_ref().map_or(0, |stat| stat.files.max(0) as usize);
            let unpushed = repo.unpushed.unwrap_or(0);
            let worktrees = repo.worktrees.iter().filter(|row| !row.tree.is_main_worktree).count();
            Some((project.name.as_str(), changed, unpushed, worktrees))
        })
        .collect();
    let dirty: Vec<_> = rows.iter().filter(|row| row.1 > 0 || row.2 > 0).collect();
    if dirty.is_empty() {
        return all_clear(s, "Nothing loose");
    }
    let figure = |value: usize, name: &str, ink: rune::Color| {
        col()
            .child(label(value.to_string(), 22.0, 700.0, ink))
            .child(label(name, 11.0, 400.0, tertiary()))
    };
    let chip = |glyph: &str, value: usize, ink: rune::Color| {
        row()
            .center_y()
            .gap(2.0)
            .px(5.0)
            .py(1.5)
            .radius(8.0)
            .fill(ink.alpha(0.13))
            .child(icon(s, glyph, 8.0).pixels_tint(ink))
            .child(label(value.to_string(), 10.0, 600.0, ink))
    };
    let waiting = color(dark::status::WAITING);
    let mut list = col().w_full().gap(4.0);
    for &&(name, changed, unpushed, worktrees) in dirty.iter().take(3) {
        let mut line = row()
            .w_full()
            .center_y()
            .gap(6.0)
            .child(icon(s, "folder", 9.0).pixels_tint(tertiary()))
            .child(label(name, 11.0, 500.0, secondary()).min_w(0.0).truncate())
            .child(el().grow(1.0));
        if changed > 0 {
            line = line.child(chip("pencil", changed, waiting));
        }
        if unpushed > 0 {
            line = line.child(chip("arrow-up", unpushed, accent()));
        }
        if worktrees > 0 {
            line = line.child(chip("layers", worktrees, tertiary()));
        }
        list = list.child(line);
    }
    col()
        .w_full()
        .gap(spacing::SMALL)
        .child(
            row()
                .gap(spacing::LARGE)
                .child(figure(rows.iter().map(|row| row.1).sum(), "uncommitted", waiting))
                .child(figure(rows.iter().map(|row| row.2).sum(), "unpushed", accent()))
                .child(figure(rows.iter().map(|row| row.3).sum(), "worktrees", secondary())),
        )
        .child(list)
}

// MARK: - Hot files (medium)

fn hot_files(s: &AppState) -> El {
    if s.home.churn.is_empty() && s.home.churn_worker.is_some() {
        return loading();
    }
    let files = &s.home.churn;
    if files.is_empty() {
        return all_clear(s, "No changes in this window.");
    }
    let peak = files[0].1.max(1);
    files.iter().take(5).fold(col().w_full().gap(6.0), |list, (path, edits)| {
        let (path, edits) = (path.as_str(), *edits);
        let heat = edits as f32 / peak as f32;
        let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
        let mut names = row()
            .min_w(0.0)
            .grow(1.0)
            .center_y()
            .gap(4.0)
            .child(rune::text(name).font(mono(11.5, 600.0)).color(primary()).truncate());
        if !directory.is_empty() {
            names = names.child(label(directory, 11.0, 400.0, tertiary()).min_w(0.0).truncate_head());
        }
        list.child(
            row()
                .w_full()
                .center_y()
                .gap(7.0)
                .child(
                    row()
                        .w(30.0)
                        .h(5.0)
                        .radius(2.5)
                        .fill(primary().alpha(0.07))
                        .child(el().w(30.0 * heat).h(5.0).radius(2.5).linear_gradient(
                            std::f32::consts::FRAC_PI_2,
                            [
                                (0.0, theme::color(0xFFD60A)),
                                (0.5, accent()),
                                (1.0, color(dark::status::CRASHED)),
                            ],
                        )),
                )
                .child(names)
                .child(
                    label(edits.to_string(), 12.0, 700.0, if heat > 0.66 { accent() } else { secondary() })
                        .min_w(28.0)
                        .align(rune::Align::End),
                ),
        )
    })
}

// MARK: - Top permissions (medium)

fn permission_glyph(tool: &str) -> &'static str {
    match tool.to_lowercase().as_str() {
        "bash" | "shell" | "exec" | "local_shell" => "terminal",
        "edit" | "write" | "multiedit" | "notebookedit" => "pencil",
        "webfetch" => "globe",
        _ => "app-window",
    }
}

fn permissions(s: &AppState) -> El {
    let mut ranked: Vec<&CorePermissionPatternCount> = s.home.permissions.iter().collect();
    ranked.sort_by_key(|item| std::cmp::Reverse(item.count));
    if ranked.is_empty() {
        return all_clear(s, "Nothing asked");
    }
    let peak = ranked[0].count.max(1);
    let top = ranked[0].pattern.clone();
    ranked.into_iter().take(5).fold(col().w_full().gap(7.0), |list, item| {
        let is_top = item.pattern == top;
        let filled = item.count as f32 / peak as f32;
        list.child(
            row()
                .w_full()
                .h(16.0)
                .center_y()
                .gap(7.0)
                .child(row().w(12.0).justify_center().child(icon(s, permission_glyph(&item.tool), 9.0).pixels_tint(tertiary())))
                .child(
                    rune::text(&item.pattern)
                        .font(mono(11.0, 600.0))
                        .color(primary())
                        .w(150.0)
                        .truncate_middle(),
                )
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .h(6.0)
                        .radius(3.0)
                        .fill(primary().alpha(0.06))
                        .child(
                            el().grow(filled)
                                .h(6.0)
                                .radius(3.0)
                                .fill(if is_top { accent() } else { accent().alpha(0.45) }),
                        )
                        .child(el().grow(1.0 - filled)),
                )
                .child(
                    label(item.count.to_string(), 11.0, 700.0, if is_top { accent() } else { secondary() })
                        .w(18.0)
                        .align(rune::Align::End),
                ),
        )
    })
}

// MARK: - Agent screenshots (large)

pub(super) struct Shot {
    session_id: String,
    agent: AgentKind,
    title: String,
    timestamp: i64,
    image: rune::Image,
}

fn compact_age(seconds: i64) -> String {
    match (now_unix_ms() / 1000 - seconds).max(0) {
        elapsed if elapsed < 60 => "now".into(),
        elapsed if elapsed < 3600 => format!("{}m", elapsed / 60),
        elapsed if elapsed < 86_400 => format!("{}h", elapsed / 3600),
        elapsed => format!("{}d", elapsed / 86_400),
    }
}

fn screenshots(s: &AppState) -> El {
    if s.home.shots.is_empty() {
        return if s.home.shots_worker.is_some() {
            loading()
        } else {
            all_clear(s, "No screenshots yet")
        };
    }
    let tile = |shot: Option<&Shot>| {
        let mut tile = el()
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .radius(10.0)
            .clip_rounded(10.0)
            .fill(primary().alpha(0.06))
            .border(borders::HAIRLINE, rune::Color::WHITE.alpha(0.1));
        if let Some(shot) = shot {
            let id = shot.session_id.clone();
            tile = tile
                .child(el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).pixels_fit(shot.image.pixels(), rune::SurfaceFit::Fill))
                .child(
                    el().pin(Some(0.0), None, Some(0.0), Some(0.0))
                        .h_frac(0.5)
                        .gradient(rune::Color::TRANSPARENT, rune::Color::BLACK.alpha(0.72)),
                )
                .child(
                    row()
                        .pin(Some(0.0), None, Some(0.0), Some(0.0))
                        .padding(6.0)
                        .center_y()
                        .gap(4.0)
                        .child(logo(s, shot.agent, 10.0))
                        .child(label(&shot.title, 10.0, 600.0, rune::Color::WHITE).min_w(0.0).truncate())
                        .child(el().grow(1.0).min_w(2.0))
                        .child(label(compact_age(shot.timestamp), 9.0, 500.0, rune::Color::WHITE.alpha(0.75))),
                )
                .help(&shot.title)
                .on_press(move |s: &mut AppState| s.select(id.clone()));
        }
        tile
    };
    let shots = &s.home.shots;
    col()
        .w_full()
        .h_full()
        .gap(spacing::SMALL)
        .child(row().w_full().grow(1.0).gap(spacing::SMALL).child(tile(shots.first())).child(tile(shots.get(1))))
        .child(row().w_full().grow(1.0).gap(spacing::SMALL).child(tile(shots.get(2))).child(tile(shots.get(3))))
}

// MARK: - Data feeds

/// Permission counts and screenshots load only while Home shows their widget.
pub(super) fn poll_feeds(s: &mut AppState) -> bool {
    let mut changed = false;
    if let Some(worker) = &s.home.shots_worker {
        match worker.try_recv() {
            Ok(raw) => {
                s.home.shots_worker = None;
                if let Some(assets) = &s.assets {
                    s.home.shots = raw
                        .into_iter()
                        .map(|shot| Shot {
                            session_id: shot.session_id,
                            agent: shot.agent,
                            title: shot.title,
                            timestamp: shot.timestamp,
                            image: assets.cache.load(shot.bytes),
                        })
                        .collect();
                }
                changed = true;
            }
            Err(mpsc::TryRecvError::Disconnected) => s.home.shots_worker = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    if let Some(worker) = &s.home.churn_worker {
        match worker.try_recv() {
            Ok(files) => {
                s.home.churn_worker = None;
                s.home.churn = files;
                changed = true;
            }
            Err(mpsc::TryRecvError::Disconnected) => s.home.churn_worker = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    if s.fixture || !s.ready || s.destination != Destination::Home {
        return changed;
    }
    // `git log --numstat` can take seconds on a large repo: off-thread, cached 120 s like Mac.
    if s.home.widgets.contains(&Widget::HotFiles)
        && s.home.churn_worker.is_none()
        && s.home.churn_at.is_none_or(|at| at.elapsed() >= Duration::from_secs(120))
    {
        s.home.churn_at = Some(Instant::now());
        let roots: Vec<_> = s.projects.iter().map(|project| project.root_path.clone()).collect();
        let (send, receive) = mpsc::channel();
        s.home.churn_worker = Some(receive);
        std::thread::spawn(move || {
            let git = Git::new(None, HashMap::new());
            let since = now_unix_ms() / 1000 - 7 * DAY;
            let mut merged: HashMap<String, i64> = HashMap::new();
            for root in roots {
                for entry in git.file_churn(root, since).unwrap_or_default() {
                    *merged.entry(entry.path).or_default() += entry.lines;
                }
            }
            let mut files: Vec<_> = merged.into_iter().collect();
            files.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let _ = send.send(files);
        });
    }
    let stale = |at: Option<Instant>| at.is_none_or(|at| at.elapsed() >= Duration::from_secs(60));
    if s.home.widgets.contains(&Widget::Permissions) && stale(s.home.permissions_at) {
        s.home.permissions_at = Some(Instant::now());
        // Same store and path as Mac; opening creates it when missing.
        let path = Path::new(&s.service.tmux.support_dir).join("permissions.sqlite");
        let since = now_unix_ms() - 7 * DAY * 1000;
        let next = CorePermissionLogStore::open_path(&path)
            .and_then(|store| store.top_patterns(since, None, None, 10))
            .unwrap_or_default();
        changed |= next != s.home.permissions;
        s.home.permissions = next;
    }
    if s.home.widgets.contains(&Widget::Screenshots)
        && s.home.shots_worker.is_none()
        && stale(s.home.shots_at)
    {
        s.home.shots_at = Some(Instant::now());
        let sessions = s.sessions.clone();
        let home = std::env::var("HOME").unwrap_or_default();
        let (send, receive) = mpsc::channel();
        s.home.shots_worker = Some(receive);
        std::thread::spawn(move || {
            let _ = send.send(super::screenshots::recent(&sessions, &home, 4));
        });
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_and_packing_match_mac() {
        let geometry = Geometry::new(1240.0);
        assert_eq!(geometry.columns, 6);
        assert!((geometry.cell - 1160.0 / 6.0).abs() < 0.01);
        assert_eq!(Geometry::new(300.0).columns, 2);
        // Wide, medium, large, small: the small fills the hole beside the large.
        let places = pack(&[(4, 1), (2, 1), (2, 2), (1, 1)], 4);
        assert_eq!(places, [(0, 0), (0, 1), (2, 1), (0, 2)]);
    }

    #[test]
    fn streaks() {
        let mut days = [0usize; 371];
        days[1] = 1;
        days[2] = 3;
        days[5] = 1;
        days[6] = 1;
        days[7] = 1;
        assert_eq!(current_streak(&days), 2);
        days[0] = 1;
        assert_eq!(current_streak(&days), 3);
        assert_eq!(longest_streak(&days, 370), 3);
        assert_eq!(thousands(1234567), "1,234,567");
    }
}
