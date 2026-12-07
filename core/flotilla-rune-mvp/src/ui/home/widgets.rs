//! Home widget grid, ported from the Mac `Features/Home/Widgets` sources: `HomeWidgetKind`,
//! `HomeWidgetEntry`, `HomeWidgetEditor`, `HomeWidgetGridGeometry`, `HomeWidgetPacker`,
//! `HomeWidgetCard`, the settings popover, gallery sheet, empty state, skeleton and contents.

use super::*;
use flotilla_core::{
    agents::all_agent_descriptors,
    domain::AgentKind,
    store::{CorePermissionLogStore, CorePermissionPatternCount},
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const GAP: f32 = 16.0;
const CARD_PADDING: f32 = 14.0;
const CARD_RADIUS: f32 = 20.0;
const PREVIEW_CELL: f32 = 170.0;
const LAYOUT_FILE: &str = "home-widgets.json";
const LEGACY_FILE: &str = "home-widgets";
const DEFAULT_GRID_WIDTH: f32 = 1240.0;

// MARK: - Kinds and sizes

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Size {
    Small,
    Medium,
    Large,
    Wide,
}

impl Size {
    const ALL: [Self; 4] = [Self::Small, Self::Medium, Self::Large, Self::Wide];

    fn raw(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
            Self::Wide => "wide",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Small => "Small",
            Self::Medium => "Medium",
            Self::Large => "Large",
            Self::Wide => "Wide",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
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

impl Kind {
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

    /// Mac `HomeWidgetKind.rawValue`, persisted in `Entry::kind`.
    fn raw(self) -> &'static str {
        match self {
            Self::NeedsYou => "needsYou",
            Self::Review => "reviewQueue",
            Self::LooseEnds => "looseEnds",
            Self::Screenshots => "agentScreenshots",
            Self::Streak => "streak",
            Self::Today => "today",
            Self::Hours => "busiestHours",
            Self::HotFiles => "hotFiles",
            Self::Permissions => "topPermissions",
            Self::Contributions => "contributions",
            Self::Rhythm => "weeklyRhythm",
            Self::Share => "agentShare",
            Self::Growth => "codebaseGrowth",
        }
    }

    /// Ids of the line-per-widget file the previous Rune build wrote.
    fn legacy(self) -> &'static str {
        match self {
            Self::NeedsYou => "needs-you",
            Self::Review => "review-queue",
            Self::LooseEnds => "loose-ends",
            Self::Screenshots => "agent-screenshots",
            Self::Streak => "streak",
            Self::Today => "today",
            Self::Hours => "busiest-hours",
            Self::HotFiles => "hot-files",
            Self::Permissions => "top-permissions",
            Self::Contributions => "contributions",
            Self::Rhythm => "weekly-rhythm",
            Self::Share => "agent-share",
            Self::Growth => "codebase-growth",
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

    fn subtitle(self) -> &'static str {
        match self {
            Self::NeedsYou => "Sessions waiting on you, oldest first",
            Self::Review => "Sessions ready for review, with their diff size",
            Self::LooseEnds => "Uncommitted work, unpushed commits and worktrees",
            Self::Screenshots => "The newest screenshots your agents sent",
            Self::Streak => "Consecutive days with a commit",
            Self::Today => "Commits, lines and sessions started today",
            Self::Hours => "When your fleet commits most",
            Self::HotFiles => "The files changed most recently",
            Self::Permissions => "What agents ask permission for most",
            Self::Contributions => "A year of commits, one square per day",
            Self::Rhythm => "Lines added and removed by day",
            Self::Share => "Which agents wrote your commits",
            Self::Growth => "Net lines added over time",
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

    fn sizes(self) -> &'static [Size] {
        use Size::*;
        match self {
            Self::NeedsYou | Self::Share => &[Small, Medium, Large],
            Self::Review | Self::HotFiles => &[Medium, Large],
            Self::LooseEnds | Self::Today | Self::Permissions => &[Small, Medium],
            Self::Screenshots | Self::Growth => &[Medium, Large, Wide],
            Self::Streak => &[Small],
            Self::Hours | Self::Rhythm => &[Medium],
            Self::Contributions => &[Medium, Wide],
        }
    }

    fn default_size(self) -> Size {
        match self {
            Self::Review | Self::Screenshots => Size::Large,
            Self::Contributions | Self::Growth => Size::Wide,
            Self::Streak => Size::Small,
            _ => Size::Medium,
        }
    }

    /// Time-window choices in days, the default first.
    fn windows(self) -> Option<&'static [i64]> {
        match self {
            Self::Hours => Some(&[30, 90, 365]),
            Self::HotFiles | Self::Permissions => Some(&[7, 30]),
            Self::Rhythm => Some(&[14, 28, 56]),
            Self::Share => Some(&[7, 30, 90]),
            Self::Growth => Some(&[84, 182]),
            _ => None,
        }
    }

    fn has_agent_filter(self) -> bool {
        matches!(self, Self::Permissions | Self::Screenshots)
    }

    /// `(columns, rows)`; Codebase growth's Large is a 4×1 strip, as on Mac.
    fn span(self, size: Size, columns: usize) -> (usize, usize) {
        let (width, height) = match (self, size) {
            (_, Size::Wide) => (columns, 1),
            (Self::Growth, Size::Large) => (4, 1),
            (_, Size::Small) => (1, 1),
            (_, Size::Medium) => (2, 1),
            (_, Size::Large) => (2, 2),
        };
        (width.min(columns), height)
    }
}

// MARK: - Entries

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Config {
    #[serde(rename = "projectID", default, skip_serializing_if = "Option::is_none")]
    project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    time_window_days: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent: Option<String>,
}

/// Mac `HomeWidgetEntry`, same JSON shape; an unknown kind is kept but not drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    id: String,
    kind: String,
    size: String,
    #[serde(default)]
    config: Config,
}

impl Entry {
    fn new(kind: Kind, size: Size) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string().to_uppercase(),
            kind: kind.raw().into(),
            size: size.raw().into(),
            config: Config::default(),
        }
    }

    fn kind(&self) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.raw() == self.kind)
    }

    /// The saved size when the kind supports it, else the kind's default.
    fn size(&self) -> Size {
        let kind = self.kind();
        Size::ALL
            .into_iter()
            .find(|size| size.raw() == self.size)
            .filter(|size| kind.is_none_or(|kind| kind.sizes().contains(size)))
            .or(kind.map(Kind::default_size))
            .unwrap_or(Size::Medium)
    }

    fn window(&self, kind: Kind) -> i64 {
        let options = kind.windows().unwrap_or(&[30]);
        self.config
            .time_window_days
            .filter(|days| options.contains(days))
            .unwrap_or(options[0])
    }

    fn agent(&self) -> Option<AgentKind> {
        let raw = self.config.agent.as_deref()?;
        all_agent_descriptors()
            .into_iter()
            .map(|descriptor| descriptor.kind)
            .find(|agent| agent.case_name() == raw)
    }
}

fn default_layout() -> Vec<Entry> {
    [Kind::Contributions, Kind::Rhythm, Kind::Share, Kind::Hours, Kind::Growth]
        .into_iter()
        .map(|kind| Entry::new(kind, kind.default_size()))
        .collect()
}

// MARK: - Editor state

struct Dragging {
    id: String,
    /// The card's frame when the drag began, in grid coordinates.
    start: [f32; 4],
    dx: f32,
    dy: f32,
    last_swap: Option<String>,
}

struct Resize {
    id: String,
    start: [f32; 2],
    proposed: Size,
}

enum RawFeed {
    Churn(Vec<(String, i64)>),
    Shots(Vec<super::screenshots::RawShot>),
}

enum FeedData {
    Churn(Vec<(String, i64)>),
    Permissions(Vec<CorePermissionPatternCount>),
    Shots(Vec<Shot>),
}

struct Feed {
    at: Instant,
    data: Option<FeedData>,
    worker: Option<Receiver<RawFeed>>,
}

/// Mac `HomeWidgetEditor` (entries, edit-session draft, drag and resize), plus the grid's
/// measured width and one data feed per distinct widget configuration.
pub(crate) struct Grid {
    entries: Vec<Entry>,
    committed: Vec<Entry>,
    editing: bool,
    gallery: Option<(Kind, Size)>,
    settings: Option<String>,
    menu: Option<(String, [f32; 2])>,
    drag: Option<Dragging>,
    resize: Option<Resize>,
    width: f32,
    feeds: HashMap<String, Feed>,
}

impl Default for Grid {
    fn default() -> Self {
        let entries = default_layout();
        Self {
            committed: entries.clone(),
            entries,
            editing: false,
            gallery: None,
            settings: None,
            menu: None,
            drag: None,
            resize: None,
            width: DEFAULT_GRID_WIDTH,
            feeds: HashMap::new(),
        }
    }
}

impl Grid {
    pub(super) fn load(&mut self, support: &Path) {
        let entries = std::fs::read_to_string(support.join(LAYOUT_FILE))
            .ok()
            .and_then(|json| serde_json::from_str::<Vec<Entry>>(&json).ok())
            .or_else(|| {
                let legacy = std::fs::read_to_string(support.join(LEGACY_FILE)).ok()?;
                Some(
                    legacy
                        .lines()
                        .filter_map(|id| Kind::ALL.into_iter().find(|kind| kind.legacy() == id))
                        .map(|kind| Entry::new(kind, kind.default_size()))
                        .collect(),
                )
            });
        if let Some(entries) = entries {
            self.committed = entries.clone();
            self.entries = entries;
        }
    }

    pub(crate) fn gallery_open(&self) -> bool {
        self.gallery.is_some()
    }

    pub(crate) fn close_gallery(&mut self) {
        self.gallery = None;
    }

    /// The size a widget lays out at: the resize handle's snapped proposal, else its own.
    fn live_size(&self, entry: &Entry) -> Size {
        match &self.resize {
            Some(resize) if resize.id == entry.id => resize.proposed,
            _ => entry.size(),
        }
    }

    fn begin_editing(&mut self) {
        self.editing = true;
        self.menu = None;
    }

    fn cancel(&mut self) {
        self.editing = false;
        self.drag = None;
        self.resize = None;
        self.settings = None;
        self.entries = self.committed.clone();
    }
}

fn save(s: &mut AppState) {
    s.home.grid.committed = s.home.grid.entries.clone();
    if s.fixture {
        return;
    }
    let path = Path::new(&s.service.tmux.support_dir).join(LAYOUT_FILE);
    let temp = path.with_extension("tmp");
    let json = serde_json::to_string_pretty(&s.home.grid.entries).unwrap_or_default();
    if let Err(error) = std::fs::write(&temp, json).and_then(|_| std::fs::rename(temp, path)) {
        s.message = Some(format!("Could not save Home widgets: {error}"));
    }
}

/// Every layout change goes through here: inside an edit session it stays a draft for Done or
/// Cancel; outside one (context menu, settings) it saves at once, as on Mac.
fn mutate(s: &mut AppState, change: impl FnOnce(&mut Vec<Entry>)) {
    let before = s.home.grid.entries.clone();
    change(&mut s.home.grid.entries);
    if s.home.grid.entries != before && !s.home.grid.editing {
        save(s);
    }
}

fn commit(s: &mut AppState) {
    let grid = &mut s.home.grid;
    grid.editing = false;
    grid.drag = None;
    grid.resize = None;
    grid.settings = None;
    save(s);
}

fn move_to(entries: &mut Vec<Entry>, id: &str, index: usize) {
    if let Some(from) = entries.iter().position(|entry| entry.id == id) {
        let entry = entries.remove(from);
        entries.insert(index.min(entries.len()), entry);
    }
}

fn shift(s: &mut AppState, id: &str, by: isize) {
    s.home.grid.menu = None;
    mutate(s, |entries| {
        if let Some(index) = entries.iter().position(|entry| entry.id == id) {
            move_to(entries, id, index.saturating_add_signed(by));
        }
    });
}

fn set_size(s: &mut AppState, id: &str, size: Size) {
    mutate(s, |entries| {
        if let Some(entry) = entries.iter_mut().find(|entry| entry.id == id) {
            entry.size = size.raw().into();
        }
    });
}

fn set_config(s: &mut AppState, id: &str, change: impl FnOnce(&mut Config, Kind)) {
    mutate(s, |entries| {
        if let Some(entry) = entries.iter_mut().find(|entry| entry.id == id) {
            if let Some(kind) = entry.kind() {
                change(&mut entry.config, kind);
            }
        }
    });
}

fn remove(s: &mut AppState, id: &str) {
    s.home.grid.menu = None;
    s.home.grid.settings = None;
    mutate(s, |entries| entries.retain(|entry| entry.id != id));
}

fn open_gallery(s: &mut AppState) {
    s.home.grid.menu = None;
    s.home.grid.settings = None;
    s.home.grid.gallery = Some((Kind::NeedsYou, Kind::NeedsYou.default_size()));
}

/// Cmd/Ctrl+E toggles editing (Done commits); Escape backs out of the innermost widget state,
/// cancelling an edit session last. Home only.
pub(crate) fn handle_key(s: &mut AppState, ev: &rune::KeyEvent) -> bool {
    if s.destination != Destination::Home || s.creating || s.palette.open || s.confirmation.is_some() {
        return false;
    }
    let grid = &mut s.home.grid;
    if matches!(ev.key, rune::Key::Escape) {
        if grid.gallery.take().is_some() || grid.menu.take().is_some() || grid.settings.take().is_some() {
            return true;
        }
        if grid.editing {
            grid.cancel();
            return true;
        }
        return false;
    }
    if ev.is_command('e') && grid.gallery.is_none() {
        if grid.editing {
            commit(s);
        } else {
            grid.begin_editing();
        }
        return true;
    }
    false
}

// MARK: - Geometry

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

    fn frame(&self, (column, row): (usize, usize), (width, height): (usize, usize)) -> [f32; 4] {
        let pitch = self.cell + GAP;
        [
            self.origin + column as f32 * pitch,
            row as f32 * pitch,
            self.extent(width),
            self.extent(height),
        ]
    }

    /// Mac `nearestSize`: the supported size whose footprint is closest to `target`.
    fn nearest(&self, target: [f32; 2], kind: Kind) -> Size {
        let pitch = self.cell + GAP;
        let want = [(target[0] + GAP) / pitch, (target[1] + GAP) / pitch];
        let distance = |size: Size| {
            let (w, h) = kind.span(size, self.columns);
            (w as f32 - want[0]).abs() + (h as f32 - want[1]).abs()
        };
        kind.sizes()
            .iter()
            .copied()
            .min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
            .unwrap_or(kind.default_size())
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

/// Mac `HomeWidgetGridGeometry.moveTarget`: the dragged widget takes the slot of the widget
/// under the pointer, or the end when below everything. The same target can't swap twice in a
/// row, so the reflow a swap causes doesn't bounce two widgets back and forth.
fn move_target(
    pointer: [f32; 2],
    dragged: &str,
    order: &[(&str, [f32; 4])],
    last_swap: Option<&str>,
) -> (Option<usize>, Option<String>) {
    let contains = |[x, y, w, h]: [f32; 4]| {
        pointer[0] >= x && pointer[0] <= x + w && pointer[1] >= y && pointer[1] <= y + h
    };
    if let Some((index, (target, _))) = order
        .iter()
        .enumerate()
        .find(|(_, (id, frame))| *id != dragged && contains(*frame))
    {
        if Some(*target) == last_swap {
            return (None, last_swap.map(str::to_owned));
        }
        return (Some(index), Some((*target).to_owned()));
    }
    let bottom = order.iter().map(|(_, frame)| frame[1] + frame[3]).fold(0.0, f32::max);
    if pointer[1] > bottom && order.last().is_some_and(|(id, _)| *id != dragged) {
        return (Some(order.len()), None);
    }
    (None, None)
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

/// Mac `HomeWidgetSkeleton`: a title bar over a size-dependent stack of rows.
/// ponytail: drawn at the pulse's resting opacity; the 1.5 s pulse and sweep need a
/// frame-driven timer, add one if the static placeholder reads as stuck.
fn skeleton(size: Size) -> El {
    const RATIOS: [f32; 6] = [0.74, 0.52, 0.86, 0.45, 0.67, 0.58];
    let (title, rows, height) = match size {
        Size::Small => (72.0, 2, 10.0),
        Size::Medium | Size::Wide => (120.0, 3, 14.0),
        Size::Large => (160.0, 6, 14.0),
    };
    let block = primary().alpha(0.16);
    let mut stack = col()
        .w_full()
        .grow(1.0)
        .gap(spacing::SMALL)
        .label("Loading")
        .child(el().w(title).h(12.0).radius(3.0).fill(block));
    for ratio in RATIOS.into_iter().take(rows) {
        stack = stack.child(
            row()
                .w_full()
                .child(el().grow(ratio).h(height).radius(3.0).fill(block))
                .child(el().grow(1.0 - ratio)),
        );
    }
    stack
}

// MARK: - Scope

/// The project filter as it resolves today: all projects, one, or one that was removed.
enum Scope<'a> {
    All,
    Project(&'a CoreProjectRecord),
    Removed,
}

impl Scope<'_> {
    fn id(&self) -> Option<&str> {
        match self {
            Self::Project(project) => Some(&project.id),
            _ => None,
        }
    }

    fn includes(&self, project_id: Option<&str>) -> bool {
        self.id().is_none_or(|id| project_id == Some(id))
    }
}

fn scope<'a>(s: &'a AppState, entry: &Entry) -> Scope<'a> {
    match &entry.config.project_id {
        None => Scope::All,
        Some(id) => s
            .projects
            .iter()
            .find(|project| &project.id == id)
            .map_or(Scope::Removed, Scope::Project),
    }
}

fn scoped_projects<'a>(s: &'a AppState, scope: &Scope) -> Vec<&'a CoreProjectRecord> {
    s.projects.iter().filter(|project| scope.includes(Some(&project.id))).collect()
}

fn queue<'a>(s: &'a AppState, list: FleetSmartList, scope: &Scope) -> Vec<&'a CoreSessionRecord> {
    let mut sessions: Vec<_> = list
        .filter(&s.sessions, &s.ci_needs_you)
        .into_iter()
        .filter(|session| scope.includes(session.project_id.as_deref()))
        .collect();
    sessions.sort_by_key(|session| {
        session
            .status_changed_at_unix_ms
            .unwrap_or(session.last_active_at_unix_ms)
    });
    sessions
}

// MARK: - Section

fn bordered_button(s: &AppState, key: &'static str, title: &'static str, glyph: Option<&str>) -> El {
    let mut control = button_content(key, title)
        .px(spacing::MEDIUM)
        .h(28.0)
        .center_y()
        .gap(spacing::X_SMALL)
        .radius(radii::SMALL)
        .fill(color(dark::surfaces::ELEVATED))
        .border(borders::HAIRLINE, color(dark::stroke::SUBTLE));
    if let Some(glyph) = glyph {
        control = control.child(icon(s, glyph, 12.0).pixels_tint(primary()));
    }
    control.child(label(title, 13.0, 500.0, primary()))
}

fn prominent_button(s: &AppState, key: String, title: &'static str, glyph: Option<&str>) -> El {
    let mut control = button_content(key, title)
        .px(spacing::MEDIUM)
        .h(28.0)
        .center_y()
        .gap(spacing::X_SMALL)
        .radius(radii::SMALL)
        .fill(accent());
    if let Some(glyph) = glyph {
        control = control.child(icon(s, glyph, 12.0).pixels_tint(rune::Color::BLACK));
    }
    control.child(label(title, 13.0, 600.0, rune::Color::BLACK))
}

/// `HomeWidgetGrid`: "Your activity" with Edit Widgets, or the edit-session controls.
pub(super) fn section(s: &AppState) -> El {
    let shortcut = if cfg!(target_os = "macos") { "⌘E" } else { "Ctrl+E" };
    let mut header = row()
        .w_full()
        .center_y()
        .gap(spacing::SMALL)
        .child(heading("Your activity", 19.0))
        .child(el().grow(1.0).min_w(spacing::MEDIUM));
    if s.home.grid.editing {
        header = header
            .child(
                button_content("home-widgets-reset", "Reset to Default")
                    .px(spacing::SMALL)
                    .h(28.0)
                    .center_y()
                    .child(label("Reset to Default", 13.0, 400.0, secondary()))
                    .on_press(|s: &mut AppState| mutate(s, |entries| *entries = default_layout())),
            )
            .child(bordered_button(s, "home-widgets-add", "Add Widget", Some("plus")).on_press(open_gallery))
            .child(
                bordered_button(s, "home-widgets-cancel", "Cancel", None)
                    .on_press(|s: &mut AppState| s.home.grid.cancel()),
            )
            .child(
                prominent_button(s, "home-widgets-done".into(), "Done", None).on_press_tx(
                    |s: &mut AppState, tx| {
                        commit(s);
                        tx.focus("home-widgets-edit", true);
                    },
                ),
            );
    } else {
        header = header.child(
            bordered_button(s, "home-widgets-edit", "Edit Widgets", Some("layout-grid"))
                .help(format!("Add, remove, resize and rearrange widgets ({shortcut})"))
                .on_press_tx(|s: &mut AppState, tx| {
                    s.home.grid.begin_editing();
                    tx.focus("home-widgets-done", true);
                }),
        );
    }
    col()
        .key("home-widgets-grid")
        .label("Home widgets")
        .w_full()
        .gap(spacing::MEDIUM)
        .child(header)
        .child(layout(s))
}

fn frames(s: &AppState, geometry: &Geometry) -> Vec<[f32; 4]> {
    let grid = &s.home.grid;
    let spans: Vec<_> = grid
        .entries
        .iter()
        .map(|entry| entry.kind().map_or((0, 0), |kind| kind.span(grid.live_size(entry), geometry.columns)))
        .collect();
    // Unknown kinds take no cell.
    let placed: Vec<_> = spans.iter().copied().filter(|span| span.0 > 0).collect();
    let mut places = pack(&placed, geometry.columns).into_iter();
    spans
        .into_iter()
        .map(|span| match span {
            (0, _) => [0.0; 4],
            span => geometry.frame(places.next().unwrap_or_default(), span),
        })
        .collect()
}

fn layout(s: &AppState) -> El {
    let grid = &s.home.grid;
    let geometry = Geometry::new(grid.width);
    let frames = frames(s, &geometry);
    let content = frames.iter().map(|frame| frame[1] + frame[3]).fold(0.0, f32::max);
    let empty = grid.entries.iter().all(|entry| entry.kind().is_none());
    // While editing, one spare row below: somewhere to drop at the end, and the cells shown.
    let height = if empty {
        geometry.cell
    } else if grid.editing {
        content + GAP + geometry.cell
    } else {
        content
    };
    let mut container = el()
        .key("home-widgets-layout")
        .w_full()
        .h(height)
        .on_layout(|s: &mut AppState, [_, _, width, _]| {
            if (s.home.grid.width - width).abs() > 0.5 {
                s.home.grid.width = width;
            }
        });
    if empty {
        return container.child(empty_state(s, &geometry));
    }
    if grid.editing {
        let rows = ((height + GAP) / (geometry.cell + GAP)).floor().max(1.0) as usize;
        for index in 0..rows * geometry.columns {
            let [x, y, w, h] = geometry.frame((index % geometry.columns, index / geometry.columns), (1, 1));
            container = container.child(
                el().pin(Some(x), Some(y), None, None)
                    .size(w, h)
                    .radius(CARD_RADIUS)
                    .border(borders::THIN, primary().alpha(0.1))
                    .border_dash(4.0, 4.0),
            );
        }
    }
    let mut lifted = None;
    for (entry, &[x, y, w, h]) in grid.entries.iter().zip(&frames) {
        if entry.kind().is_none() {
            continue;
        }
        let placed = placed_card(s, entry, [x, y, w, h]);
        match &grid.drag {
            Some(drag) if drag.id == entry.id => {
                // The slot it will land in, then the card itself following the pointer.
                container = container.child(
                    el().pin(Some(x), Some(y), None, None)
                        .size(w, h)
                        .radius(CARD_RADIUS)
                        .fill(accent().alpha(0.08))
                        .border(1.5, accent().alpha(0.5))
                        .border_dash(6.0, 5.0),
                );
                lifted = Some(
                    placed
                        .pin(Some(drag.start[0] + drag.dx), Some(drag.start[1] + drag.dy), None, None)
                        .size(w, h)
                        .scale(1.03)
                        .shadow(10.0, 18.0, rune::Color::BLACK.alpha(0.35)),
                );
            }
            _ => container = container.child(placed.pin(Some(x), Some(y), None, None).size(w, h)),
        }
    }
    if let Some(lifted) = lifted {
        container = container.child(lifted);
    }
    let scrim = |dismiss: fn(&mut AppState)| {
        el().pin(Some(-10_000.0), Some(-10_000.0), Some(-10_000.0), Some(-10_000.0))
            .on_press(dismiss)
    };
    if let Some(index) = grid.settings.as_ref().and_then(|id| grid.entries.iter().position(|entry| &entry.id == id)) {
        container = container
            .child(scrim(|s| s.home.grid.settings = None))
            .child(settings_popover(s, &grid.entries[index], frames[index], grid.width));
    }
    if let Some((id, at)) = &grid.menu {
        if let Some(entry) = grid.entries.iter().find(|entry| &entry.id == id) {
            container = container
                .child(scrim(|s| s.home.grid.menu = None))
                .child(context_menu(s, entry, *at, grid.width));
        }
    }
    container
}

fn drag_moved(s: &mut AppState, id: &str, drag: &rune::Drag) {
    let Some(state) = s.home.grid.drag.as_mut() else {
        return;
    };
    state.dx = drag.dx;
    state.dy = drag.dy;
    if drag.dx.hypot(drag.dy) < 4.0 {
        return;
    }
    // Where the press landed in the card, carried along by the drag: no window coordinates,
    // so Home's scroll offset doesn't matter.
    let pointer = [
        state.start[0] + drag.start_x + drag.dx,
        state.start[1] + drag.start_y + drag.dy,
    ];
    let last = state.last_swap.clone();
    let geometry = Geometry::new(s.home.grid.width);
    let frames = frames(s, &geometry);
    let (index, swap) = {
        let order: Vec<_> = s.home.grid.entries.iter().map(|entry| entry.id.as_str()).zip(frames).collect();
        move_target(pointer, id, &order, last.as_deref())
    };
    if let Some(index) = index {
        move_to(&mut s.home.grid.entries, id, index);
    }
    if let Some(state) = s.home.grid.drag.as_mut() {
        state.last_swap = swap;
    }
}

fn badge(key: String, title: String, diameter: f32) -> El {
    button_content(key, &title)
        .help(title)
        .size(diameter, diameter)
        .center()
        .radius(diameter / 2.0)
        .fill(color(dark::surfaces::ELEVATED))
        .border(borders::THIN, primary().alpha(0.15))
        .shadow(1.0, 2.0, rune::Color::BLACK.alpha(0.3))
}

/// The card plus, while editing, its badges: remove top-left, settings top-right and the
/// resize handle bottom-right. They sit outside the card's clip.
fn placed_card(s: &AppState, entry: &Entry, frame: [f32; 4]) -> El {
    let grid = &s.home.grid;
    let Some(kind) = entry.kind() else {
        return el();
    };
    let id = entry.id.clone();
    let mut outer = el()
        .key(format!("home-widget-slot-{}", entry.id))
        .child(
            card(s, entry, kind, grid.live_size(entry), false)
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .on_secondary_press_local(move |s: &mut AppState, press, _| {
                    s.home.grid.settings = None;
                    s.home.grid.menu = Some((id.clone(), [frame[0] + press.x, frame[1] + press.y]));
                }),
        );
    if !grid.editing {
        return outer;
    }
    let drag_id = entry.id.clone();
    outer = outer.on_drag(move |s: &mut AppState, drag, _| match drag.phase {
        rune::Phase::Down => {
            s.home.grid.menu = None;
            s.home.grid.drag = Some(Dragging {
                id: drag_id.clone(),
                start: frame,
                dx: 0.0,
                dy: 0.0,
                last_swap: None,
            });
        }
        rune::Phase::Move => drag_moved(s, &drag_id, drag),
        // A reorder stays in the edit draft; Cancel puts it back.
        rune::Phase::Up => s.home.grid.drag = None,
    });
    let remove_id = entry.id.clone();
    outer = outer.child(
        badge(format!("home-remove-{}", kind.raw()), format!("Remove {}", kind.title()), 20.0)
            .pin(Some(-7.0), Some(-7.0), None, None)
            .fill(color(dark::status::CRASHED))
            .border(borders::THIN, rune::Color::WHITE.alpha(0.7))
            .child(icon(s, "minus", 11.0).pixels_tint(rune::Color::WHITE))
            .on_press(move |s: &mut AppState| remove(s, &remove_id)),
    );
    let settings_id = entry.id.clone();
    outer = outer.child(
        badge(format!("home-settings-{}", kind.raw()), format!("{} settings", kind.title()), 22.0)
            .pin(None, Some(8.0), Some(8.0), None)
            .child(icon(s, "sliders-horizontal", 11.0).pixels_tint(primary()))
            .on_press(move |s: &mut AppState| s.home.grid.settings = Some(settings_id.clone())),
    );
    if kind.sizes().len() > 1 {
        let resize_id = entry.id.clone();
        let resizing = grid.resize.as_ref().is_some_and(|resize| resize.id == entry.id);
        outer = outer.child(
            badge(format!("home-resize-{}", kind.raw()), format!("Resize {}", kind.title()), 22.0)
                .pin(None, None, Some(6.0), Some(6.0))
                .opacity(if resizing { 1.0 } else { 0.7 })
                .child(icon(s, "move-diagonal-2", 10.0).pixels_tint(primary()))
                .on_drag(move |s: &mut AppState, drag, _| {
                    let grid = &mut s.home.grid;
                    match drag.phase {
                        rune::Phase::Down => {
                            let size = grid.entries.iter().find(|entry| entry.id == resize_id).map(Entry::size);
                            grid.resize = size.map(|proposed| Resize {
                                id: resize_id.clone(),
                                start: [frame[2], frame[3]],
                                proposed,
                            });
                        }
                        rune::Phase::Move => {
                            let geometry = Geometry::new(grid.width);
                            if let Some(resize) = grid.resize.as_mut() {
                                resize.proposed =
                                    geometry.nearest([resize.start[0] + drag.dx, resize.start[1] + drag.dy], kind);
                            }
                        }
                        rune::Phase::Up => {
                            if let Some(resize) = grid.resize.take().filter(|_| !drag.cancelled()) {
                                set_size(s, &resize.id, resize.proposed);
                            }
                        }
                    }
                }),
        );
    }
    outer
}

/// `HomeWidgetCard`: surface, hairline edge, glyph + title (+ count, + config summary).
fn card(s: &AppState, entry: &Entry, kind: Kind, size: Size, preview: bool) -> El {
    let scope = scope(s, entry);
    let count = match kind {
        Kind::NeedsYou => Some(queue(s, FleetSmartList::NeedsYou, &scope).len()),
        Kind::Review => Some(queue(s, FleetSmartList::Ready, &scope).len()),
        _ => None,
    };
    let mut summary = Vec::new();
    if let Scope::Project(project) = &scope {
        summary.push(project.name.clone());
    }
    if kind.windows().is_some_and(|options| entry.window(kind) != options[0]) {
        summary.push(format!("{}d", entry.window(kind)));
    }
    if let Some(agent) = entry.agent().filter(|_| kind.has_agent_filter()) {
        summary.push(agent.display_name().into());
    }
    let mut header = row()
        .w_full()
        .h(16.0)
        .center_y()
        .gap(5.0)
        .child(icon(s, kind.glyph(), 11.0).pixels_tint(accent()))
        .child(label(kind.title(), 13.0, 600.0, primary()).truncate());
    if let Some(count) = count.filter(|count| *count > 0) {
        header = header.child(label(count.to_string(), 12.0, 500.0, tertiary()));
    }
    if !summary.is_empty() {
        header = header.child(
            label(format!("· {}", summary.join(" · ")), 11.0, 400.0, tertiary())
                .min_w(0.0)
                .truncate(),
        );
    }
    let body = match scope {
        Scope::Removed => removed_state(s, entry),
        _ => content(s, entry, kind, size, &scope),
    };
    let editing = !preview && s.home.grid.editing;
    col()
        .key(if preview {
            format!("home-widget-preview-{}", kind.raw())
        } else {
            format!("home-widget-{}", kind.raw())
        })
        .padding(CARD_PADDING)
        .gap(spacing::SMALL + 2.0)
        .radius(CARD_RADIUS)
        .clip_rounded(CARD_RADIUS)
        .fill(color(dark::surfaces::PANEL))
        .border(borders::THIN, primary().alpha(if editing { 0.16 } else { 0.08 }))
        .child(header.child(el().grow(1.0)))
        .child(body.w_full().grow(1.0).min_h(0.0))
}

fn removed_state(s: &AppState, entry: &Entry) -> El {
    let id = entry.id.clone();
    col()
        .w_full()
        .grow(1.0)
        .center()
        .gap(spacing::SMALL)
        .child(icon(s, "folder-search", 20.0).pixels_tint(tertiary()))
        .child(label("Project removed", 13.0, 500.0, secondary()))
        .child(
            button_content(format!("home-widget-pick-{}", entry.id), "Choose a project…")
                .child(label("Choose a project…", 12.0, 500.0, accent()))
                .on_press(move |s: &mut AppState| s.home.grid.settings = Some(id.clone())),
        )
}

// MARK: - Context menu and settings

fn menu_item(key: String, title: &str, checked: bool, danger: bool) -> El {
    row()
        .key(key)
        .label(title)
        .role("menuitem")
        .focusable(true)
        .w_full()
        .px(spacing::SMALL)
        .py(5.0)
        .gap(spacing::X_SMALL)
        .radius(radii::SMALL)
        .hover_fill(color(dark::stroke::SUBTLE))
        .child(label(if checked { "✓" } else { "" }, 12.0, 600.0, primary()).w(12.0))
        .child(label(title, 13.0, 400.0, if danger { color(dark::status::CRASHED) } else { primary() }))
}

fn divider() -> El {
    el().w_full().h(borders::HAIRLINE).my(3.0).fill(color(dark::stroke::SUBTLE))
}

/// The card's context menu: sizes, Move Earlier/Later, settings, remove, and Edit Widgets.
fn context_menu(s: &AppState, entry: &Entry, at: [f32; 2], width: f32) -> El {
    const WIDTH: f32 = 200.0;
    let Some(kind) = entry.kind() else {
        return el();
    };
    let mut menu = col()
        .key("home-widget-menu")
        .role("menu")
        .pin(Some(at[0].min(width - WIDTH).max(0.0)), Some(at[1].max(0.0)), None, None)
        .w(WIDTH)
        .padding(spacing::X_SMALL)
        .gap(1.0)
        .radius(radii::MEDIUM)
        .fill(color(dark::surfaces::ELEVATED))
        .border(borders::THIN, color(dark::stroke::SUBTLE))
        .shadow(6.0, 18.0, rune::Color::BLACK.alpha(0.35))
        .on_press(|_: &mut AppState| {});
    if kind.sizes().len() > 1 {
        let current = s.home.grid.live_size(entry);
        for &size in kind.sizes() {
            let id = entry.id.clone();
            menu = menu.child(
                menu_item(format!("home-menu-size-{}", size.raw()), size.label(), size == current, false).on_press(
                    move |s: &mut AppState| {
                        s.home.grid.menu = None;
                        set_size(s, &id, size);
                    },
                ),
            );
        }
        menu = menu.child(divider());
    }
    let (earlier, later, settings, removed) =
        (entry.id.clone(), entry.id.clone(), entry.id.clone(), entry.id.clone());
    menu = menu
        .child(
            menu_item("home-menu-earlier".into(), "Move Earlier", false, false)
                .on_press(move |s: &mut AppState| shift(s, &earlier, -1)),
        )
        .child(
            menu_item("home-menu-later".into(), "Move Later", false, false)
                .on_press(move |s: &mut AppState| shift(s, &later, 1)),
        )
        .child(menu_item("home-menu-settings".into(), "Widget Settings…", false, false).on_press(
            move |s: &mut AppState| {
                s.home.grid.menu = None;
                s.home.grid.settings = Some(settings.clone());
            },
        ))
        .child(divider())
        .child(
            menu_item("home-menu-remove".into(), "Remove Widget", false, true)
                .on_press(move |s: &mut AppState| remove(s, &removed)),
        );
    if !s.home.grid.editing {
        menu = menu.child(divider()).child(
            menu_item("home-menu-edit".into(), "Edit Widgets…", false, false)
                .on_press(|s: &mut AppState| s.home.grid.begin_editing()),
        );
    }
    menu
}

fn chip(key: String, title: &str, selected: bool) -> El {
    button_content(key, title)
        .checked(selected)
        .px(spacing::SMALL)
        .h(24.0)
        .center_y()
        .radius(radii::SMALL)
        .fill(if selected { accent().alpha(0.18) } else { color(dark::surfaces::PANEL) })
        .border(borders::HAIRLINE, if selected { accent().alpha(0.5) } else { color(dark::stroke::SUBTLE) })
        .child(label(title, 12.0, 500.0, if selected { accent() } else { primary() }))
}

/// `HomeWidgetSettingsPopover`: project on every widget, time window and agent where the kind
/// has them. Changes write straight through; the default window is stored as none.
fn settings_popover(s: &AppState, entry: &Entry, frame: [f32; 4], width: f32) -> El {
    const WIDTH: f32 = 280.0;
    let Some(kind) = entry.kind() else {
        return el();
    };
    let group = |title: &str| col().w_full().gap(6.0).child(label(title, 12.0, 500.0, secondary()));
    let all_id = entry.id.clone();
    let mut projects = row().w_full().flex_wrap().gap(4.0).child(
        chip("home-settings-project-all".into(), "All projects", entry.config.project_id.is_none())
            .on_press(move |s: &mut AppState| set_config(s, &all_id, |config, _| config.project_id = None)),
    );
    for project in &s.projects {
        let (id, project_id) = (entry.id.clone(), project.id.clone());
        projects = projects.child(
            chip(
                format!("home-settings-project-{}", project.id),
                &project.name,
                entry.config.project_id.as_deref() == Some(project.id.as_str()),
            )
            .on_press(move |s: &mut AppState| {
                let project_id = project_id.clone();
                set_config(s, &id, |config, _| config.project_id = Some(project_id));
            }),
        );
    }
    let mut panel = col()
        .key("home-widget-settings")
        .role("dialog")
        .label(format!("{} settings", kind.title()))
        .pin(
            Some((frame[0] + frame[2] - WIDTH).clamp(0.0, (width - WIDTH).max(0.0))),
            Some(frame[1] + 38.0),
            None,
            None,
        )
        .w(WIDTH)
        .padding(spacing::LARGE)
        .gap(spacing::MEDIUM)
        .radius(radii::LARGE)
        .fill(color(dark::surfaces::ELEVATED))
        .border(borders::THIN, color(dark::stroke::SUBTLE))
        .shadow(8.0, 24.0, rune::Color::BLACK.alpha(0.4))
        .on_press(|_: &mut AppState| {})
        .child(label(kind.title(), 14.0, 600.0, primary()))
        .child(group("Project").child(projects));
    if let Some(options) = kind.windows() {
        let current = entry.window(kind);
        let mut windows = row().gap(4.0);
        for &days in options {
            let id = entry.id.clone();
            windows = windows.child(
                chip(format!("home-settings-window-{days}"), &format!("{days} days"), current == days).on_press(
                    move |s: &mut AppState| {
                        set_config(s, &id, |config, kind| {
                            config.time_window_days = (kind.windows().map(|options| options[0]) != Some(days)).then_some(days);
                        })
                    },
                ),
            );
        }
        panel = panel.child(group("Time window").child(windows));
    }
    if kind.has_agent_filter() {
        let all_id = entry.id.clone();
        let mut agents = row().w_full().flex_wrap().gap(4.0).child(
            chip("home-settings-agent-all".into(), "All agents", entry.config.agent.is_none())
                .on_press(move |s: &mut AppState| set_config(s, &all_id, |config, _| config.agent = None)),
        );
        for descriptor in all_agent_descriptors() {
            let (id, raw) = (entry.id.clone(), descriptor.kind.case_name());
            agents = agents.child(
                chip(
                    format!("home-settings-agent-{raw}"),
                    descriptor.kind.display_name(),
                    entry.config.agent.as_deref() == Some(raw),
                )
                .on_press(move |s: &mut AppState| set_config(s, &id, |config, _| config.agent = Some(raw.into()))),
            );
        }
        panel = panel.child(group("Agent").child(agents));
    }
    panel
}

// MARK: - Empty state

/// `HomeWidgetGridEmptyState`: one dashed cell per column, real Streak / Today / Agent share
/// widgets dimmed behind, and the Add Widgets call to action on a plate.
fn empty_state(s: &AppState, geometry: &Geometry) -> El {
    let mut layer = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    for column in 0..geometry.columns {
        let [x, y, w, h] = geometry.frame((column, 0), (1, 1));
        layer = layer.child(
            el().pin(Some(x), Some(y), None, None)
                .size(w, h)
                .radius(CARD_RADIUS)
                .border(borders::THIN, primary().alpha(0.1))
                .border_dash(4.0, 4.0)
                .opacity(0.5),
        );
    }
    for (column, kind) in [Kind::Streak, Kind::Today, Kind::Share].into_iter().take(geometry.columns).enumerate() {
        let [x, y, w, h] = geometry.frame((column, 0), (1, 1));
        layer = layer.child(
            card(s, &Entry::new(kind, Size::Small), kind, Size::Small, true)
                .pin(Some(x), Some(y), None, None)
                .size(w, h)
                .opacity(0.32)
                .a11y_hidden(),
        );
    }
    let shortcut = if cfg!(target_os = "macos") { "⌘E" } else { "Ctrl+E" };
    layer.child(
        col().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().child(
            col()
                .items_center()
                .gap(spacing::SMALL)
                .px(spacing::X_LARGE)
                .py(spacing::LARGE)
                .radius(radii::LARGE)
                .fill(color(dark::surfaces::ELEVATED).alpha(0.88))
                .border(borders::THIN, primary().alpha(0.08))
                .shadow(6.0, 18.0, rune::Color::BLACK.alpha(0.35))
                .child(
                    prominent_button(s, "home-widgets-empty-add".into(), "Add Widgets", Some("plus"))
                        .h(34.0)
                        .px(spacing::LARGE)
                        .on_press(open_gallery),
                )
                .child(label(
                    format!("Your activity, your layout — {shortcut} to arrange."),
                    12.0,
                    400.0,
                    secondary(),
                )),
        ),
    )
}

// MARK: - Gallery

/// `HomeWidgetGallerySheet`: kind list, a live preview at the chosen size, Add Widget.
pub(crate) fn gallery(s: &AppState) -> El {
    const WIDTH: f32 = 900.0;
    const LIST: f32 = 280.0;
    let Some((selection, size)) = s.home.grid.gallery else {
        return el();
    };
    let mut list = col().w_full().padding(spacing::SMALL).gap(2.0);
    for kind in Kind::ALL {
        let selected = kind == selection;
        list = list.child(
            button_content(format!("home-gallery-{}", kind.raw()), kind.title())
                .checked(selected)
                .w_full()
                .px(spacing::SMALL)
                .py(6.0)
                .center_y()
                .gap(spacing::SMALL + 2.0)
                .radius(radii::SMALL)
                .fill(if selected { color(dark::stroke::SUBTLE) } else { rune::Color::TRANSPARENT })
                .hover_fill(color(dark::stroke::SUBTLE))
                .child(
                    el().size(26.0, 26.0)
                        .center()
                        .radius(7.0)
                        .fill(accent().alpha(0.12))
                        .child(icon(s, kind.glyph(), 13.0).pixels_tint(accent())),
                )
                .child(
                    col()
                        .min_w(0.0)
                        .grow(1.0)
                        .gap(1.0)
                        .child(label(kind.title(), 13.0, 600.0, primary()))
                        .child(label(kind.subtitle(), 11.0, 400.0, tertiary()).wrap()),
                )
                .on_press(move |s: &mut AppState| s.home.grid.gallery = Some((kind, kind.default_size()))),
        );
    }
    let (columns, rows) = selection.span(size, 4);
    let extent = |span: usize| span as f32 * PREVIEW_CELL + span.saturating_sub(1) as f32 * GAP;
    let natural = [extent(columns), extent(rows)];
    let available = [WIDTH - LIST - 2.0 * spacing::X_LARGE, 330.0];
    let scale = (available[0] / natural[0]).min(available[1] / natural[1]).min(1.0);
    let sizes = if selection.sizes().len() > 1 {
        selection.sizes().iter().fold(
            row().gap(2.0).padding(2.0).radius(radii::SMALL).fill(color(dark::surfaces::CANVAS)),
            |picker, &option| {
                picker.child(
                    button_content(format!("home-gallery-size-{}", option.raw()), option.label())
                        .checked(option == size)
                        .px(spacing::MEDIUM)
                        .h(24.0)
                        .center_y()
                        .radius(radii::SMALL)
                        .fill(if option == size { color(dark::surfaces::ELEVATED) } else { rune::Color::TRANSPARENT })
                        .child(label(option.label(), 12.0, 500.0, primary()))
                        .on_press(move |s: &mut AppState| {
                            if let Some((kind, _)) = s.home.grid.gallery {
                                s.home.grid.gallery = Some((kind, option));
                            }
                        }),
                )
            },
        )
    } else {
        row().h(28.0).center_y().child(label(format!("{} only", size.label()), 12.0, 400.0, tertiary()))
    };
    let detail = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .items_center()
        .gap(spacing::LARGE)
        .child(
            col()
                .items_center()
                .gap(4.0)
                .pt(spacing::X_LARGE)
                .child(label(selection.title(), 22.0, 700.0, primary()))
                .child(label(selection.subtitle(), 13.0, 400.0, secondary())),
        )
        .child(
            col().w_full().grow(1.0).min_h(0.0).center().child(
                card(s, &Entry::new(selection, size), selection, size, true)
                    .size(natural[0], natural[1])
                    .scale(scale)
                    .a11y_hidden(),
            ),
        )
        .child(sizes)
        .child(
            row()
                .w_full()
                .padding(spacing::LARGE)
                .center_y()
                .child(
                    bordered_button(s, "home-gallery-cancel", "Cancel", None)
                        .on_press(|s: &mut AppState| s.home.grid.gallery = None),
                )
                .child(el().grow(1.0))
                .child(
                    prominent_button(s, format!("home-gallery-add-{}", selection.raw()), "Add Widget", Some("plus"))
                        .on_press(move |s: &mut AppState| {
                            s.home.grid.gallery = None;
                            mutate(s, |entries| entries.push(Entry::new(selection, size)));
                        }),
                ),
        );
    row()
        .key("home-widget-gallery")
        .label("Add Widget")
        .role("dialog")
        .w(WIDTH)
        .h(600.0)
        .radius(radii::LARGE)
        .clip_rounded(radii::LARGE)
        .fill(color(dark::surfaces::PANEL))
        .border(borders::THIN, color(dark::stroke::SUBTLE))
        .child(col().w(LIST).h_full().child(list).scroll(rune::ScrollSpec::default()))
        .child(el().w(borders::HAIRLINE).h_full().fill(color(dark::stroke::SUBTLE)))
        .child(detail)
}

// MARK: - Content

fn content(s: &AppState, entry: &Entry, kind: Kind, size: Size, scope: &Scope) -> El {
    let projects = scoped_projects(s, scope);
    match kind {
        Kind::NeedsYou => return session_list(s, queue(s, FleetSmartList::NeedsYou, scope), size, "home-needs-you"),
        Kind::Review => return session_list(s, queue(s, FleetSmartList::Ready, scope), size, "home-review"),
        Kind::LooseEnds => return loose_ends(s, &projects, size),
        Kind::Screenshots => return screenshots(s, entry, scope, size),
        Kind::HotFiles => return hot_files(s, entry, scope, size),
        Kind::Permissions => return permissions(s, entry, scope, size),
        _ => {}
    }
    let window = entry.window(kind) as usize;
    let pending = !s.fixture && projects.iter().any(|project| s.home.repository(project).is_none());
    let commits = projects
        .iter()
        .filter_map(|project| s.home.repository(project))
        .flat_map(|repo| repo.commits.iter())
        .filter(|commit| commit.parents.len() < 2);
    let activity = Activity::collect(&s.home.clock, commits, window);
    let total: usize = activity.contributions.iter().sum();
    if pending && total == 0 {
        return skeleton(size);
    }
    match kind {
        Kind::Streak => streak(s, &activity),
        Kind::Today => today(s, &activity, scope, size),
        Kind::Contributions => {
            let today = s.home.clock.today();
            let weeks: i64 = if size == Size::Wide { 53 } else { 26 };
            let first = today - weekday(today) as i64 - (weeks - 1) * 7;
            let mut cells = row().w_full().gap(2.0);
            for week in 0..weeks {
                let mut column = col().grow(1.0).min_w(0.0).gap(2.0);
                for day in 0..7 {
                    let ago = today - (first + week * 7 + day);
                    let count = usize::try_from(ago).ok().and_then(|ago| activity.contributions.get(ago).copied());
                    let ink = match count {
                        Some(0) => color(dark::stroke::SUBTLE),
                        Some(count) => accent().alpha((0.25 + 0.15 * count as f32).min(1.0)),
                        None => rune::Color::TRANSPARENT,
                    };
                    let mut cell = el().w_full().h(9.0).radius(2.0).fill(ink);
                    if let Some(count) = count {
                        cell = cell.help(format!("{} · {ago} days ago · {count} commits", WEEKDAYS[day as usize]));
                    }
                    column = column.child(cell);
                }
                cells = cells.child(column);
            }
            let shown: usize = activity.contributions.iter().take((weeks * 7) as usize).sum();
            col()
                .w_full()
                .gap(spacing::SMALL)
                .child(caption(if size == Size::Wide {
                    format!("{total} commits in the past year")
                } else {
                    format!("{shown} commits in the past 6 months")
                }))
                .child(cells)
        }
        Kind::Rhythm => {
            let added: i64 = activity.lines.iter().map(|pair| pair.0).sum();
            let removed: i64 = activity.lines.iter().map(|pair| pair.1).sum();
            col()
                .w_full()
                .gap(spacing::SMALL)
                .child(caption(format!("+{added} / −{removed} lines · last {window} days")))
                .child(bars(activity.lines.iter().rev().map(|&(add, del)| add + del), false))
        }
        Kind::Share => {
            let total: usize = activity.share.values().sum();
            let mut shares: Vec<_> = activity.share.iter().collect();
            shares.sort_by_key(|(name, count)| (std::cmp::Reverse(**count), **name));
            if total == 0 {
                return all_clear(s, &format!("No commits in the last {window} days."));
            }
            let limit = match size {
                Size::Small => 2,
                Size::Medium | Size::Wide => 4,
                Size::Large => 8,
            };
            shares.into_iter().take(limit).fold(col().gap(4.0), |rows, (name, count)| {
                rows.child(caption(format!("{name} · {count} ({:.0}%)", *count as f64 / total as f64 * 100.0)))
            })
        }
        Kind::Hours => col()
            .w_full()
            .gap(spacing::SMALL)
            .child(caption(format!("Commits by local hour · last {window} days")))
            .child(hour_grid(&activity.hours)),
        Kind::Growth => col()
            .w_full()
            .gap(spacing::SMALL)
            .child(caption(format!(
                "{:+} net lines · last {} weeks",
                activity.growth.iter().sum::<i64>(),
                activity.growth.len()
            )))
            .child(bars(activity.growth.iter().rev().copied(), true)),
        _ => el(),
    }
}

fn session_list(s: &AppState, sessions: Vec<&CoreSessionRecord>, size: Size, prefix: &str) -> El {
    if sessions.is_empty() {
        return all_clear(s, "All clear");
    }
    let limit = match size {
        Size::Small => 2,
        Size::Medium | Size::Wide => 3,
        Size::Large => 8,
    };
    sessions.into_iter().take(limit).fold(col().w_full().gap(4.0), |rows, session| {
        let id = session.id.clone();
        rows.child(
            button(format!("{prefix}-session-{id}"), &session.title)
                .on_press(move |s: &mut AppState| s.select(id.clone())),
        )
    })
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
        .child(label(current.to_string(), 40.0, 700.0, if current > 0 { primary() } else { tertiary() }))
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

// MARK: - Today (small, medium)

fn today(s: &AppState, activity: &Activity, scope: &Scope, size: Size) -> El {
    let clock = &s.home.clock;
    let commits = activity.contributions[0];
    let (added, removed) = activity.lines[0];
    let started = s
        .sessions
        .iter()
        .filter(|session| scope.includes(session.project_id.as_deref()))
        .filter(|session| clock.day(session.created_at_unix_ms / 1000) == clock.today())
        .count();
    let mut body = col()
        .w_full()
        .gap(4.0)
        .child(
            row()
                .items_end()
                .gap(4.0)
                .child(label(commits.to_string(), 32.0, 700.0, primary()))
                .child(label(if commits == 1 { "commit" } else { "commits" }, 12.0, 400.0, secondary()).pb(6.0)),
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
        );
    if size == Size::Small {
        return body;
    }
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
    body = body.child(el().grow(1.0)).child(sparkline);
    body
}

// MARK: - Loose ends (small, medium)

fn loose_ends(s: &AppState, projects: &[&CoreProjectRecord], size: Size) -> El {
    let rows: Vec<_> = projects
        .iter()
        .filter_map(|project| {
            let repo = s.home.repository(project)?;
            let changed = repo.changes.as_ref().map_or(0, |stat| stat.files.max(0) as usize);
            let unpushed = repo.unpushed.unwrap_or(0);
            let worktrees = repo.worktrees.iter().filter(|row| !row.tree.is_main_worktree).count();
            Some((project.name.as_str(), changed, unpushed, worktrees))
        })
        .collect();
    if rows.is_empty() && !s.fixture && !projects.is_empty() {
        return skeleton(size);
    }
    let dirty: Vec<_> = rows.iter().filter(|row| row.1 > 0 || row.2 > 0).collect();
    if dirty.is_empty() {
        return all_clear(s, "Nothing loose");
    }
    let waiting = color(dark::status::WAITING);
    let totals = [
        (rows.iter().map(|row| row.1).sum::<usize>(), "uncommitted", waiting),
        (rows.iter().map(|row| row.2).sum(), "unpushed", accent()),
        (rows.iter().map(|row| row.3).sum(), "worktrees", secondary()),
    ];
    let figure_size = if size == Size::Small { 18.0 } else { 22.0 };
    let figure = |(value, name, ink): (usize, &str, rune::Color)| {
        col()
            .child(label(value.to_string(), figure_size, 700.0, ink))
            .child(label(name, 11.0, 400.0, tertiary()))
    };
    if size == Size::Small {
        return totals.into_iter().fold(col().w_full().gap(2.0), |stack, total| stack.child(figure(total)));
    }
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
        .child(totals.into_iter().fold(row().gap(spacing::LARGE), |line, total| line.child(figure(total))))
        .child(list)
}

// MARK: - Feed keys

fn churn_key(scope: &Scope, days: i64) -> String {
    format!("churn|{}|{days}", scope.id().unwrap_or("*"))
}

fn permissions_key(scope: &Scope, days: i64, agent: Option<AgentKind>) -> String {
    format!("permissions|{}|{days}|{}", scope.id().unwrap_or("*"), agent.map_or("*", AgentKind::case_name))
}

fn shots_key(scope: &Scope, agent: Option<AgentKind>) -> String {
    format!("shots|{}|{}", scope.id().unwrap_or("*"), agent.map_or("*", AgentKind::case_name))
}

fn feed<'a>(s: &'a AppState, key: &str) -> Option<&'a FeedData> {
    s.home.grid.feeds.get(key).and_then(|feed| feed.data.as_ref())
}

// MARK: - Hot files (medium, large)

fn hot_files(s: &AppState, entry: &Entry, scope: &Scope, size: Size) -> El {
    let files = match feed(s, &churn_key(scope, entry.window(Kind::HotFiles))) {
        Some(FeedData::Churn(files)) => files.as_slice(),
        _ if !s.fixture => return skeleton(size),
        _ => &[],
    };
    if files.is_empty() {
        return all_clear(s, "No changes in this window.");
    }
    let peak = files[0].1.max(1);
    let limit = if size == Size::Large { 12 } else { 5 };
    files.iter().take(limit).fold(col().w_full().gap(6.0), |list, (path, edits)| {
        let heat = *edits as f32 / peak as f32;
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
                    row().w(30.0).h(5.0).radius(2.5).fill(primary().alpha(0.07)).child(
                        el().w(30.0 * heat).h(5.0).radius(2.5).linear_gradient(
                            std::f32::consts::FRAC_PI_2,
                            [(0.0, theme::color(0xFFD60A)), (0.5, accent()), (1.0, color(dark::status::CRASHED))],
                        ),
                    ),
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

// MARK: - Top permissions (small, medium)

fn permission_glyph(tool: &str) -> &'static str {
    match tool.to_lowercase().as_str() {
        "bash" | "shell" | "exec" | "local_shell" => "terminal",
        "edit" | "write" | "multiedit" | "notebookedit" => "pencil",
        "webfetch" => "globe",
        _ => "app-window",
    }
}

fn permissions(s: &AppState, entry: &Entry, scope: &Scope, size: Size) -> El {
    let items = match feed(s, &permissions_key(scope, entry.window(Kind::Permissions), entry.agent())) {
        Some(FeedData::Permissions(items)) => items.as_slice(),
        _ if !s.fixture => return skeleton(size),
        _ => &[],
    };
    let mut ranked: Vec<&CorePermissionPatternCount> = items.iter().collect();
    ranked.sort_by_key(|item| std::cmp::Reverse(item.count));
    let Some(top) = ranked.first().copied() else {
        return all_clear(s, "Nothing asked");
    };
    if size == Size::Small {
        let total: i64 = ranked.iter().map(|item| item.count).sum();
        let share = top.count as f64 / total.max(1) as f64 * 100.0;
        return col()
            .w_full()
            .gap(4.0)
            .child(el().grow(1.0))
            .child(
                row()
                    .items_end()
                    .gap(3.0)
                    .child(label(top.count.to_string(), 30.0, 700.0, primary()))
                    .child(label("times", 12.0, 400.0, secondary()).pb(5.0)),
            )
            .child(
                row()
                    .center_y()
                    .gap(5.0)
                    .px(6.0)
                    .py(3.0)
                    .radius(5.0)
                    .fill(primary().alpha(0.07))
                    .child(icon(s, permission_glyph(&top.tool), 9.0).pixels_tint(tertiary()))
                    .child(rune::text(&top.pattern).font(mono(11.0, 600.0)).color(primary()).min_w(0.0).truncate_middle()),
            )
            .child(el().grow(1.0))
            .child(label(format!("{share:.0}% of {total} requests"), 11.0, 400.0, tertiary()));
    }
    let peak = top.count.max(1);
    ranked.into_iter().take(5).fold(col().w_full().gap(7.0), |list, item| {
        let is_top = item.pattern == top.pattern;
        let filled = item.count as f32 / peak as f32;
        list.child(
            row()
                .w_full()
                .h(16.0)
                .center_y()
                .gap(7.0)
                .child(row().w(12.0).justify_center().child(icon(s, permission_glyph(&item.tool), 9.0).pixels_tint(tertiary())))
                .child(rune::text(&item.pattern).font(mono(11.0, 600.0)).color(primary()).w(150.0).truncate_middle())
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .h(6.0)
                        .radius(3.0)
                        .fill(primary().alpha(0.06))
                        .child(el().grow(filled).h(6.0).radius(3.0).fill(if is_top { accent() } else { accent().alpha(0.45) }))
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

// MARK: - Agent screenshots (medium, large, wide)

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

fn screenshots(s: &AppState, entry: &Entry, scope: &Scope, size: Size) -> El {
    let shots = match feed(s, &shots_key(scope, entry.agent())) {
        Some(FeedData::Shots(shots)) => shots.as_slice(),
        _ if !s.fixture => return skeleton(size),
        _ => &[],
    };
    if shots.is_empty() {
        return all_clear(s, "No screenshots yet");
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
    let tiles = |range: std::ops::Range<usize>| {
        range.fold(row().w_full().grow(1.0).gap(spacing::SMALL), |line, index| line.child(tile(shots.get(index))))
    };
    match size {
        Size::Large => col().w_full().h_full().gap(spacing::SMALL).child(tiles(0..2)).child(tiles(2..4)),
        Size::Wide => tiles(0..4),
        _ => tiles(0..2),
    }
}

// MARK: - Data feeds

/// One feed per distinct (kind, project, window, agent) placed on Home or previewed in the
/// gallery, like Mac's per-instance tasks: Hot files off-thread with a 120 s cache, Top
/// permissions from `permissions.sqlite`, screenshots from transcripts off-thread every 60 s.
pub(super) fn poll_feeds(s: &mut AppState) -> bool {
    let mut changed = false;
    let mut received = Vec::new();
    for (key, feed) in &mut s.home.grid.feeds {
        if let Some(worker) = &feed.worker {
            match worker.try_recv() {
                Ok(raw) => {
                    feed.worker = None;
                    received.push((key.clone(), raw));
                }
                Err(mpsc::TryRecvError::Disconnected) => feed.worker = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
    }
    for (key, raw) in received {
        let data = match raw {
            RawFeed::Churn(files) => FeedData::Churn(files),
            RawFeed::Shots(raw) => FeedData::Shots(match &s.assets {
                Some(assets) => raw
                    .into_iter()
                    .map(|shot| Shot {
                        image: assets.cache.load(shot.bytes),
                        session_id: shot.session_id,
                        agent: shot.agent,
                        title: shot.title,
                        timestamp: shot.timestamp,
                    })
                    .collect(),
                None => Vec::new(),
            }),
        };
        if let Some(feed) = s.home.grid.feeds.get_mut(&key) {
            feed.data = Some(data);
            changed = true;
        }
    }
    if s.fixture || !s.ready || s.destination != Destination::Home {
        return changed;
    }
    let mut wanted: Vec<Entry> = s.home.grid.entries.clone();
    if let Some((kind, size)) = s.home.grid.gallery {
        wanted.push(Entry::new(kind, size));
    }
    let mut keep = HashSet::new();
    for entry in wanted {
        let Some(kind) = entry.kind() else { continue };
        let scope = scope(s, &entry);
        if matches!(scope, Scope::Removed) {
            continue;
        }
        let (key, freshness) = match kind {
            Kind::HotFiles => (churn_key(&scope, entry.window(kind)), 120),
            Kind::Permissions => (permissions_key(&scope, entry.window(kind), entry.agent()), 60),
            Kind::Screenshots => (shots_key(&scope, entry.agent()), 60),
            _ => continue,
        };
        keep.insert(key.clone());
        let due = s
            .home
            .grid
            .feeds
            .get(&key)
            .is_none_or(|feed| feed.worker.is_none() && feed.at.elapsed() >= Duration::from_secs(freshness));
        if !due {
            continue;
        }
        let sessions: Vec<CoreSessionRecord> = s
            .sessions
            .iter()
            .filter(|session| scope.includes(session.project_id.as_deref()))
            .cloned()
            .collect();
        let scoped = scope.id().is_some();
        let roots: Vec<_> = scoped_projects(s, &scope).into_iter().map(|project| project.root_path.clone()).collect();
        let mut feed = Feed {
            at: Instant::now(),
            data: s.home.grid.feeds.remove(&key).and_then(|feed| feed.data),
            worker: None,
        };
        match kind {
            Kind::Permissions => {
                // Same store and path as Mac; opening creates it when missing.
                let path = Path::new(&s.service.tmux.support_dir).join("permissions.sqlite");
                let since = now_unix_ms() - entry.window(kind) * DAY * 1000;
                let session_ids = scoped.then(|| sessions.iter().map(|session| session.id.clone()).collect());
                let agent = entry.agent().map(|agent| agent.case_name().to_owned());
                let items = CorePermissionLogStore::open_path(&path)
                    .and_then(|store| store.top_patterns(since, agent, session_ids, 10))
                    .unwrap_or_default();
                feed.data = Some(FeedData::Permissions(items));
                changed = true;
            }
            Kind::HotFiles => {
                // `git log --numstat` can take seconds on a large repo.
                let days = entry.window(kind);
                let (send, receive) = mpsc::channel();
                feed.worker = Some(receive);
                std::thread::spawn(move || {
                    let git = Git::new(None, HashMap::new());
                    let since = now_unix_ms() / 1000 - days * DAY;
                    let mut merged: HashMap<String, i64> = HashMap::new();
                    for root in roots {
                        for entry in git.file_churn(root, since).unwrap_or_default() {
                            *merged.entry(entry.path).or_default() += entry.lines;
                        }
                    }
                    let mut files: Vec<_> = merged.into_iter().collect();
                    files.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                    let _ = send.send(RawFeed::Churn(files));
                });
            }
            _ => {
                let agent = entry.agent();
                let sessions: Vec<_> =
                    sessions.into_iter().filter(|session| agent.is_none_or(|agent| session.agent == agent)).collect();
                let home = std::env::var("HOME").unwrap_or_default();
                let (send, receive) = mpsc::channel();
                feed.worker = Some(receive);
                std::thread::spawn(move || {
                    let _ = send.send(RawFeed::Shots(super::screenshots::recent(&sessions, &home, 4)));
                });
            }
        }
        s.home.grid.feeds.insert(key, feed);
    }
    s.home.grid.feeds.retain(|key, _| keep.contains(key));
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
        assert_eq!(Kind::Growth.span(Size::Large, 6), (4, 1));
    }

    #[test]
    fn resize_snaps_to_nearest_supported_size() {
        let geometry = Geometry::new(4.0 * 200.0 + 3.0 * GAP);
        assert_eq!(geometry.cell, 200.0);
        assert_eq!(geometry.nearest([416.0, 200.0], Kind::HotFiles), Size::Medium);
        assert_eq!(geometry.nearest([430.0, 400.0], Kind::HotFiles), Size::Large);
        // Streak supports only Small, whatever the drag.
        assert_eq!(geometry.nearest([900.0, 900.0], Kind::Streak), Size::Small);
        // At 4 columns Growth's Large and Wide are both 4×1; the first wins the tie, as on Mac.
        assert_eq!(geometry.nearest([900.0, 200.0], Kind::Growth), Size::Large);
        assert_eq!(Geometry::new(1240.0).nearest([1240.0, 190.0], Kind::Growth), Size::Wide);
    }

    #[test]
    fn move_target_swaps_once_then_waits() {
        let order = [("a", [0.0, 0.0, 100.0, 100.0]), ("b", [116.0, 0.0, 100.0, 100.0])];
        assert_eq!(move_target([150.0, 50.0], "a", &order, None), (Some(1), Some("b".into())));
        assert_eq!(move_target([150.0, 50.0], "a", &order, Some("b")), (None, Some("b".into())));
        assert_eq!(move_target([50.0, 300.0], "a", &order, None), (Some(2), None));
        assert_eq!(move_target([50.0, 300.0], "b", &order, None), (None, None));
    }

    #[test]
    fn entries_read_mac_json_and_legacy_ids() {
        let json = r#"[{"id":"x","kind":"hotFiles","size":"large","config":{"projectID":"p","timeWindowDays":30}},
                       {"id":"y","kind":"streak","size":"wide","config":{}},
                       {"id":"z","kind":"future","size":"medium"}]"#;
        let entries: Vec<Entry> = serde_json::from_str(json).unwrap();
        assert_eq!(entries[0].kind(), Some(Kind::HotFiles));
        assert_eq!(entries[0].size(), Size::Large);
        assert_eq!(entries[0].window(Kind::HotFiles), 30);
        assert_eq!(entries[0].config.project_id.as_deref(), Some("p"));
        // An unsupported size falls back to the default; an unknown kind is kept, inert.
        assert_eq!(entries[1].size(), Size::Small);
        assert_eq!(entries[2].kind(), None);
        assert_eq!(
            serde_json::to_string(&entries[1]).unwrap(),
            r#"{"id":"y","kind":"streak","size":"wide","config":{}}"#
        );

        let dir = std::env::temp_dir().join(format!("rune-widgets-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(LEGACY_FILE), "hot-files\nnope\nstreak").unwrap();
        let mut grid = Grid::default();
        grid.load(&dir);
        let kinds: Vec<_> = grid.entries.iter().map(|entry| (entry.kind(), entry.size())).collect();
        assert_eq!(kinds, [(Some(Kind::HotFiles), Size::Medium), (Some(Kind::Streak), Size::Small)]);
        std::fs::remove_dir_all(dir).unwrap();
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
