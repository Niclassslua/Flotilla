//! Mac `OnboardingSheet`: the first-run welcome (beta). A miniature Flotilla window stays in
//! the middle of the sheet and changes with every page — it plays use cases, fills with the
//! agents you pick, and finally boots your fleet. Ported view for view, with the Mac's numbers.

use super::*;
use flotilla_core::{
    domain::AgentKind,
    onboarding as rules,
    settings::CoreNotificationDelivery,
};
use rune::{Color, FileDialogOptions, TextStyle, Tx};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

mod tour;
use tour::Scene;

const WIDTH: f32 = 760.0;
const HEIGHT: f32 = 730.0;
const STAGE: (f32, f32) = (640.0, 300.0);
const PAGES: usize = 4;
const CHAPTER_SECONDS: f32 = 5.0;
const TICK_SECONDS: f32 = 1.4;
const LAUNCH_SECONDS: f32 = 1.6;

/// The Mac `FlotillaColors` the sheet uses, in both appearances. Rune's own tokens differ
/// slightly (light surfaces, the tertiary ink), and the sheet is matched to the Mac.
pub(super) mod pal {
    use rune::Color;

    fn pick(dark: u32, light: u32) -> Color {
        flotilla_rune_mvp::theme::color(if super::super::settings::is_light() { light } else { dark })
    }

    fn ink(dark: f32, light: f32) -> Color {
        let light_mode = super::super::settings::is_light();
        primary().alpha(if light_mode { light } else { dark })
    }

    pub fn canvas() -> Color { pick(0x0a0a0c, 0xfafafc) }
    pub fn sidebar() -> Color { pick(0x121216, 0xf2f2f7) }
    pub fn surface() -> Color { pick(0x16161a, 0xffffff) }
    pub fn elevated() -> Color { pick(0x1e1e23, 0xf5f5fa) }
    pub fn terminal() -> Color { pick(0x0a0a0c, 0x1c1c1e) }
    pub fn separator() -> Color { pick(0x32323a, 0xc8c8cd) }
    pub fn separator_strong() -> Color { pick(0x464650, 0xaaaab4) }
    pub fn primary() -> Color { pick(0xffffff, 0x000000) }
    pub fn secondary() -> Color { ink(0.72, 0.68) }
    pub fn tertiary() -> Color { ink(0.44, 0.40) }
    /// `textTertiary.opacity(k)`.
    pub fn tertiary_at(k: f32) -> Color { ink(0.44 * k, 0.40 * k) }
    pub fn primary_at(k: f32) -> Color { primary().alpha(k) }
    pub fn accent() -> Color { super::color(super::dark::accent::OCEAN) }
    pub fn working() -> Color { pick(0x30c7a3, 0x249e80) }
    pub fn waiting() -> Color { pick(0xff9400, 0xd97300) }
    pub fn ready() -> Color { pick(0x42b8eb, 0x0080cc) }
    pub fn finished() -> Color { pick(0x007aff, 0x0061d9) }
    pub fn danger() -> Color { pick(0xff453b, 0xd92e24) }
    pub fn diff_added() -> Color {
        let light = super::super::settings::is_light();
        pick(0x33bf59, 0x269940).alpha(if light { 0.1 } else { 0.12 })
    }
    pub fn diff_removed() -> Color {
        let light = super::super::settings::is_light();
        pick(0xff4d4d, 0xd93333).alpha(if light { 0.1 } else { 0.12 })
    }
    // System colours (`Color.orange` and friends).
    pub fn orange() -> Color { pick(0xff9f0a, 0xff9500) }
    pub fn green() -> Color { pick(0x30d158, 0x34c759) }
    pub fn purple() -> Color { pick(0xbf5af2, 0xaf52de) }
    pub fn indigo() -> Color { pick(0x5e5ce6, 0x5856d6) }
    pub fn red() -> Color { pick(0xff453a, 0xff3b30) }
    pub fn blue() -> Color { pick(0x0a84ff, 0x007aff) }
    pub fn gray() -> Color { pick(0x8e8e93, 0x8e8e93) }
}

pub(super) fn font(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).family(theme::BODY.family)
}

pub(super) fn mono(size: f32) -> TextStyle {
    TextStyle::new(size, 400.0).family(theme::MONO_CAPTION.family)
}

pub(super) fn label(value: impl Into<String>, size: f32, weight: f32, ink: Color) -> El {
    rune::text(value).font(font(size, weight)).color(ink)
}

/// SwiftUI's `color.gradient`: a touch lighter at the top.
pub(super) fn gradient_fill(node: El, tint: Color) -> El {
    let lift = |c: f32| c + (1.0 - c) * 0.16;
    node.fill(tint).gradient(
        Color { r: lift(tint.r), g: lift(tint.g), b: lift(tint.b), a: tint.a },
        tint,
    )
}

/// An SF Symbol stand-in from the Lucide set, tinted.
pub(super) fn glyph(s: &AppState, name: &str, size: f32, ink: Color) -> El {
    icon(s, name, size).pixels_tint(ink)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonSize {
    Small,
    Regular,
    Large,
}

/// AppKit push buttons: bordered, or `.borderedProminent` in the accent.
fn push_button(key: impl Into<String>, title: &str, size: ButtonSize, prominent: bool) -> El {
    let (height, px, text_size, radius) = match size {
        ButtonSize::Small => (19.0, 8.0, 11.0, 5.0),
        ButtonSize::Regular => (22.0, 10.0, 13.0, 6.0),
        ButtonSize::Large => (28.0, 14.0, 13.0, 7.0),
    };
    let light = settings::is_light();
    let fill = if prominent {
        pal::accent()
    } else if light {
        Color::WHITE
    } else {
        Color::WHITE.alpha(0.1)
    };
    let mut button = row()
        .key(key)
        .label(title)
        .role("button")
        .focusable(true)
        .h(height)
        .px(px)
        .center()
        .radius(radius)
        .fill(fill)
        .focus_border(pal::accent())
        .child(label(title, text_size, 400.0, if prominent { Color::WHITE } else { pal::primary() }));
    if light && !prominent {
        button = button
            .border(0.5, Color::BLACK.alpha(0.12))
            .shadow(0.5, 1.0, Color::BLACK.alpha(0.12));
    }
    button
}

/// A tool from `ui::tools::TOOLS`, in the Mac's column order.
const TOOL_ORDER: [&str; 3] = ["git", "tmux", "gh"];

struct ToolInfo {
    capability: &'static str,
    detail: &'static str,
    consequence: &'static str,
    symbol: &'static str,
    tint: fn() -> Color,
}

fn tool_info(tool: &str) -> ToolInfo {
    match tool {
        "git" => ToolInfo {
            capability: "Worktrees",
            detail: "Gives every agent its own checkout of your repo.",
            consequence: "worktrees",
            symbol: "git-branch",
            tint: pal::orange,
        },
        "tmux" => ToolInfo {
            capability: "Persistent Sessions",
            detail: "Agents keep running when you quit or update Flotilla.",
            consequence: "sessions that survive quitting",
            symbol: "square-terminal",
            tint: pal::green,
        },
        _ => ToolInfo {
            capability: "Pull Requests & CI",
            detail: "Shows CI checks and sends failures back to the agent.",
            consequence: "pull requests and CI checks",
            symbol: "badge-check",
            tint: pal::purple,
        },
    }
}

fn tagline(agent: AgentKind) -> &'static str {
    match agent {
        AgentKind::ClaudeCode => "Anthropic's coding agent",
        AgentKind::CodexCli => "OpenAI's coding agent",
        AgentKind::OpenCode => "Open source, bring any model",
        AgentKind::Antigravity => "Google's coding agent",
        AgentKind::CursorAgent => "Cursor's agent, in the terminal",
        AgentKind::Pi => "Open source, extensible, any provider",
    }
}

fn install_guide(agent: AgentKind) -> &'static str {
    match agent {
        AgentKind::ClaudeCode => "https://docs.anthropic.com/en/docs/claude-code/setup",
        AgentKind::CodexCli => "https://github.com/openai/codex",
        AgentKind::OpenCode => "https://opencode.ai/docs",
        AgentKind::Antigravity => "https://antigravity.google",
        AgentKind::CursorAgent => "https://cursor.com/cli",
        AgentKind::Pi => "https://pi.dev",
    }
}

/// A use case the tour acts out on the stage.
struct Chapter {
    scene: Scene,
    symbol: &'static str,
    tint: fn() -> Color,
    label: &'static str,
    title: &'static str,
    summary: &'static str,
}

const CHAPTERS: [Chapter; 5] = [
    Chapter {
        scene: Scene::Parallel,
        symbol: "layers",
        tint: pal::finished,
        label: "Parallel",
        title: "Ship in parallel",
        summary: "Three agents, three branches, one repo. Every session works in its own git worktree, so nobody steps on anybody.",
    },
    Chapter {
        scene: Scene::Signals,
        symbol: "bell-ring",
        tint: pal::waiting,
        label: "Signals",
        title: "Stop babysitting terminals",
        summary: "Go do something else. The moment an agent needs you, its tile lights up and a notification taps you on the shoulder.",
    },
    Chapter {
        scene: Scene::Handoff,
        symbol: "arrow-left-right",
        tint: pal::purple,
        label: "Handoff",
        title: "Never stall on a rate limit",
        summary: "Hand the live session to another agent. The whole conversation comes along — not a summary.",
    },
    Chapter {
        scene: Scene::Review,
        symbol: "badge-check",
        tint: pal::working,
        label: "Review",
        title: "Review like a tech lead",
        summary: "Read the diff, comment on a line, and send the review straight back to the agent that wrote it.",
    },
    Chapter {
        scene: Scene::Phone,
        symbol: "smartphone",
        tint: pal::green,
        label: "iPhone",
        title: "Approve from anywhere",
        summary: "Permission requests land on your iPhone. Tap Allow from the couch — end-to-end encrypted, no account.",
    },
];

/// One showing of the sheet: the page, the tour clock and the draft choices.
pub(crate) struct Sheet {
    page: usize,
    chapter: usize,
    chapter_started: Instant,
    /// Clicking a chapter hands control to the user for good.
    auto_play: bool,
    opened: Instant,
    launching: Option<Instant>,
    /// Captures freeze the tour on one frame (`FLOTILLA_RUNE_ONBOARDING_STATE`).
    pinned_tick: Option<u64>,
    detected: Vec<AgentKind>,
    missing: Vec<&'static str>,
    enabled: Vec<AgentKind>,
    notifications: bool,
    notifications_changed: bool,
    can_notify: bool,
    project: Option<PathBuf>,
    /// Shown when no folder dialog can open (no portal): the path is typed instead.
    path_edit: Option<TextEdit>,
    copied: Vec<&'static str>,
    hovered: Option<AgentKind>,
}

/// After Launch: the project import and the launcher still to come.
struct Launch {
    project: Option<PathBuf>,
    import_sent: bool,
}

#[derive(Default)]
pub(crate) struct Onboarding {
    pub(crate) sheet: Option<Sheet>,
    launch: Option<Launch>,
    checked: bool,
}

impl Onboarding {
    pub(crate) fn is_open(&self) -> bool {
        self.sheet.is_some()
    }
}

/// `p<page>c<chapter>t<tick>[l]`, e.g. `p0c2t2` or `p3l` (launching).
fn parse_pin(pin: &str) -> (usize, usize, u64, bool) {
    let mut out = (0, 0, 2, false);
    let mut chars = pin.chars().peekable();
    while let Some(c) = chars.next() {
        let mut digits = String::new();
        while let Some(d) = chars.peek().filter(|d| d.is_ascii_digit()) {
            digits.push(*d);
            chars.next();
        }
        let n = digits.parse().unwrap_or(0);
        match c {
            'p' => out.0 = (n as usize).min(PAGES - 1),
            'c' => out.1 = (n as usize).min(CHAPTERS.len() - 1),
            't' => out.2 = n,
            'l' => out.3 = true,
            _ => {}
        }
    }
    out
}

fn notify_send_available() -> bool {
    cfg!(target_os = "macos")
        || flotilla_core::runtime::path::locate_executable_in(
            "notify-send",
            &std::env::var("PATH").unwrap_or_default(),
            &std::env::var("HOME").unwrap_or_default(),
            &[],
        )
        .is_some()
}

fn open(s: &mut AppState, pin: Option<&str>) {
    let values = &s.settings.values;
    let detected: Vec<_> = AgentKind::ALL.into_iter().filter(|agent| s.agents.contains(agent)).collect();
    let enabled = if values.session_defaults.enabled_agent_raw_values.is_some() {
        rules::enabled_agents(&values.session_defaults)
    } else if detected.is_empty() {
        vec![AgentKind::ClaudeCode]
    } else {
        detected.clone()
    };
    let missing = TOOL_ORDER
        .into_iter()
        .filter(|tool| s.tools.found.iter().any(|(name, location)| name == tool && location.is_none()))
        .collect();
    let can_notify = notify_send_available();
    let (page, chapter, tick, launching) = pin.map(parse_pin).unwrap_or((0, 0, 0, false));
    s.onboarding.sheet = Some(Sheet {
        page,
        chapter,
        chapter_started: Instant::now(),
        auto_play: pin.is_none(),
        opened: Instant::now(),
        launching: launching.then(Instant::now),
        pinned_tick: pin.map(|_| tick),
        detected,
        missing,
        enabled,
        notifications: values.notifications.delivery != CoreNotificationDelivery::Never && can_notify,
        notifications_changed: false,
        can_notify,
        project: None,
        path_edit: None,
        copied: Vec::new(),
        hovered: None,
    });
}

/// After the first fleet snapshot: existing users are marked done, a first run shows the sheet.
pub(crate) fn present_if_needed(s: &mut AppState) {
    if std::mem::replace(&mut s.onboarding.checked, true) {
        return;
    }
    let pin = std::env::var("FLOTILLA_RUNE_ONBOARDING_STATE").ok();
    let forced = std::env::var("FLOTILLA_RUNE_SHOW_ONBOARDING").as_deref() == Ok("1") || pin.is_some();
    if s.fixture {
        if forced {
            open(s, pin.as_deref());
        }
        return;
    }
    let has_workspace = !s.projects.is_empty() || !s.sessions.is_empty();
    let mut next = s.settings.values.clone();
    rules::mark_existing_user(&mut next, has_workspace);
    if next.onboarding_version != s.settings.values.onboarding_version {
        settings::save(s, |values| values.onboarding_version = rules::CURRENT_VERSION);
    }
    // The headless suite runs on its own tmux socket and never wants the sheet unless asked.
    let testing = std::env::var_os("FLOTILLA_RUNE_TMUX_SOCKET").is_some();
    if rules::should_present(&next, testing, forced) {
        open(s, pin.as_deref());
    }
}

/// Help ▸ Welcome to Flotilla on the Mac; the palette and Settings here.
pub(crate) fn reopen(s: &mut AppState, tx: &mut Tx) {
    s.dismiss_overlay(tx);
    open(s, None);
    tx.focus("onboarding-primary", true);
}

/// Skip, Esc or closing: onboarding counts as done, nothing else changes.
pub(crate) fn skip(s: &mut AppState) {
    if s.onboarding.sheet.as_ref().is_some_and(|sheet| sheet.launching.is_none()) {
        s.onboarding.sheet = None;
        settings::save(s, |values| values.onboarding_version = rules::CURRENT_VERSION);
    }
}

fn finish_launch(s: &mut AppState) {
    let Some(sheet) = s.onboarding.sheet.take() else {
        return;
    };
    settings::save(s, |values| {
        values.onboarding_version = rules::CURRENT_VERSION;
        rules::set_enabled_agents(&mut values.session_defaults, &sheet.enabled);
        if sheet.notifications_changed {
            if !sheet.notifications {
                values.notifications.delivery = CoreNotificationDelivery::Never;
            } else if values.notifications.delivery == CoreNotificationDelivery::Never {
                values.notifications.delivery = CoreNotificationDelivery::Always;
            }
        }
    });
    s.onboarding.launch = Some(Launch { project: sheet.project, import_sent: false });
}

fn same_path(a: &str, b: &std::path::Path) -> bool {
    let canonical = |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    canonical(std::path::Path::new(a)) == canonical(b)
}

/// Drives the tour clock, the launch delay and the import-then-launcher step.
pub(crate) fn poll(s: &mut AppState, tx: &mut Tx) -> bool {
    let mut changed = false;
    if let Some(sheet) = &mut s.onboarding.sheet {
        if sheet.pinned_tick.is_none() {
            if sheet.page == 0 && sheet.auto_play && sheet.chapter_started.elapsed().as_secs_f32() >= CHAPTER_SECONDS {
                sheet.chapter = (sheet.chapter + 1) % CHAPTERS.len();
                sheet.chapter_started = Instant::now();
            }
            if sheet.launching.is_some_and(|since| since.elapsed().as_secs_f32() >= LAUNCH_SECONDS) {
                finish_launch(s);
                return true;
            }
            // The progress line fills smoothly; everything else steps on the 1.4 s tick.
            tx.wake_after(Duration::from_millis(33));
            changed = true;
        }
    }
    let busy = s.busy;
    if let Some(launch) = &mut s.onboarding.launch {
        if busy {
            return changed;
        }
        if let (Some(path), false) = (&launch.project, launch.import_sent) {
            launch.import_sent = true;
            let path = path.to_string_lossy().into_owned();
            s.request(Request::ImportProject { path });
            return true;
        }
        let project = launch.project.clone();
        s.onboarding.launch = None;
        if let Some(id) = project.and_then(|path| {
            s.projects.iter().find(|row| same_path(&row.root_path, &path)).map(|row| row.id.clone())
        }) {
            s.navigate(Destination::Project(id));
        }
        s.open_create_with_goal("", tx);
        changed = true;
    }
    changed
}

pub(crate) fn key(s: &mut AppState, event: &rune::KeyEvent, tx: &mut Tx) -> bool {
    match event.key {
        rune::Key::Escape => skip(s),
        rune::Key::Enter if tx.focused() != Some("onboarding-project-path") => primary_action(s),
        _ => return false,
    }
    true
}

fn go(s: &mut AppState, page: usize) {
    if let Some(sheet) = &mut s.onboarding.sheet {
        if page < PAGES && sheet.launching.is_none() {
            sheet.page = page;
            sheet.chapter_started = Instant::now();
        }
    }
}

fn primary_action(s: &mut AppState) {
    let Some(sheet) = &mut s.onboarding.sheet else {
        return;
    };
    if sheet.launching.is_some() {
        return;
    }
    if sheet.page + 1 < PAGES {
        let next = sheet.page + 1;
        go(s, next);
    } else if sheet.pinned_tick.is_some() {
        finish_launch(s);
    } else {
        // ponytail: Reduce Motion still waits the 1.6 s (the Mac launches at once); poll has no Cx.
        sheet.launching = Some(Instant::now());
    }
}

/// Keeps at least one agent on — a fleet with no crew can't launch anything.
fn toggle(enabled: &mut Vec<AgentKind>, agent: AgentKind) {
    if let Some(index) = enabled.iter().position(|a| *a == agent) {
        if enabled.len() > 1 {
            enabled.remove(index);
        }
    } else {
        enabled.push(agent);
        enabled.sort_by_key(|a| AgentKind::ALL.iter().position(|b| b == a));
    }
}

/// `missing.map(\.missingConsequence).formatted(.list(type: .and))`.
fn and_list(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first, second] => format!("{first} and {second}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}

fn subtitle(page: usize, missing: &[&str]) -> String {
    match page {
        0 => "Run a fleet of coding agents side by side — and stay on top of every one.".into(),
        1 => "Flotilla drives the coding agents you already use. Choose the ones you want in your fleet.".into(),
        2 if missing.contains(&"git") => {
            "Flotilla runs on a few command-line tools. git is required — install it, then come back.".into()
        }
        2 if missing.is_empty() => {
            "Flotilla runs your agents on proven command-line tools. All systems go.".into()
        }
        2 => {
            let lost: Vec<_> = missing.iter().map(|tool| tool_info(tool).consequence).collect();
            format!(
                "Flotilla runs your agents on proven command-line tools. It works without the missing ones — you'll just miss {}.",
                and_list(&lost)
            )
        }
        _ => "Your fleet is assembled. A few last touches — all optional.".into(),
    }
}

pub(super) fn view(s: &AppState, reduced_motion: bool) -> El {
    let Some(sheet) = &s.onboarding.sheet else {
        return el();
    };
    let tick = sheet.pinned_tick.unwrap_or_else(|| {
        if reduced_motion {
            2
        } else {
            (sheet.opened.elapsed().as_secs_f32() / TICK_SECONDS) as u64
        }
    });
    let title = ["Welcome to Flotilla", "Pick Your Agents", "Under the Hood", "Ready for Launch"][sheet.page];
    let header = col()
        .key(format!("onboarding-header-{}", sheet.page))
        .w_full()
        .h(120.0)
        .justify_end()
        .items_center()
        .child(
            col()
                .max_w(560.0)
                .items_center()
                .gap(spacing::SMALL)
                .child(label(title, 26.0, 700.0, pal::primary()).role("heading"))
                .child(
                    label(subtitle(sheet.page, &sheet.missing), 14.0, 400.0, pal::secondary())
                        .wrap()
                        .align(rune::Align::Center),
                ),
        );
    let mut body = col().w(WIDTH).h(HEIGHT).items_center().child(header);
    if sheet.page == 2 {
        body = body.child(
            col().w(STAGE.0).grow(1.0).min_h(0.0).justify_center().child(engine_room(s, sheet)),
        );
    } else {
        let scene = match sheet.page {
            0 => CHAPTERS[sheet.chapter].scene,
            1 => Scene::Crew,
            _ => Scene::Launch,
        };
        let project = (sheet.page == 3)
            .then(|| sheet.project.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()))
            .flatten();
        let stage = tour::stage(s, scene, &sheet.enabled, project.as_deref(), sheet.launching.is_some(), tick)
            .key("onboarding-stage")
            .label(tour::description(scene, &sheet.enabled))
            .w(STAGE.0)
            .h(STAGE.1)
            .mt(spacing::X_LARGE);
        let controls = match sheet.page {
            0 => chapter_controls(s, sheet, reduced_motion),
            1 => crew_controls(s, sheet),
            _ => setup_options(s, sheet),
        };
        body = body
            .child(stage)
            .child(controls.mt(spacing::X_LARGE))
            .child(el().grow(1.0));
    }
    body = body.child(nav_bar(sheet));

    let glow_tint = match sheet.page {
        0 => (CHAPTERS[sheet.chapter].tint)(),
        1 => pal::indigo(),
        2 if sheet.missing.is_empty() => pal::green(),
        2 => pal::orange(),
        _ if sheet.launching.is_some() => pal::working(),
        _ => pal::accent(),
    };
    let mut sheet_el = el()
        .key("onboarding-sheet")
        .label("Welcome to Flotilla")
        .role("dialog")
        .w(WIDTH)
        .h(HEIGHT)
        .clip_rounded(radii::LARGE)
        .fill(color(dark::surfaces::PANEL))
        .border(borders::THIN, color(dark::stroke::SUBTLE))
        .child(ambient_glow(glow_tint))
        .child(body.absolute(0.0, 0.0))
        .child(beta_badge().absolute(spacing::LARGE, spacing::LARGE));
    if sheet.page < PAGES - 1 {
        sheet_el = sheet_el.child(
            row()
                .key("onboarding-skip")
                .label("Skip")
                .role("button")
                .focusable(true)
                .pin(None, Some(spacing::LARGE), Some(spacing::LARGE), None)
                .on_press(skip)
                .child(label("Skip", 13.0, 400.0, pal::secondary())),
        );
    }
    sheet_el
}

/// A soft wash of colour behind the stage that follows the story: a 520×420 circle blurred
/// 120 pt at 0.32. Rune caps blur well below that, so the falloff is drawn as a radial ramp.
fn ambient_glow(tint: Color) -> El {
    let a = 0.32;
    let stops: Vec<(f32, Color)> = [(0.0, 1.0), (0.3, 0.94), (0.5, 0.76), (0.65, 0.52), (0.8, 0.26), (0.9, 0.1), (1.0, 0.0)]
        .into_iter()
        .map(|(at, k)| (at, tint.alpha(a * k)))
        .collect();
    el().key("onboarding-glow")
        .absolute(0.0, 0.0)
        .w(WIDTH)
        .h(HEIGHT)
        .radial_gradient([0.5, (HEIGHT / 2.0 - 40.0) / HEIGHT], [360.0, 310.0], stops)
}

/// The onboarding is new and still changing — said up front, on every page.
fn beta_badge() -> El {
    let accent = pal::accent();
    row()
        .key("onboarding-beta")
        .label("Beta: this onboarding may change")
        .help("This onboarding is in beta and may change.")
        .px(8.0)
        .py(3.0)
        .radius(999.0)
        .fill(accent.alpha(0.15))
        .border(1.0, accent.alpha(0.4))
        .child(label("Beta", 12.0, 600.0, accent))
}

fn chapter_controls(s: &AppState, sheet: &Sheet, reduced_motion: bool) -> El {
    let current = &CHAPTERS[sheet.chapter];
    let progress = (sheet.auto_play && !reduced_motion && sheet.pinned_tick.is_none())
        .then(|| (sheet.chapter_started.elapsed().as_secs_f32() / CHAPTER_SECONDS).min(1.0));
    let mut chips = row().gap(6.0);
    for (index, chapter) in CHAPTERS.iter().enumerate() {
        let selected = index == sheet.chapter;
        let tint = (chapter.tint)();
        let mut chip = row()
            .key(format!("onboarding-chapter-{index}"))
            .label(chapter.title)
            .role("button")
            .checked(selected)
            .focusable(true)
            .center_y()
            .gap(6.0)
            .px(12.0)
            .py(7.0)
            .radius(999.0)
            .child(glyph(s, chapter.symbol, 13.0, if selected { tint } else { pal::tertiary() }))
            .child(label(chapter.label, 13.0, 500.0, if selected { pal::primary() } else { pal::secondary() }))
            .on_press(move |s: &mut AppState| {
                if let Some(sheet) = &mut s.onboarding.sheet {
                    sheet.auto_play = false;
                    sheet.chapter = index;
                    sheet.chapter_started = Instant::now();
                }
            });
        chip = if selected {
            chip.fill(pal::elevated())
        } else {
            chip.hover_fill(pal::elevated().alpha(0.5))
        };
        if let (true, Some(progress)) = (selected, progress) {
            chip = chip.child(
                el().pin(Some(12.0), None, Some(12.0), Some(3.0))
                    .h(2.0)
                    .child(el().w_frac(progress).h(2.0).radius(1.0).fill(tint)),
            );
        }
        chips = chips.child(chip);
    }
    col()
        .items_center()
        .gap(spacing::LARGE)
        .child(
            col()
                .key(format!("onboarding-chapter-copy-{}", sheet.chapter))
                .items_center()
                .gap(4.0)
                .child(label(current.title, 20.0, 700.0, pal::primary()))
                .child(
                    col().w(540.0).h(36.0).items_center().child(
                        label(current.summary, 14.0, 400.0, pal::secondary())
                            .wrap()
                            .max_lines(2)
                            .align(rune::Align::Center),
                    ),
                ),
        )
        .child(chips)
}

/// Agents that aren't installed can still be picked; they link to their install guide.
fn medallion(s: &AppState, sheet: &Sheet, agent: AgentKind) -> El {
    let selected = sheet.enabled.contains(&agent);
    let detected = sheet.detected.contains(&agent);
    let accent = pal::accent();
    // `.saturation(0.15)`: Rune has no colour filter, so a grey copy of the logo sits on top.
    let logo_el = if selected {
        logo(s, agent, 34.0)
    } else {
        el().size(34.0, 34.0)
            .child(logo(s, agent, 34.0).absolute(0.0, 0.0))
            .child(logo(s, agent, 34.0).pixels_tint(pal::gray()).opacity(0.85).absolute(0.0, 0.0))
    };
    let mut circle = el()
        .key(format!("onboarding-agent-{}", agent.case_name()))
        .label(agent.display_name())
        .role("checkbox")
        .checked(selected)
        .focusable(true)
        .size(76.0, 76.0)
        .radius(38.0)
        .center()
        .fill(pal::surface())
        .border(if selected { 2.5 } else { 1.0 }, if selected { accent } else { pal::separator() })
        .opacity(if selected { 1.0 } else { 0.65 })
        .scale(if sheet.hovered == Some(agent) { 1.05 } else { 1.0 })
        .child(logo_el)
        .on_hover_change(move |s: &mut AppState, inside, _| {
            if let Some(sheet) = &mut s.onboarding.sheet {
                if inside {
                    sheet.hovered = Some(agent);
                } else if sheet.hovered == Some(agent) {
                    sheet.hovered = None;
                }
            }
        })
        .on_press(move |s: &mut AppState| {
            if let Some(sheet) = &mut s.onboarding.sheet {
                toggle(&mut sheet.enabled, agent);
            }
        });
    if selected {
        circle = circle.shadow(0.0, 24.0, accent.alpha(0.35)).child(
            el().absolute(76.0 - 20.0 + 2.0, -2.0)
                .size(20.0, 20.0)
                .radius(10.0)
                .center()
                .fill(pal::canvas())
                .child(el().size(18.0, 18.0).radius(9.0).center().fill(accent).child(glyph(s, "check", 11.0, Color::WHITE))),
        );
    }
    let status = if detected {
        label("Installed", 12.0, 400.0, pal::tertiary())
    } else {
        let url = install_guide(agent);
        row()
            .key(format!("onboarding-get-{}", agent.case_name()))
            .role("link")
            .label(format!("Get {}", agent.display_name()))
            .on_press_tx(move |_: &mut AppState, tx: &mut Tx| {
                let _ = tx.open_url(url);
            })
            .child(label("Get It ↗", 12.0, 400.0, color(dark::text::INTERACTIVE)))
    };
    col()
        .w(112.0)
        .items_center()
        .gap(spacing::SMALL)
        .child(circle)
        .child(label(agent.display_name(), 13.0, 600.0, if selected { pal::primary() } else { pal::secondary() }).single_line())
        .child(status)
}

fn crew_controls(s: &AppState, sheet: &Sheet) -> El {
    let mut medallions = row().gap(spacing::MEDIUM);
    for agent in AgentKind::ALL {
        medallions = medallions.child(medallion(s, sheet, agent));
    }
    col()
        .items_center()
        .gap(spacing::MEDIUM)
        .child(medallions)
        .child(label("Change your fleet anytime in Settings ▸ Agents.", 12.0, 400.0, pal::tertiary()))
}

/// The command-line tools that power Flotilla, as three equal columns.
fn engine_room(s: &AppState, sheet: &Sheet) -> El {
    let os_release = std::fs::read_to_string("/etc/os-release").ok();
    let os_release = if cfg!(target_os = "linux") { os_release.as_deref() } else { None };
    let mut columns = row().w_full().gap(spacing::LARGE);
    for tool in TOOL_ORDER {
        let info = tool_info(tool);
        let installed = !sheet.missing.contains(&tool);
        let tint = if installed { (info.tint)() } else { pal::tertiary() };
        let status = if installed {
            row()
                .gap(5.0)
                .center_y()
                .child(glyph(s, "circle-check", 13.0, pal::working()))
                .child(label("Installed", 13.0, 500.0, pal::working()))
        } else {
            let command = rules::install_command(tool, os_release);
            let copied = sheet.copied.contains(&tool);
            col()
                .items_center()
                .gap(spacing::SMALL)
                .child(rune::text(command.clone()).font(mono(12.0)).color(pal::secondary()).selectable(true))
                .child(
                    push_button(format!("onboarding-copy-{tool}"), if copied { "Copied" } else { "Copy Command" }, ButtonSize::Small, false)
                        .label(format!("Copy {command}"))
                        .on_press_tx(move |s: &mut AppState, tx: &mut Tx| {
                            tx.copy(command.clone());
                            if let Some(sheet) = &mut s.onboarding.sheet {
                                if !sheet.copied.contains(&tool) {
                                    sheet.copied.push(tool);
                                }
                            }
                        }),
                )
        };
        columns = columns.child(
            col()
                .key(format!("onboarding-tool-{tool}"))
                .label(format!(
                    "{}, powered by {tool}, {}",
                    info.capability,
                    if installed { "installed" } else { "not installed" }
                ))
                .w(0.0)
                .grow(1.0)
                .px(spacing::SMALL)
                .items_center()
                .gap(spacing::MEDIUM)
                .child(el().size(72.0, 72.0).radius(36.0).center().fill(tint.alpha(0.15)).child(glyph(s, info.symbol, 30.0, tint)))
                .child(
                    col()
                        .items_center()
                        .gap(4.0)
                        .child(label(info.capability, 17.0, 600.0, pal::primary()))
                        .child(label(format!("Powered by {tool}"), 12.0, 400.0, pal::tertiary())),
                )
                .child(
                    col().w_full().h(34.0).items_center().child(
                        label(info.detail, 13.0, 400.0, pal::secondary()).wrap().max_lines(2).align(rune::Align::Center),
                    ),
                )
                .child(col().h(56.0).mt(spacing::X_SMALL).items_center().child(status)),
        );
    }
    columns
}

/// The System Settings-style glyph tile: a white symbol on a coloured square.
fn symbol_tile(s: &AppState, symbol: &str, tint: Color, size: f32) -> El {
    gradient_fill(el().size(size, size).radius(size * 0.24).center(), tint)
        .child(glyph(s, symbol, size * 0.5, Color::WHITE))
}

fn option_row(s: &AppState, symbol: &str, tint: Color, title: &str, detail: String, accessory: El) -> El {
    row()
        .w_full()
        .center_y()
        .gap(spacing::MEDIUM)
        .px(spacing::MEDIUM)
        .py(10.0)
        .child(symbol_tile(s, symbol, tint, 32.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(label(title, 14.0, 500.0, pal::primary()))
                .child(label(detail, 12.0, 400.0, pal::secondary()).truncate_middle()),
        )
        .child(accessory)
}

pub(super) fn tilde(path: &std::path::Path) -> String {
    let text = path.to_string_lossy().into_owned();
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && text.starts_with(&home) => format!("~{}", &text[home.len()..]),
        _ => text,
    }
}

fn choose_project(s: &mut AppState, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Choose a git repository for your first session.".into(),
        ..Default::default()
    };
    tx.open_folder(options, |s: &mut AppState, result, _tx| {
        let Some(sheet) = &mut s.onboarding.sheet else {
            return;
        };
        match result {
            Ok(Some(path)) => sheet.project = Some(path),
            Ok(None) => {}
            // No portal or dialog on this desktop: type the path instead.
            Err(_) => sheet.path_edit = Some(TextEdit::new("")),
        }
    });
    let _ = s;
}

/// Notifications, first project, and iPhone pairing as a grouped settings list.
fn setup_options(s: &AppState, sheet: &Sheet) -> El {
    let launching = sheet.launching.is_some();
    let divider = || el().w_full().h(1.0).pl(56.0).child(el().w_full().h(1.0).fill(pal::separator()));
    let notifications = super::settings::switch("onboarding-notifications", "Notifications", sheet.notifications, launching)
        .on_press(|s: &mut AppState| {
            if let Some(sheet) = &mut s.onboarding.sheet {
                sheet.notifications_changed = true;
                sheet.notifications = !sheet.notifications && sheet.can_notify;
            }
        });
    let project_accessory = if let Some(edit) = &sheet.path_edit {
        row()
            .gap(spacing::X_SMALL)
            .child(
                text_input(edit, font(12.0, 400.0))
                    .key("onboarding-project-path")
                    .label("Project path")
                    .single_line()
                    .w(220.0)
                    .h(22.0)
                    .px(6.0)
                    .radius(5.0)
                    .fill(pal::elevated())
                    .color(pal::primary())
                    .placeholder("~/path/to/repo", pal::tertiary())
                    .on_edit(|s: &mut AppState| {
                        s.onboarding.sheet.as_mut().and_then(|sheet| sheet.path_edit.as_mut()).expect("visible path field")
                    }),
            )
            .child(push_button("onboarding-project-path-use", "Use", ButtonSize::Regular, false).on_press(|s: &mut AppState| {
                if let Some(sheet) = &mut s.onboarding.sheet {
                    let typed = sheet.path_edit.as_ref().map(|e| e.text.trim().to_owned()).unwrap_or_default();
                    let typed = typed.strip_prefix("~/").map_or_else(
                        || PathBuf::from(&typed),
                        |rest| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(rest),
                    );
                    if typed.is_dir() {
                        sheet.project = Some(typed);
                        sheet.path_edit = None;
                    }
                }
            }))
    } else {
        push_button(
            "onboarding-choose-project",
            if sheet.project.is_none() { "Choose…" } else { "Change…" },
            ButtonSize::Regular,
            false,
        )
        .disabled(launching)
        .on_press_tx(choose_project)
    };
    let pair = push_button("onboarding-pair", "Pair…", ButtonSize::Regular, false)
        .disabled(true)
        .focusable(false)
        .opacity(0.5)
        .help("iPhone Companion isn't available on Linux yet");
    col()
        .w(STAGE.0)
        .radius(14.0)
        .fill(pal::surface())
        .border(1.0, pal::separator())
        .child(option_row(
            s,
            "bell-ring",
            pal::red(),
            "Notifications",
            if sheet.can_notify {
                "Get a heads-up when an agent is waiting for you.".into()
            } else {
                "Install libnotify to get notifications.".into()
            },
            notifications,
        ))
        .child(divider())
        .child(option_row(
            s,
            "folder",
            pal::blue(),
            "First Project",
            sheet.project.as_deref().map_or_else(|| "Pick a git repository to start in.".into(), tilde),
            project_accessory,
        ))
        .child(divider())
        .child(option_row(
            s,
            "smartphone",
            pal::gray(),
            "iPhone Companion",
            "Approve requests from anywhere. Optional.".into(),
            pair,
        ))
}

/// Page dots that double as a jump control.
fn page_dots(sheet: &Sheet) -> El {
    let mut dots = row().gap(8.0).center_y();
    for page in 0..PAGES {
        let active = page == sheet.page;
        dots = dots.child(
            el().key(format!("onboarding-page-{page}"))
                .label(format!("Page {} of {PAGES}", page + 1))
                .role("button")
                .checked(active)
                .w(if active { 18.0 } else { 7.0 })
                .h(7.0)
                .radius(3.5)
                .fill(if active { pal::primary() } else { pal::tertiary_at(0.5) })
                .animate_layout()
                .on_press(move |s: &mut AppState| go(s, page)),
        );
    }
    dots
}

fn nav_bar(sheet: &Sheet) -> El {
    let launching = sheet.launching.is_some();
    let primary_title = match sheet.page {
        0 => "Get Started",
        p if p == PAGES - 1 && launching => "Launching…",
        p if p == PAGES - 1 => "Launch First Session",
        _ => "Continue",
    };
    let back = push_button("onboarding-back", "Back", ButtonSize::Large, false)
        .opacity(if sheet.page == 0 { 0.0 } else { 1.0 })
        .disabled(sheet.page == 0 || launching)
        .on_press(|s: &mut AppState| {
            let page = s.onboarding.sheet.as_ref().map_or(0, |sheet| sheet.page);
            if page > 0 {
                go(s, page - 1);
            }
        });
    let primary = push_button("onboarding-primary", primary_title, ButtonSize::Large, true)
        .disabled(launching)
        .on_press(primary_action);
    row()
        .w_full()
        .center_y()
        .px(spacing::XX_LARGE)
        .py(spacing::LARGE)
        .child(back)
        .child(el().grow(1.0))
        .child(page_dots(sheet))
        .child(el().grow(1.0))
        .child(primary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_parse_page_chapter_tick_and_launching() {
        assert_eq!(parse_pin("p0c2t5"), (0, 2, 5, false));
        assert_eq!(parse_pin("p3l"), (3, 0, 2, true));
        assert_eq!(parse_pin("p9c9"), (3, 4, 2, false));
    }

    #[test]
    fn at_least_one_agent_stays_and_order_is_the_catalogue() {
        let mut enabled = vec![AgentKind::CodexCli];
        toggle(&mut enabled, AgentKind::CodexCli);
        assert_eq!(enabled, vec![AgentKind::CodexCli]);
        toggle(&mut enabled, AgentKind::ClaudeCode);
        assert_eq!(enabled, vec![AgentKind::ClaudeCode, AgentKind::CodexCli]);
        toggle(&mut enabled, AgentKind::CodexCli);
        assert_eq!(enabled, vec![AgentKind::ClaudeCode]);
    }

    #[test]
    fn under_the_hood_subtitle_names_what_is_missing() {
        assert!(subtitle(2, &["git", "gh"]).contains("git is required"));
        assert!(subtitle(2, &[]).ends_with("All systems go."));
        assert!(subtitle(2, &["tmux", "gh"])
            .ends_with("you'll just miss sessions that survive quitting and pull requests and CI checks."));
        assert_eq!(and_list(&["a", "b", "c"]), "a, b, and c");
    }
}
