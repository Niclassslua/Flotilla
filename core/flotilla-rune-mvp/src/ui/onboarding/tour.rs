//! Mac `OnboardingTourWindow`: a miniature Flotilla window that acts out how the app works,
//! joined by an iPhone for the companion scene. The window's title bar carries Linux
//! controls on the right where the Mac draws traffic lights on the left.

use super::{glyph, label, mono, pal, tagline};
use crate::{ui::logo, AppState};
use flotilla_core::domain::{AgentKind, SessionStatus};
use rune::{col, el, row, Color, El};

/// What the miniature window is acting out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Scene {
    Parallel,
    Signals,
    Handoff,
    Review,
    Phone,
    /// One tile per chosen agent — the crew page's live preview.
    Crew,
    /// The chosen agents on the chosen project, ready to go.
    Launch,
}

const STORY: [(&str, &str); 3] = [
    ("Fix login redirect", "fix-login-redirect"),
    ("Polish dark mode", "dark-mode-polish"),
    ("Add rate limits", "api-rate-limits"),
];
const LAUNCH_TITLES: [&str; 5] =
    ["Fix login redirect", "Polish dark mode", "Add rate limits", "Write release notes", "Speed up CI"];
const LINE_WIDTHS: [f32; 6] = [0.8, 0.5, 0.68, 0.35, 0.6, 0.45];
const PHONE: (f32, f32) = (393.0, 852.0);

fn crew(agents: &[AgentKind]) -> Vec<AgentKind> {
    if agents.is_empty() {
        vec![AgentKind::ClaudeCode, AgentKind::CodexCli]
    } else {
        agents.to_vec()
    }
}

fn is_fleet(scene: Scene) -> bool {
    matches!(scene, Scene::Crew | Scene::Launch)
}

fn session_count(scene: Scene, crew: &[AgentKind]) -> usize {
    if is_fleet(scene) {
        crew.len()
    } else if scene == Scene::Phone {
        // The phone takes the third tile's room.
        2
    } else {
        STORY.len()
    }
}

/// Reduce Motion freezes on tick 2, which keeps the request on screen.
fn is_approved(scene: Scene, tick: u64) -> bool {
    scene == Scene::Phone && tick % 3 == 0
}

fn is_handed_off(scene: Scene, tick: u64) -> bool {
    scene == Scene::Handoff && tick % 3 != 0
}

fn handoff_target(crew: &[AgentKind]) -> AgentKind {
    crew.get(1).copied().unwrap_or(if crew[0] == AgentKind::CodexCli {
        AgentKind::ClaudeCode
    } else {
        AgentKind::CodexCli
    })
}

fn agent(scene: Scene, crew: &[AgentKind], index: usize, tick: u64) -> AgentKind {
    if index == 0 && is_handed_off(scene, tick) {
        handoff_target(crew)
    } else {
        crew[index % crew.len()]
    }
}

fn status(scene: Scene, index: usize, tick: u64, launching: bool) -> Option<SessionStatus> {
    use SessionStatus::*;
    match scene {
        Scene::Signals => {
            let cycle = [Working, Working, WaitingForInput, ReadyForReview];
            Some(cycle[(tick as usize + index * 3) % cycle.len()])
        }
        Scene::Review => Some(if index == 0 { ReadyForReview } else { Working }),
        Scene::Phone => Some(if index == 0 && !is_approved(scene, tick) { WaitingForInput } else { Working }),
        Scene::Crew => None,
        Scene::Launch => launching.then_some(Working),
        Scene::Parallel | Scene::Handoff => Some(Working),
    }
}

fn waiting_index(scene: Scene, crew: &[AgentKind], tick: u64, launching: bool) -> Option<usize> {
    (0..session_count(scene, crew)).find(|&i| status(scene, i, tick, launching) == Some(SessionStatus::WaitingForInput))
}

fn status_color(status: Option<SessionStatus>) -> Color {
    match status {
        Some(SessionStatus::Working) => pal::working(),
        Some(SessionStatus::WaitingForInput) => pal::waiting(),
        Some(SessionStatus::ReadyForReview) => pal::ready(),
        Some(SessionStatus::Crashed) => pal::danger(),
        None => pal::tertiary(),
    }
}

fn status_label(scene: Scene, status: Option<SessionStatus>) -> &'static str {
    match status {
        Some(SessionStatus::Working) => "Working",
        Some(SessionStatus::WaitingForInput) => "Waiting for Input",
        Some(SessionStatus::ReadyForReview) => "Ready for Review",
        Some(SessionStatus::Crashed) => "Crashed",
        None if scene == Scene::Launch => "Ready to launch",
        None => "Ready",
    }
}

fn and_names(crew: &[AgentKind]) -> String {
    let names: Vec<_> = crew.iter().map(|a| a.display_name()).collect();
    super::and_list(&names)
}

pub(super) fn description(scene: Scene, agents: &[AgentKind]) -> String {
    match scene {
        Scene::Parallel => "Three agents working side by side, each on its own branch".into(),
        Scene::Signals => "Session statuses change, and a notification appears when an agent is waiting".into(),
        Scene::Handoff => "A session is handed from one agent to another with its conversation intact".into(),
        Scene::Review => "A diff under review, with a line comment being sent back to the agent".into(),
        Scene::Phone => "A permission request arrives on an iPhone and is approved".into(),
        Scene::Crew | Scene::Launch => format!("Your fleet: {}", and_names(&crew(agents))),
    }
}

struct Ctx<'a> {
    s: &'a AppState,
    scene: Scene,
    crew: Vec<AgentKind>,
    project: Option<&'a str>,
    launching: bool,
    tick: u64,
}

impl Ctx<'_> {
    fn title(&self, index: usize) -> String {
        match self.scene {
            Scene::Crew => self.crew[index].display_name().into(),
            Scene::Launch => LAUNCH_TITLES[index % LAUNCH_TITLES.len()].into(),
            _ => STORY[index].0.into(),
        }
    }

    fn subtitle(&self, index: usize) -> String {
        match self.scene {
            Scene::Crew => tagline(self.crew[index]).into(),
            Scene::Launch => self.project.unwrap_or("your-project").into(),
            _ => STORY[index].1.into(),
        }
    }

    fn status(&self, index: usize) -> Option<SessionStatus> {
        status(self.scene, index, self.tick, self.launching)
    }

    fn agent(&self, index: usize) -> AgentKind {
        agent(self.scene, &self.crew, index, self.tick)
    }

    fn count(&self) -> usize {
        session_count(self.scene, &self.crew)
    }
}

fn dot(size: f32, ink: Color) -> El {
    el().size(size, size).radius(size / 2.0).fill(ink)
}

fn capsule(width: f32, height: f32, ink: Color) -> El {
    el().w(width).h(height).radius(height / 2.0).fill(ink)
}

/// The Mac window, joined by an iPhone for the companion scene — side by side.
pub(super) fn stage(
    s: &AppState,
    scene: Scene,
    agents: &[AgentKind],
    project: Option<&str>,
    launching: bool,
    tick: u64,
) -> El {
    let cx = Ctx { s, scene, crew: crew(agents), project, launching, tick };
    let mut stage = row().gap(20.0).child(window(&cx));
    if scene == Scene::Phone {
        stage = stage.child(companion_phone(s, cx.crew[0], is_approved(scene, tick), super::STAGE.1));
    }
    stage
}

fn window(cx: &Ctx) -> El {
    let mut frame = el()
        .w(0.0)
        .grow(1.0)
        .h_full()
        .radius(12.0)
        .shadow(8.0, 36.0, Color::BLACK.alpha(0.35))
        .child(
            col()
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .clip_rounded(12.0)
                .fill(pal::canvas())
                .child(title_bar(cx))
                .child(
                    row()
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .child(sidebar(cx))
                        .child(el().w(1.0).h_full().fill(pal::separator()))
                        .child(detail(cx)),
                ),
        )
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(12.0)
                .border(1.0, pal::separator_strong().alpha(0.6)),
        );
    if cx.scene == Scene::Signals {
        if let Some(waiting) = waiting_index(cx.scene, &cx.crew, cx.tick, cx.launching) {
            frame = frame.child(notification(cx, waiting).pin(None, Some(34.0), Some(10.0), None));
        }
    }
    frame
}

/// Linux window controls on the right, the same 39 pt wide as the Mac's traffic lights, so
/// the title stays centred exactly where the Mac draws it.
fn title_bar(cx: &Ctx) -> El {
    let title = cx.project.map_or_else(|| "Flotilla".to_owned(), |name| format!("Flotilla — {name}"));
    let controls = row()
        .w(39.0)
        .h(9.0)
        .justify_between()
        .center_y()
        .child(glyph(cx.s, "minus", 9.0, pal::tertiary()))
        .child(glyph(cx.s, "square", 8.0, pal::tertiary()))
        .child(glyph(cx.s, "x", 9.0, pal::tertiary()));
    row()
        .w_full()
        .h(26.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .fill(pal::sidebar())
        .border_sides([0.0, 0.0, 1.0, 0.0], pal::separator())
        .child(el().w(39.0).h(9.0))
        .child(el().grow(1.0))
        .child(label(title, 11.0, 600.0, pal::secondary()).single_line())
        .child(el().grow(1.0))
        .child(controls)
}

fn sidebar(cx: &Ctx) -> El {
    let focused = matches!(cx.scene, Scene::Handoff | Scene::Review).then_some(0);
    let mut list = col()
        .w(168.0)
        .h_full()
        .padding(8.0)
        .gap(2.0)
        .fill(pal::sidebar().alpha(0.7))
        .child(
            rune::text(if is_fleet(cx.scene) { "YOUR FLEET" } else { "FLEET" })
                .font(super::font(9.0, 600.0).tracking(0.5))
                .color(pal::tertiary())
                .px(8.0)
                .pb(4.0),
        );
    for index in 0..cx.count() {
        let mut item = col()
            .key(format!("onboarding-tour-row-{index}"))
            .w_full()
            .gap(2.0)
            .px(8.0)
            .py(5.0)
            .radius(6.0)
            .child(
                row()
                    .w_full()
                    .gap(5.0)
                    .center_y()
                    .child(dot(6.0, status_color(cx.status(index))))
                    .child(label(cx.title(index), 10.0, 500.0, pal::primary()).single_line().truncate().min_w(0.0))
                    .child(el().grow(1.0).min_w(2.0))
                    .child(logo(cx.s, cx.agent(index), 10.0)),
            )
            .child(
                rune::text(cx.subtitle(index))
                    .font(mono(8.5))
                    .color(if cx.scene == Scene::Parallel { pal::accent() } else { pal::tertiary() })
                    .single_line()
                    .truncate()
                    .pl(11.0),
            );
        if focused == Some(index) {
            item = item.fill(pal::primary_at(0.08));
        }
        list = list.child(item);
    }
    list
}

fn detail(cx: &Ctx) -> El {
    let pane = col().w(0.0).grow(1.0).h_full().padding(10.0);
    match cx.scene {
        Scene::Handoff => pane.child(handoff(cx)),
        Scene::Review => pane.child(review(cx)),
        _ => pane.gap(8.0).children(grid_rows(cx)),
    }
}

/// Rows of up to three tiles that share the pane's height, like Mission Control.
fn grid_rows(cx: &Ctx) -> Vec<El> {
    let count = cx.count();
    (0..count)
        .step_by(3)
        .map(|start| {
            let mut line = row().w_full().h(0.0).grow(1.0).gap(8.0);
            for index in start..(start + 3).min(count) {
                line = line.child(tile(cx, index, count > 3));
            }
            line
        })
        .collect()
}

fn tile(cx: &Ctx, index: usize, compact: bool) -> El {
    let status = cx.status(index);
    let waiting = status == Some(SessionStatus::WaitingForInput);
    let mut tile = col()
        .key(format!("onboarding-tour-tile-{index}"))
        .w(0.0)
        .grow(1.0)
        .h_full()
        .gap(6.0)
        .padding(8.0)
        .radius(8.0)
        .fill(pal::surface())
        .border(if waiting { 1.5 } else { 1.0 }, if waiting { pal::waiting() } else { pal::separator() })
        .child(
            row()
                .w_full()
                .gap(4.0)
                .center_y()
                .child(logo(cx.s, cx.agent(index), 10.0))
                .child(label(cx.title(index), 9.0, 600.0, pal::primary()).single_line().truncate().min_w(0.0))
                .child(el().grow(1.0))
                .child(dot(6.0, status_color(status))),
        )
        .child(label(status_label(cx.scene, status), 8.5, 400.0, if waiting { pal::waiting() } else { pal::secondary() }));
    if waiting {
        tile = tile.shadow(0.0, 16.0, pal::waiting().alpha(0.4));
    }
    if !is_fleet(cx.scene) {
        let parallel = cx.scene == Scene::Parallel;
        let ink = if parallel { pal::accent() } else { pal::tertiary() };
        let mut branch = row()
            .gap(3.0)
            .center_y()
            .child(glyph(cx.s, "git-branch", 8.0, ink))
            .child(rune::text(STORY[index].1).font(mono(8.0)).color(ink).single_line());
        if parallel {
            branch = branch.px(5.0).py(2.0).radius(999.0).fill(pal::accent().alpha(0.14));
        }
        tile = tile.child(branch);
    }
    tile.child(terminal(if compact { 5 } else { 14 }, status.is_some()))
}

fn terminal(lines: usize, live: bool) -> El {
    let ink = pal::tertiary_at(if live { 0.32 } else { 0.12 });
    let mut body = col().w_full().h(0.0).grow(1.0).padding(6.0).gap(5.0).clip_rounded(5.0).radius(5.0).fill(pal::terminal().alpha(0.7));
    for line in 0..lines {
        body = body.child(el().w_frac(LINE_WIDTHS[line % 6]).h(3.0).radius(1.5).fill(ink));
    }
    body
}

fn handoff(cx: &Ctx) -> El {
    let handed_off = is_handed_off(cx.scene, cx.tick);
    let current = cx.agent(0);
    let target = handoff_target(&cx.crew);
    let header = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(
            row()
                .key(format!("onboarding-tour-agent-{}", current.case_name()))
                .gap(4.0)
                .center_y()
                .px(7.0)
                .py(3.0)
                .radius(999.0)
                .fill(pal::elevated())
                .child(logo(cx.s, current, 11.0))
                .child(label(current.display_name(), 9.5, 600.0, pal::primary())),
        )
        .child(label(STORY[0].0, 9.5, 500.0, pal::secondary()))
        .child(el().grow(1.0))
        .child(
            row()
                .gap(3.0)
                .center_y()
                .px(7.0)
                .py(3.0)
                .radius(999.0)
                .fill(if handed_off { pal::elevated() } else { pal::purple() })
                .child(glyph(cx.s, "arrow-left-right", 9.0, if handed_off { pal::secondary() } else { Color::WHITE }))
                .child(label(
                    if handed_off { "Handed off".to_owned() } else { format!("Hand Off to {}", target.display_name()) },
                    9.0,
                    600.0,
                    if handed_off { pal::secondary() } else { Color::WHITE },
                )),
        );
    let bubble = |user: bool, width: f32| {
        let pill = el().w_frac(width).h(6.0).radius(3.0).fill(if user { pal::accent().alpha(0.35) } else { pal::tertiary_at(0.35) });
        let line = row().w_full().h(6.0);
        if user { line.child(el().grow(1.0)).child(pill) } else { line.child(pill) }
    };
    let mut transcript = col()
        .w_full()
        .h(0.0)
        .grow(1.0)
        .gap(6.0)
        .padding(10.0)
        .radius(8.0)
        .fill(pal::terminal().alpha(0.7))
        .child(bubble(true, 0.5))
        .child(bubble(false, 0.75))
        .child(bubble(true, 0.4))
        .child(bubble(false, 0.65));
    if handed_off {
        transcript = transcript
            .child(
                row()
                    .w_full()
                    .py(2.0)
                    .gap(4.0)
                    .center()
                    .child(glyph(cx.s, "circle-check", 9.0, pal::working()))
                    .child(label("Conversation carried over · 42 turns", 9.0, 400.0, pal::secondary())),
            )
            .child(
                row()
                    .gap(5.0)
                    .center_y()
                    .child(logo(cx.s, target, 10.0))
                    .child(capsule(140.0, 5.0, pal::tertiary_at(0.45))),
            );
    }
    col().w_full().h_full().gap(8.0).child(header).child(transcript)
}

fn review(cx: &Ctx) -> El {
    const LINES: [(char, &str); 7] = [
        (' ', "func handleRedirect(_ url: URL) {"),
        ('-', "    guard let token = session.token else { return }"),
        ('+', "    guard let token = session.validToken() else {"),
        ('+', "        return router.showLogin()"),
        ('+', "    }"),
        (' ', "    router.open(url, token: token)"),
        (' ', "}"),
    ];
    let mut diff = col().w_full().clip_rounded(6.0).radius(6.0).fill(pal::terminal().alpha(0.7));
    for (index, (kind, text)) in LINES.iter().enumerate() {
        let mut line = row()
            .w_full()
            .px(6.0)
            .py(1.5)
            .child(
                rune::text(format!("{kind} {text}"))
                    .font(mono(8.5))
                    .color(pal::primary_at(if *kind == ' ' { 0.6 } else { 1.0 }))
                    .single_line()
                    .truncate(),
            );
        line = match kind {
            '+' => line.fill(pal::diff_added()),
            '-' => line.fill(pal::diff_removed()),
            _ => line,
        };
        diff = diff.child(line);
        if index == 3 {
            diff = diff.child(
                row()
                    .w_full()
                    .px(6.0)
                    .py(4.0)
                    .child(
                        row()
                            .w_full()
                            .gap(5.0)
                            .padding(6.0)
                            .radius(6.0)
                            .fill(pal::elevated())
                            .child(glyph(cx.s, "circle-user", 11.0, pal::secondary()))
                            .child(label("Also clear the stale token before showing login.", 9.0, 400.0, pal::primary())),
                    ),
            );
        }
    }
    col()
        .w_full()
        .h_full()
        .gap(6.0)
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(glyph(cx.s, "file-text", 9.5, pal::primary()))
                .child(label("LoginRouter.swift", 9.5, 600.0, pal::primary()))
                .child(rune::text("+3 −1").font(mono(9.0)).color(pal::secondary())),
        )
        .child(diff)
        .child(el().grow(1.0))
        .child(
            row().w_full().child(el().grow(1.0)).child(
                row()
                    .gap(4.0)
                    .center_y()
                    .px(8.0)
                    .py(4.0)
                    .radius(999.0)
                    .fill(pal::accent())
                    .child(glyph(cx.s, "send", 9.0, Color::WHITE))
                    .child(label(format!("Send Review to {}", cx.crew[0].display_name()), 9.0, 600.0, Color::WHITE)),
            ),
        )
}

fn notification(cx: &Ctx, index: usize) -> El {
    let agent = agent(cx.scene, &cx.crew, index, 0);
    row()
        .key("onboarding-tour-toast")
        .gap(6.0)
        .center_y()
        .px(8.0)
        .py(6.0)
        .radius(10.0)
        // `.regularMaterial`: an opaque elevated surface reads the same at this size.
        .fill(pal::elevated().alpha(0.96))
        .shadow(3.0, 16.0, Color::BLACK.alpha(0.3))
        .child(logo(cx.s, agent, 16.0))
        .child(
            col()
                .child(label(format!("{} needs your input", agent.display_name()), 9.0, 600.0, pal::primary()))
                .child(label(STORY[index].0, 8.5, 400.0, pal::secondary())),
        )
}

/// An iPhone running the companion, mid-permission request. Laid out at real iPhone size
/// (393 × 852 pt), then scaled to `height`, so it reads like a product shot.
fn companion_phone(s: &AppState, agent: AgentKind, approved: bool, height: f32) -> El {
    let k = height / PHONE.1;
    el().key("onboarding-tour-phone")
        .w(PHONE.0 * k)
        .h(height)
        .radius(56.0 * k)
        .shadow(8.0, 32.0, Color::BLACK.alpha(0.45))
        .child(phone_screen(s, agent, approved).absolute(0.0, 0.0).origin(0.0, 0.0).scale(k))
}

fn phone_screen(s: &AppState, agent: AgentKind, approved: bool) -> El {
    let status_ink = if approved { pal::working() } else { pal::waiting() };
    let status_bar = row()
        .w_full()
        .h(62.0)
        .mt(8.0)
        .px(44.0)
        .center_y()
        .child(label("9:41", 17.0, 600.0, pal::primary()))
        .child(el().grow(1.0))
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(glyph(s, "signal", 15.0, pal::primary()))
                .child(glyph(s, "wifi", 15.0, pal::primary()))
                .child(glyph(s, "battery-full", 17.0, pal::primary())),
        );
    let header = col()
        .w_full()
        .gap(4.0)
        .px(20.0)
        .py(12.0)
        .fill(pal::surface())
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(logo(s, agent, 24.0))
                .child(dot(9.0, status_ink))
                .child(label(if approved { "Working" } else { "Needs Permission" }, 16.0, 600.0, status_ink))
                .child(label(format!("· {}", agent.display_name()), 16.0, 400.0, pal::secondary())),
        )
        .child(label("Fix login redirect", 15.0, 400.0, pal::secondary()))
        .child(label(if approved { "Running npm test · 3m" } else { "Waiting for you · 3m" }, 15.0, 400.0, pal::tertiary()));
    let tool_row = |command: &str, symbol: &str, ink: Color| {
        row()
            .w_full()
            .gap(10.0)
            .center_y()
            .child(glyph(s, "square-terminal", 16.0, pal::secondary()))
            .child(rune::text(format!("shell · {command}")).font(mono(15.0)).color(pal::primary()).single_line().truncate().min_w(0.0))
            .child(el().grow(1.0))
            .child(glyph(s, symbol, 16.0, ink))
    };
    let transcript = col()
        .w_full()
        .gap(18.0)
        .px(20.0)
        .pt(20.0)
        .child(
            row().w_full().pl(56.0).justify_end().child(
                col()
                    .max_w(PHONE.0 - 40.0 - 56.0)
                    .px(16.0)
                    .py(12.0)
                    .radius(22.0)
                    .fill(pal::accent().alpha(0.2))
                    .child(label("The login redirect loops once the token expires. Find out why and fix it.", 17.0, 400.0, pal::primary()).wrap()),
            ),
        )
        .child(tool_row("swift test --filter LoginRouterTests", "circle-x", pal::danger()))
        .child(
            label(
                "The router reuses the expired token. I switched it to validToken() and want to run the suite.",
                17.0,
                400.0,
                pal::primary(),
            )
            .wrap(),
        )
        .child(if approved {
            tool_row("npm test", "circle-dashed", pal::tertiary())
        } else {
            tool_row("npm test", "lock", pal::waiting())
        });
    let card_body = if approved {
        col().w_full().child(
            row()
                .w_full()
                .min_h(50.0)
                .gap(6.0)
                .center()
                .child(glyph(s, "circle-check", 17.0, pal::working()))
                .child(label("Allowed · npm test", 17.0, 600.0, pal::working())),
        )
    } else {
        let pill = |text: &str, fill: Color, ink: Color| {
            row().w(0.0).grow(1.0).h(50.0).radius(25.0).center().fill(fill).child(label(text, 17.0, 600.0, ink))
        };
        col()
            .w_full()
            .gap(10.0)
            .child(
                row()
                    .gap(6.0)
                    .center_y()
                    .child(glyph(s, "lock-open", 15.0, pal::waiting()))
                    .child(label("Permission", 15.0, 600.0, pal::waiting())),
            )
            .child(label("Bash", 18.0, 600.0, pal::primary()))
            .child(
                row()
                    .w_full()
                    .px(14.0)
                    .py(12.0)
                    .radius(14.0)
                    .fill(pal::elevated())
                    .child(rune::text("npm test").font(mono(17.0)).color(pal::primary())),
            )
            .child(
                label(
                    "Allow approves this one request. Always allow for this session remembers the choice — see More.",
                    13.0,
                    400.0,
                    pal::secondary(),
                )
                .wrap(),
            )
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .mt(4.0)
                    .child(pill("Deny", pal::elevated(), pal::primary()))
                    .child(pill("Allow", pal::accent(), Color::WHITE))
                    .child(el().size(50.0, 50.0).radius(25.0).center().fill(pal::elevated()).child(glyph(s, "ellipsis", 17.0, pal::primary()))),
            )
    };
    let card = row()
        .w_full()
        .px(14.0)
        .child(col().w_full().padding(18.0).radius(26.0).fill(pal::surface()).child(card_body));
    el().w(PHONE.0)
        .h(PHONE.1)
        .child(
            col()
                .absolute(0.0, 0.0)
                .w(PHONE.0)
                .h(PHONE.1)
                .clip_rounded(56.0)
                .fill(pal::canvas())
                .child(status_bar)
                .child(header)
                .child(transcript)
                .child(el().grow(1.0))
                .child(card)
                .child(row().w_full().items_center().pt(14.0).pb(8.0).child(capsule(134.0, 5.0, pal::primary_at(0.8)))),
        )
        .child(
            el().absolute(0.0, 0.0)
                .w(PHONE.0)
                .h(PHONE.1)
                .radius(56.0)
                .border(12.0, Color { r: 0.04, g: 0.04, b: 0.04, a: 1.0 }),
        )
        .child(capsule(124.0, 36.0, Color::BLACK).absolute((PHONE.0 - 124.0) / 2.0, 18.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tour_state_follows_the_mac_at_each_tick() {
        let two = [AgentKind::ClaudeCode, AgentKind::CodexCli];
        assert_eq!(status(Scene::Signals, 0, 2, false), Some(SessionStatus::WaitingForInput));
        assert_eq!(status(Scene::Signals, 1, 2, false), Some(SessionStatus::Working));
        assert_eq!(waiting_index(Scene::Signals, &two, 2, false), Some(0));
        assert_eq!(waiting_index(Scene::Signals, &two, 3, false), Some(1));
        assert!(is_approved(Scene::Phone, 3) && !is_approved(Scene::Phone, 2));
        assert_eq!(status(Scene::Phone, 0, 2, false), Some(SessionStatus::WaitingForInput));
        assert_eq!(agent(Scene::Handoff, &two, 0, 1), AgentKind::CodexCli);
        assert_eq!(agent(Scene::Handoff, &two, 0, 3), AgentKind::ClaudeCode);
        assert_eq!(handoff_target(&[AgentKind::CodexCli]), AgentKind::ClaudeCode);
        assert_eq!(status(Scene::Launch, 0, 0, false), None);
        assert_eq!(status(Scene::Launch, 0, 0, true), Some(SessionStatus::Working));
        assert_eq!(session_count(Scene::Phone, &two), 2);
        assert_eq!(description(Scene::Crew, &[]), "Your fleet: Claude Code and Codex CLI");
    }
}
