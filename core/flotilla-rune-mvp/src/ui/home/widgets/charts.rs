//! The Swift Charts widgets drawn with Rune shapes, measured from the Mac sources:
//! `ActivityChartWidgets.swift` (Contributions, Weekly rhythm, Codebase growth),
//! `AgentShareWidgetContent.swift`, `StreakTodayBusiestWidgets.swift` (Busiest hours) and
//! `SessionQueueWidgets.swift` (Needs you, Ready for review).
//! Every widget gets its exact content size, so the layout math is the Mac's.
//! Hover follows the Mac: cell highlight on Contributions, `chartXSelection` rules on Weekly
//! rhythm (with a tooltip) and Codebase growth, `chartAngleSelection` on Agent share.

use super::*;
use flotilla_core::domain::{SessionStatus, SessionWaitingReason};
use rune::{LineCap, Shape};

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const AXIS_FONT: f32 = 10.0;

/// `FlotillaColors.separatorStrong` (dark).
fn separator_strong() -> rune::Color {
    theme::color(0x464650)
}

fn separator() -> rune::Color {
    theme::color(0x32323A)
}

fn chart_added() -> rune::Color {
    theme::color(0x33BF59)
}

fn chart_removed() -> rune::Color {
    theme::color(0xFF4D4D)
}

/// `AgentBrand.accentColor(for:)`, dark appearance.
pub(crate) fn agent_color(agent: AgentKind) -> rune::Color {
    match agent {
        AgentKind::ClaudeCode => theme::color(0xC66F51),
        AgentKind::CodexCli => theme::color(0x6D8DF0),
        AgentKind::OpenCode => rune::Color::WHITE,
        AgentKind::Antigravity => theme::color(0x79B36C),
        AgentKind::CursorAgent => theme::color(0xE6E6E6),
        AgentKind::Pi => theme::color(0x4D9ABF),
    }
}

fn rounded(size: f32, weight: f32) -> rune::TextStyle {
    style(size, weight)
}

/// `.number.notation(.compactName)`: 950, 9.5K, 27K, 1.2M.
pub(crate) fn compact(value: i64) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let magnitude = value.unsigned_abs() as f64;
    let (scaled, suffix) = if magnitude >= 1e6 {
        (magnitude / 1e6, "M")
    } else if magnitude >= 1e3 {
        (magnitude / 1e3, "K")
    } else {
        return format!("{sign}{magnitude}");
    };
    let digits = if scaled < 10.0 {
        let tenth = (scaled * 10.0).round() / 10.0;
        if tenth.fract() == 0.0 { format!("{tenth:.0}") } else { format!("{tenth:.1}") }
    } else {
        format!("{:.0}", scaled.round())
    };
    format!("{sign}{digits}{suffix}")
}

/// Days since 1970-01-01 to (year, month 1–12, day).
fn civil(days: i64) -> (i64, usize, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month as usize, day)
}

pub(crate) fn month_day(days: i64) -> String {
    let (_, month, day) = civil(days);
    format!("{} {day}", MONTHS[month - 1])
}

/// `HomeWidgetHeadlineFigure`.
fn headline_figure(value: String, caption: &str, tint: rune::Color) -> El {
    col()
        .gap(1.0)
        .child(rune::text(value).font(rounded(18.0, 600.0)).color(tint))
        .child(label(caption, 11.0, 400.0, tertiary()))
}

// MARK: - Hover

/// The hovered mark of widget `id`, set by [`hover_target`].
fn hovered(s: &AppState, id: &str) -> Option<usize> {
    s.home.grid.chart_hover.as_ref().filter(|(key, _)| key == id).map(|(_, index)| *index)
}

/// Tracks which mark `pick` finds under the pointer (in `target`'s own points) as widget
/// `id`'s hover, like Swift Charts' selection modifiers. Moves within a mark change nothing.
fn hover_target(target: El, id: &str, pick: impl Fn(f32, f32) -> Option<usize> + 'static) -> El {
    let (id, leaving) = (id.to_owned(), id.to_owned());
    target
        .on_pointer_move_local(move |s: &mut AppState, p, tx| {
            let next = pick(p.x, p.y).filter(|_| !s.home.grid.editing).map(|index| (id.clone(), index));
            if s.home.grid.chart_hover == next {
                tx.live_only();
            } else {
                s.home.grid.chart_hover = next;
            }
        })
        .on_hover_change(move |s: &mut AppState, inside, tx| {
            if !inside && s.home.grid.chart_hover.as_ref().is_some_and(|(key, _)| *key == leaving) {
                s.home.grid.chart_hover = None;
            } else {
                tx.live_only();
            }
        })
}

/// The band index under `x` when `count` equal bands span `start..start + width`.
fn band(x: f32, start: f32, width: f32, count: usize) -> Option<usize> {
    let t = (x - start) / width;
    (0.0..1.0).contains(&t).then(|| ((t * count as f32) as usize).min(count - 1))
}

// MARK: - Plot frame

/// A Swift Charts plot area: a leading y axis with nice ticks and faint grid lines, and room
/// for x labels underneath.
struct Plot {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    lo: f64,
    hi: f64,
    ticks: Vec<f64>,
}

impl Plot {
    fn new(area: [f32; 2], min: f64, max: f64, desired: usize, magnitude_only: bool) -> Self {
        // A dip under zero that is a sliver of the range would only add an empty tick.
        let min = if min < 0.0 && -min < 0.02 * max { 0.0 } else { min };
        let h = (area[1] - 6.0 - 16.0).max(1.0);
        // Fewer ticks until labels are at least 18 pt apart, as Swift Charts thins them.
        let (lo, hi, step) = (1..=desired.max(1))
            .rev()
            .map(|count| nice(min, max, count))
            .find(|(lo, hi, step)| h / ((hi - lo) / step).max(1.0) as f32 >= 18.0)
            .unwrap_or_else(|| nice(min, max, 1));
        let ticks: Vec<f64> = (0..=((hi - lo) / step).round() as usize).map(|i| lo + i as f64 * step).collect();
        let widest = ticks
            .iter()
            .map(|tick| tick_label(*tick, magnitude_only).chars().count())
            .max()
            .unwrap_or(1);
        let x = widest as f32 * 6.0 + 6.0;
        Self { x, y: 6.0, w: (area[0] - x).max(1.0), h, lo, hi, ticks }
    }

    fn y_of(&self, value: f64) -> f32 {
        self.y + self.h - ((value - self.lo) / (self.hi - self.lo).max(f64::EPSILON)) as f32 * self.h
    }

    /// Grid lines, then `marks`, then the y labels, then `x_labels` (`(x, text, centred)`).
    fn frame(&self, area: [f32; 2], marks: Shape, magnitude_only: bool, x_labels: Vec<(f32, String, bool)>) -> El {
        let mut grid = Shape::new();
        for &tick in &self.ticks {
            let y = self.y_of(tick);
            grid = grid.line([self.x, y], [self.x + self.w, y], 1.0, LineCap::Butt, primary().alpha(0.05));
        }
        grid.ops.extend(marks.ops);
        let mut out = el()
            .size(area[0], area[1])
            .child(rune::canvas(grid).pin(Some(0.0), Some(0.0), None, None).size(area[0], area[1]));
        for &tick in &self.ticks {
            out = out.child(
                row()
                    .pin(Some(0.0), Some(self.y_of(tick) - 7.0), None, None)
                    .h(14.0)
                    .center_y()
                    .child(label(tick_label(tick, magnitude_only), AXIS_FONT, 400.0, tertiary())),
            );
        }
        for (x, text, centred) in x_labels {
            let mut slot = row()
                .pin(Some(x), Some(self.y + self.h + 3.0), None, None)
                .w(0.0)
                .child(label(text, AXIS_FONT, 400.0, tertiary()).nowrap());
            if centred {
                slot = slot.justify_center();
            }
            out = out.child(slot);
        }
        out
    }
}

fn tick_label(value: f64, magnitude_only: bool) -> String {
    let value = value.round() as i64;
    compact(if magnitude_only { value.abs() } else { value })
}

/// A domain that holds 0, `min` and `max`, cut into 1/2/5×10ⁿ steps.
fn nice(min: f64, max: f64, desired: usize) -> (f64, f64, f64) {
    let (lo, mut hi) = (min.min(0.0), max.max(0.0));
    if hi - lo <= 0.0 {
        hi = lo + 1.0;
    }
    let raw = (hi - lo) / desired.max(1) as f64;
    let magnitude = 10f64.powf(raw.log10().floor());
    let step = magnitude
        * match raw / magnitude {
            n if n <= 1.0 => 1.0,
            n if n <= 2.0 => 2.0,
            n if n <= 5.0 => 5.0,
            _ => 10.0,
        };
    ((lo / step).floor() * step, (hi / step).ceil() * step, step)
}

/// Fritsch–Carlson monotone cubic through `points`, like `.interpolationMethod(.monotone)`.
fn monotone(points: &[[f32; 2]], steps: usize) -> Vec<[f32; 2]> {
    let n = points.len();
    if n < 3 {
        return points.to_vec();
    }
    let slope: Vec<f32> = points.windows(2).map(|w| (w[1][1] - w[0][1]) / (w[1][0] - w[0][0])).collect();
    let mut tangent = vec![0.0; n];
    tangent[0] = slope[0];
    tangent[n - 1] = slope[n - 2];
    for i in 1..n - 1 {
        tangent[i] = if slope[i - 1] * slope[i] <= 0.0 { 0.0 } else { (slope[i - 1] + slope[i]) / 2.0 };
    }
    for i in 0..n - 1 {
        if slope[i] == 0.0 {
            tangent[i] = 0.0;
            tangent[i + 1] = 0.0;
            continue;
        }
        let (a, b) = (tangent[i] / slope[i], tangent[i + 1] / slope[i]);
        let s = a * a + b * b;
        if s > 9.0 {
            let t = 3.0 / s.sqrt();
            tangent[i] = t * a * slope[i];
            tangent[i + 1] = t * b * slope[i];
        }
    }
    let mut out = vec![points[0]];
    for i in 0..n - 1 {
        let ([x0, y0], [x1, y1]) = (points[i], points[i + 1]);
        let h = x1 - x0;
        for step in 1..=steps {
            let t = step as f32 / steps as f32;
            let (t2, t3) = (t * t, t * t * t);
            let y = (2.0 * t3 - 3.0 * t2 + 1.0) * y0
                + (t3 - 2.0 * t2 + t) * h * tangent[i]
                + (-2.0 * t3 + 3.0 * t2) * y1
                + (t3 - t2) * h * tangent[i + 1];
            out.push([x0 + t * h, y]);
        }
    }
    out
}

/// Keeps the part of a convex polygon on one side of the horizontal line `y`.
fn clip(polygon: &[[f32; 2]], y: f32, keep_below: bool) -> Vec<[f32; 2]> {
    let inside = |p: [f32; 2]| if keep_below { p[1] >= y } else { p[1] <= y };
    let mut out = Vec::new();
    for i in 0..polygon.len() {
        let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
        if inside(a) {
            out.push(a);
        }
        if inside(a) != inside(b) {
            let t = (y - a[1]) / (b[1] - a[1]);
            out.push([a[0] + t * (b[0] - a[0]), y]);
        }
    }
    out
}

/// The area between `line` and `base`, filled with a vertical `tint` gradient from `alphas.0`
/// at `top` to `alphas.1` at `bottom`. `Shape::triangles` takes one color per triangle, so the
/// gradient is horizontal bands; adjacent triangles share edges exactly, so no seams.
fn gradient_area(shape: Shape, line: &[[f32; 2]], base: f32, (top, bottom): (f32, f32), tint: rune::Color, alphas: (f32, f32)) -> Shape {
    const BANDS: usize = 16;
    let (mut points, mut colors) = (Vec::new(), Vec::new());
    for pair in line.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let pieces = if (a[1] - base) * (b[1] - base) < 0.0 {
            let t = (base - a[1]) / (b[1] - a[1]);
            let crossing = [a[0] + t * (b[0] - a[0]), base];
            vec![(a, crossing), (crossing, b)]
        } else {
            vec![(a, b)]
        };
        for (p, q) in pieces {
            let quad = [p, q, [q[0], base], [p[0], base]];
            for band in 0..BANDS {
                let y0 = top + (bottom - top) * band as f32 / BANDS as f32;
                let y1 = top + (bottom - top) * (band + 1) as f32 / BANDS as f32;
                let piece = clip(&clip(&quad, y0, true), y1, false);
                if piece.len() < 3 {
                    continue;
                }
                let alpha = alphas.0 + (alphas.1 - alphas.0) * (band as f32 + 0.5) / BANDS as f32;
                for i in 1..piece.len() - 1 {
                    points.extend([piece[0], piece[i], piece[i + 1]]);
                    colors.push(tint.alpha(alpha));
                }
            }
        }
    }
    shape.triangles(points, colors)
}

// MARK: - Contributions

/// `ContributionHeatmap`: weeks as columns, weekdays as rows, quartile levels of the accent.
pub(super) fn contributions(s: &AppState, activity: &Activity, size: Size, area: [f32; 2]) -> El {
    const GAP: f32 = 3.0;
    const MAX_WEEKS: usize = 53;
    const STATS: f32 = 138.0;
    let wide = size == Size::Wide;
    let (grid_w, grid_h) = if wide {
        (area[0] - STATS - (spacing::MEDIUM * 2.0 + 1.0), area[1] - 12.0 - 4.0)
    } else {
        (area[0], area[1] - 14.0 - 12.0 - 10.0)
    };
    let height_cell = (grid_h - 6.0 * GAP) / 7.0;
    let width_cell = (grid_w - (MAX_WEEKS - 1) as f32 * GAP) / MAX_WEEKS as f32;
    let cell = height_cell.min(width_cell).clamp(8.0, 22.0);
    let weeks = (((grid_w + GAP) / (cell + GAP)) as usize).clamp(1, MAX_WEEKS);

    let today = s.home.clock.today();
    let first = today - weekday(today) as i64 - (weeks as i64 - 1) * 7;
    let shown: usize = (first..=today).map(|day| activity.contributions.get((today - day) as usize).copied().unwrap_or(0)).sum();
    let mut busy: Vec<usize> = activity.contributions.iter().copied().filter(|count| *count > 0).collect();
    busy.sort_unstable();
    let thresholds = if busy.is_empty() {
        [1, 2, 3]
    } else {
        [0.25, 0.5, 0.75].map(|q| busy[((busy.len() as f64 * q) as usize).min(busy.len() - 1)])
    };
    let current = super::current_streak(&activity.contributions);
    let longest = super::longest_streak(&activity.contributions, 52 * 7 + weekday(today));

    let legend = [0.07, 0.3, 0.5, 0.72, 1.0].into_iter().fold(
        row().center_y().gap(3.0).child(label("Less", 11.0, 400.0, tertiary())),
        |legend, alpha| {
            let ink = if alpha < 0.1 { primary().alpha(alpha) } else { accent().alpha(alpha) };
            legend.child(el().size(9.0, 9.0).radius(2.0).fill(ink))
        },
    )
    .child(label("More", 11.0, 400.0, tertiary()));

    let mut months = el().h(12.0).w_full();
    let mut columns = row().gap(GAP).items_start();
    for week in 0..weeks {
        let start = first + week as i64 * 7;
        if week > 1 && civil(start).1 != civil(start - 7).1 {
            months = months.child(
                label(MONTHS[civil(start).1 - 1], 10.0, 400.0, tertiary())
                    .nowrap()
                    .pin(Some(week as f32 * (cell + GAP)), Some(0.0), None, None),
            );
        }
        let mut column = col().gap(GAP);
        for weekday in 0..7 {
            let day = start + weekday;
            if day > today {
                column = column.child(el().size(cell, cell));
                continue;
            }
            let count = activity.contributions.get((today - day) as usize).copied().unwrap_or(0);
            let (ink, hover) = if count == 0 {
                (primary().alpha(0.07), primary().alpha(0.18))
            } else {
                let level = thresholds.iter().filter(|threshold| count > **threshold).count();
                let base = [0.3, 0.5, 0.72, 1.0][level.min(3)];
                (accent().alpha(base), accent().alpha((base + 0.15).min(1.0)))
            };
            let (_, month, date) = civil(day);
            column = column.child(
                el().size(cell, cell)
                    .radius((cell / 4.0).min(3.0))
                    .fill(ink)
                    .hover_fill(hover)
                    .help(format!(
                        "{count} commit{} · {} {} {date}",
                        if count == 1 { "" } else { "s" },
                        WEEKDAYS[weekday as usize],
                        MONTHS[month - 1]
                    )),
            );
        }
        columns = columns.child(column);
    }
    let grid = col().gap(4.0).child(months).child(columns);

    if wide {
        let side = col()
            .w(STATS)
            .h_full()
            .gap(6.0)
            .child(headline_figure(thousands(shown as i64), "commits", primary()))
            .child(
                row()
                    .gap(spacing::MEDIUM)
                    .child(headline_figure(format!("{current}d"), "streak", if current > 0 { accent() } else { primary() }))
                    .child(headline_figure(format!("{longest}d"), "longest", primary())),
            )
            .child(el().grow(1.0).min_h(2.0))
            .child(legend);
        return row()
            .size(area[0], area[1])
            .items_start()
            .child(side)
            .child(el().w(1.0).h(area[1] - 4.0).my(2.0).mx(spacing::MEDIUM).fill(separator()))
            .child(grid);
    }
    let mut summary = row()
        .h(14.0)
        .center_y()
        .gap(spacing::MEDIUM)
        .child(
            row()
                .child(label(thousands(shown as i64), 11.0, 600.0, primary()))
                .child(label(" commits", 11.0, 400.0, tertiary())),
        );
    if current > 0 {
        summary = summary.child(
            row()
                .child(label(format!("{current}d"), 11.0, 600.0, accent()))
                .child(label(" streak", 11.0, 400.0, tertiary())),
        );
    }
    let grid_width = weeks as f32 * cell + (weeks - 1) as f32 * GAP;
    col()
        .size(area[0], area[1])
        .items_center()
        .gap(6.0)
        .child(summary.w(grid_width.max(area[0].min(320.0))).child(el().grow(1.0).min_w(4.0)).child(legend))
        .child(grid)
}

// MARK: - Weekly rhythm

/// `RhythmChartContent`: additions above the baseline, deletions mirrored below.
pub(super) fn rhythm(s: &AppState, entry: &Entry, activity: &Activity, area: [f32; 2]) -> El {
    let days: Vec<(i64, i64)> = activity.lines.iter().rev().copied().collect();
    let n = days.len().max(1);
    let added: i64 = days.iter().map(|day| day.0).sum();
    let removed: i64 = days.iter().map(|day| day.1).sum();
    let headline = row()
        .gap(spacing::X_LARGE)
        .child(headline_figure(format!("+{}", compact(added)), "added", color(dark::diff::ADDED)))
        .child(headline_figure(format!("−{}", compact(removed)), "removed", color(dark::diff::REMOVED)));
    let chart_area = [area[0], (area[1] - 33.0 - spacing::SMALL).max(40.0)];
    let peak_add = days.iter().map(|day| day.0).max().unwrap_or(0) as f64;
    let peak_del = days.iter().map(|day| day.1).max().unwrap_or(0) as f64;
    let plot = Plot::new(chart_area, -peak_del, peak_add, 4, true);

    let slot = (chart_area[0] - 40.0).max(1.0) / n as f32;
    let bar = (slot * 0.55).clamp(3.0, 16.0);
    let radius = (bar / 2.0).min(3.0);
    let zero = plot.y_of(0.0);
    let mut marks = Shape::new();
    let today = s.home.clock.today();
    let mut x_labels = Vec::new();
    for (index, &(add, del)) in days.iter().enumerate() {
        let center = plot.x + (index as f32 + 0.5) * plot.w / n as f32;
        if add > 0 {
            let top = plot.y_of(add as f64);
            marks = marks.rounded_rect_corners([center - bar / 2.0, top, bar, zero - top], [radius, radius, 0.0, 0.0], chart_added());
        }
        if del > 0 {
            let bottom = plot.y_of(-(del as f64));
            marks = marks.rounded_rect_corners([center - bar / 2.0, zero, bar, bottom - zero], [0.0, 0.0, radius, radius], chart_removed());
        }
        let day = today - (n - 1 - index) as i64;
        let labelled = match n {
            0..=14 => index % 2 == 0,
            15..=28 => weekday(day) == 0,
            _ => weekday(day) == 0 && (day / 7) % 2 == 0,
        };
        if labelled {
            x_labels.push((center, month_day(day), true));
        }
    }
    marks = marks.line([plot.x, zero], [plot.x + plot.w, zero], 1.0, LineCap::Butt, separator_strong());
    let selected = hovered(s, &entry.id).filter(|index| *index < days.len());
    let center = |index: usize| plot.x + (index as f32 + 0.5) * plot.w / n as f32;
    if let Some(index) = selected {
        marks = marks.line([center(index), plot.y], [center(index), plot.y + plot.h], 1.0, LineCap::Butt, primary().alpha(0.15));
    }
    let mut chart = plot.frame(chart_area, marks, true, x_labels);
    if let Some(index) = selected {
        // `.annotation(position: .top)` above the rule, fitted to the chart horizontally only.
        let day = today - (n - 1 - index) as i64;
        let (_, month, date) = civil(day);
        let title = format!("{}, {} {date}", WEEKDAYS[weekday(day)], MONTHS[month - 1]);
        let lines = format!("+{}  −{}", days[index].0, days[index].1);
        let width = 16.0
            + rune::text::measure(&title, &[], style(11.0, 600.0), None).0
                .max(rune::text::measure(&lines, &[], mono(11.0, 400.0), None).0);
        let left = (center(index) - width / 2.0).clamp(0.0, (chart_area[0] - width).max(0.0));
        chart = chart.child(
            col()
                .pin(Some(left), None, None, Some(chart_area[1] - plot.y))
                .gap(2.0)
                .px(8.0)
                .py(5.0)
                .radius(6.0)
                .fill(color(dark::surfaces::ELEVATED))
                .child(label(title, 11.0, 600.0, primary()).nowrap())
                .child(rune::text(lines).font(mono(11.0, 400.0)).color(secondary()).nowrap()),
        );
    }
    let (start, width) = (plot.x, plot.w);
    col()
        .size(area[0], area[1])
        .gap(spacing::SMALL)
        .child(headline)
        .child(hover_target(chart, &entry.id, move |x, _| band(x, start, width, n)))
}

// MARK: - Codebase growth

/// `GrowthChartContent`: cumulative net lines per week; all projects draws the combined total
/// over faint per-project lines, a picked project shows alone on its own scale.
pub(super) fn growth(s: &AppState, entry: &Entry, scope: &Scope, area: [f32; 2]) -> El {
    let window = entry.window(Kind::Growth) as usize;
    let mut series: Vec<(&CoreProjectRecord, Vec<i64>)> = scoped_projects(s, scope)
        .into_iter()
        .filter_map(|project| {
            let repo = s.home.repository(project)?;
            let commits = repo.commits.iter().filter(|commit| commit.parents.len() < 2);
            let mut weekly = Activity::collect(&s.home.clock, commits, window).growth;
            weekly.reverse();
            weekly.iter().any(|net| *net != 0).then_some((project, weekly))
        })
        .collect();
    if series.is_empty() {
        return all_clear(s, "No commits in this window.");
    }
    series.sort_by_key(|(_, weekly)| std::cmp::Reverse(weekly.iter().map(|net| net.abs()).sum::<i64>()));
    let cumulative = |weekly: &[i64]| -> Vec<i64> {
        weekly.iter().scan(0, |running, net| { *running += net; Some(*running) }).collect()
    };
    let focus = s.home.grid.growth_focus.as_deref().and_then(|id| series.iter().find(|(project, _)| project.id == id));
    let (points, tint) = match focus {
        Some((project, weekly)) => (cumulative(weekly), project_tint(project)),
        None => {
            let weeks = series[0].1.len();
            let combined: Vec<i64> = (0..weeks).map(|week| series.iter().map(|(_, weekly)| weekly[week]).sum()).collect();
            (cumulative(&combined), accent())
        }
    };
    let background: Vec<Vec<i64>> = if focus.is_some() { Vec::new() } else { series.iter().map(|(_, weekly)| cumulative(weekly)).collect() };

    let mut column = col().size(area[0], area[1]).gap(6.0);
    let mut used = 0.0;
    if focus.is_none() {
        let mut chips = row().gap(6.0).child(scope_chip(s, None, "All projects".into(), true));
        for (project, _) in &series {
            chips = chips.child(scope_chip(s, Some(project), project.name.clone(), false));
        }
        column = column.child(chips.clip_soft(0.0).w_full());
        used += 24.0 + 6.0;
    }
    let total = points.last().copied().unwrap_or(0);
    let mut headline = row()
        .w_full()
        .items_end()
        .gap(spacing::SMALL)
        .child(
            rune::text(if total > 0 { format!("+{}", compact(total)) } else { compact(total) })
                .font(rounded(17.0, 600.0))
                .color(primary()),
        )
        .child(label("net lines in the window", 12.0, 400.0, tertiary()).pb(2.0));
    if let Some((project, _)) = focus {
        headline = headline.child(el().grow(1.0)).child(
            button_content("home-growth-clear", "Show all projects")
                .help("Show all projects")
                .center_y()
                .gap(5.0)
                .px(7.0)
                .py(2.5)
                .radius(10.0)
                .fill(primary().alpha(0.08))
                .child(project_mark(s, project, 14.0))
                .child(label(&project.name, 12.0, 500.0, primary()))
                .child(icon(s, "x", 10.0).pixels_tint(tertiary()))
                .on_press(|s: &mut AppState| s.home.grid.growth_focus = None),
        );
    }
    column = column.child(headline);
    used += 22.0 + 6.0;

    let chart_area = [area[0], (area[1] - used).max(40.0)];
    let all = points.iter().chain(background.iter().flatten()).copied();
    let (min, max) = all.fold((0i64, 0i64), |(lo, hi), v| (lo.min(v), hi.max(v)));
    let plot = Plot::new(chart_area, min as f64, max as f64, 3, false);
    let weeks = points.len().max(1);
    let x_of = |week: usize| plot.x + (week as f32 + 0.5) * plot.w / weeks as f32;
    let line = |values: &[i64]| -> Vec<[f32; 2]> {
        let raw: Vec<[f32; 2]> = values.iter().enumerate().map(|(week, v)| [x_of(week), plot.y_of(*v as f64)]).collect();
        monotone(&raw, 6)
    };
    let mut marks = Shape::new();
    for values in &background {
        marks = marks.stroke(line(values), 1.2, primary().alpha(0.18));
    }
    let focus_line = line(&points);
    let zero = plot.y_of(0.0);
    marks = gradient_area(marks, &focus_line, zero, (plot.y, plot.y + plot.h), tint, (0.3, 0.02));
    marks = marks.stroke(focus_line, 2.5, tint);
    marks = marks.line([plot.x, zero], [plot.x + plot.w, zero], 1.0, LineCap::Butt, separator_strong());
    if let Some(week) = hovered(s, &entry.id).filter(|week| *week < points.len()) {
        // RuleMark plus a `symbolSize(60)` PointMark: 60 pt² of circle.
        let (x, y) = (x_of(week), plot.y_of(points[week] as f64));
        let radius = (60.0 / std::f32::consts::PI).sqrt();
        marks = marks
            .line([x, plot.y], [x, plot.y + plot.h], 1.0, LineCap::Butt, primary().alpha(0.15))
            .rounded_rect([x - radius, y - radius, radius * 2.0, radius * 2.0], radius, tint);
    }

    let this_week = s.home.clock.today() - weekday(s.home.clock.today()) as i64;
    let stride = (weeks as f32 / 6.0).round().max(1.0) as usize;
    let x_labels = (0..weeks)
        .filter(|week| week % stride == 0)
        .map(|week| (x_of(week), month_day(this_week - (weeks - 1 - week) as i64 * 7), false))
        .collect();
    let (start, width) = (plot.x, plot.w);
    column.child(hover_target(plot.frame(chart_area, marks, false, x_labels), &entry.id, move |x, _| {
        band(x, start, width, weeks)
    }))
}

fn project_tint(project: &CoreProjectRecord) -> rune::Color {
    project
        .accent_color
        .as_deref()
        .map(|value| value.trim_start_matches('#'))
        .filter(|value| value.len() == 6)
        .and_then(|value| u32::from_str_radix(value, 16).ok())
        .map_or(accent(), theme::color)
}

fn scope_chip(s: &AppState, project: Option<&CoreProjectRecord>, title: String, selected: bool) -> El {
    let id = project.map(|project| project.id.clone());
    let mut chip = button_content(format!("home-growth-scope-{}", id.as_deref().unwrap_or("all")), &title)
        .checked(selected)
        .h(24.0)
        .px(spacing::SMALL + 2.0)
        .center_y()
        .gap(6.0)
        .radius(12.0)
        .fill(primary().alpha(if selected { 0.14 } else { 0.05 }))
        .border(1.0, primary().alpha(if selected { 0.18 } else { 0.0 }));
    if let Some(project) = project {
        chip = chip.child(project_mark(s, project, 16.0));
    }
    chip.child(label(title, 12.0, 500.0, if selected { primary() } else { secondary() }).nowrap())
        .on_press(move |s: &mut AppState| s.home.grid.growth_focus = id.clone())
}

// MARK: - Agent share

/// `AgentShareWidgetContent`: a ring of agent commits with the leader in the middle, a legend,
/// and at Large the lines each agent wrote.
pub(super) fn share(s: &AppState, entry: &Entry, activity: &Activity, size: Size, area: [f32; 2]) -> El {
    let slices: Vec<(AgentKind, usize)> = all_agent_descriptors()
        .into_iter()
        .map(|descriptor| descriptor.kind)
        .filter_map(|agent| {
            let count = activity.share.get(agent.display_name()).copied().unwrap_or(0);
            (count > 0).then_some((agent, count))
        })
        .collect();
    if slices.is_empty() {
        return all_clear(s, "No agent commits in this window.");
    }
    let agents: usize = slices.iter().map(|slice| slice.1).sum();
    let all: usize = activity.share.values().sum();
    let percent = |count: usize, of: usize| (count as f64 / of.max(1) as f64 * 100.0).round() as usize;
    // The hovered agent, else the busiest one, fills the hole.
    let selected = hovered(s, &entry.id).filter(|index| *index < slices.len());
    let featured = selected
        .map(|index| slices[index])
        .unwrap_or_else(|| slices.iter().max_by_key(|slice| slice.1).copied().unwrap_or(slices[0]));
    let counts: Vec<usize> = slices.iter().map(|slice| slice.1).collect();

    let ring = |diameter: f32| {
        let r_out = diameter / 2.0;
        let r_in = r_out * 0.75;
        let r_mid = (r_out + r_in) / 2.0;
        let gap = 3.0 / r_mid;
        // Annulus sectors as triangles: shared edges, so no seams between steps.
        let mut shape = Shape::new();
        let mut start = -std::f32::consts::FRAC_PI_2;
        let point = |radius: f32, angle: f32| [r_out + radius * angle.cos(), r_out + radius * angle.sin()];
        for (index, &(agent, count)) in slices.iter().enumerate() {
            let sweep = count as f32 / agents as f32 * std::f32::consts::TAU;
            let (a0, a1) = (start + gap / 2.0, start + sweep - gap / 2.0);
            let steps = ((a1 - a0).abs() / 0.03).ceil().max(1.0) as usize;
            let mut points = Vec::with_capacity(steps * 6);
            for i in 0..steps {
                let (p, q) = (a0 + (a1 - a0) * i as f32 / steps as f32, a0 + (a1 - a0) * (i + 1) as f32 / steps as f32);
                let (op, oq, iq, ip) = (point(r_out, p), point(r_out, q), point(r_in, q), point(r_in, p));
                points.extend([op, oq, iq, op, iq, ip]);
            }
            let dimmed = selected.is_some_and(|picked| picked != index);
            shape = shape.triangles(points, [agent_color(agent).alpha(if dimmed { 0.35 } else { 1.0 })]);
            start += sweep;
        }
        let hole = r_in * 2.0 - 8.0;
        let counts = counts.clone();
        hover_target(el(), &entry.id, move |x, y| slice_at(&counts, x - r_out, y - r_out))
            .size(diameter, diameter)
            .child(rune::canvas(shape).pin(Some(0.0), Some(0.0), None, None).size(diameter, diameter))
            .child(
                col()
                    .pin(Some((diameter - hole) / 2.0), Some(0.0), None, Some(0.0))
                    .w(hole)
                    .center()
                    .gap(3.0)
                    .child(logo(s, featured.0, 16.0))
                    .child(
                        rune::text(format!("{}%", percent(featured.1, agents)))
                            .font(rounded(18.0, 700.0))
                            .color(primary()),
                    )
                    .child(label(featured.0.display_name(), 11.0, 400.0, tertiary()).truncate()),
            )
    };
    let legend = |rows: &[(AgentKind, usize)]| {
        let mut list = col().grow(1.0).min_w(0.0).gap(6.0);
        for &(agent, count) in rows {
            list = list.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(spacing::SMALL)
                    .child(logo(s, agent, 15.0))
                    .child(label(agent.display_name(), 12.0, 400.0, primary()).min_w(0.0).truncate())
                    .child(el().grow(1.0).min_w(spacing::SMALL))
                    .child(label(count.to_string(), 12.0, 400.0, tertiary()))
                    .child(label(format!("{}%", percent(count, agents)), 12.0, 600.0, primary()).w(38.0).align(rune::Align::End))
                    .child(el().size(7.0, 7.0).radius(3.5).fill(agent_color(agent))),
            );
        }
        list.child(el().w_full().h(1.0).fill(separator()))
            .child(label(
                format!("{agents} of {all} commits by agents · {}%", percent(agents, all)),
                11.0,
                400.0,
                tertiary(),
            ).truncate())
    };
    match size {
        Size::Small => col().size(area[0], area[1]).center().child(ring(area[0].min(area[1]))),
        Size::Large => {
            let mut table = col().w_full().gap(4.0);
            for &(agent, count) in &slices {
                let (add, del) = activity.share_lines.get(agent.display_name()).copied().unwrap_or((0, 0));
                table = table.child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(spacing::SMALL)
                        .child(label(agent.display_name(), 12.0, 500.0, secondary()).w(90.0).truncate())
                        .child(label(format!("{count} commits"), 11.0, 400.0, tertiary()))
                        .child(el().grow(1.0))
                        .child(rune::text(format!("+{}", compact(add))).font(mono(11.0, 500.0)).color(color(dark::diff::ADDED)))
                        .child(rune::text(format!("−{}", compact(del))).font(mono(11.0, 500.0)).color(color(dark::diff::REMOVED))),
                );
            }
            let table_h = slices.len() as f32 * 18.0;
            let top_h = area[1] - table_h - 2.0 * spacing::MEDIUM - 1.0;
            col()
                .size(area[0], area[1])
                .gap(spacing::MEDIUM)
                .child(
                    row()
                        .w_full()
                        .h(top_h)
                        .center_y()
                        .gap(spacing::X_LARGE)
                        .child(ring(top_h.min(150.0).min(area[0] * 0.4)))
                        .child(legend(&slices)),
                )
                .child(el().w_full().h(1.0).fill(separator().alpha(0.5)))
                .child(table)
        }
        _ => row()
            .size(area[0], area[1])
            .center_y()
            .gap(spacing::X_LARGE)
            .child(ring(area[1].min(area[0] * 0.45)))
            .child(legend(&slices)),
    }
}

/// `chartAngleSelection`: the slice at the angle of `(dx, dy)` from the ring's centre, anywhere
/// over the chart, with slices running clockwise from 12 o'clock.
fn slice_at(counts: &[usize], dx: f32, dy: f32) -> Option<usize> {
    let total: usize = counts.iter().sum();
    let angle = dy.atan2(dx) + std::f32::consts::FRAC_PI_2;
    let target = angle.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * total as f32;
    let mut running = 0.0;
    counts.iter().position(|count| {
        running += *count as f32;
        target < running
    })
}

// MARK: - Busiest hours

/// `BusiestHoursWidgetContent`: a dot matrix of commits by weekday and hour.
pub(super) fn hours(s: &AppState, activity: &Activity, area: [f32; 2]) -> El {
    const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let grid = &activity.hours;
    let total: usize = grid.iter().flatten().sum();
    if total == 0 {
        return all_clear(s, "No commits in this window.");
    }
    let peak = grid.iter().flatten().copied().max().unwrap_or(1).max(1);
    let (mut best_day, mut best_hour) = (0, 0);
    for day in 0..7 {
        for hour in 0..24 {
            if grid[day][hour] > grid[best_day][best_hour] {
                (best_day, best_hour) = (day, hour);
            }
        }
    }
    let evening: usize = grid.iter().map(|hours| hours[20..].iter().sum::<usize>()).sum();
    let header = row()
        .w_full()
        .child(label(format!("{}% after 8 pm", (evening as f64 / total as f64 * 100.0).round()), 11.0, 400.0, tertiary()))
        .child(el().grow(1.0))
        .child(label(format!("Peak {} {best_hour}:00", DAYS[best_day]), 11.0, 600.0, accent()));
    let pitch = ((area[0] - 12.0) / 24.0).min((area[1] - 15.0 - 4.0 - 10.0) / 7.0);
    let mut matrix = col();
    for (day, hours) in grid.iter().enumerate() {
        let mut line = row().h(pitch).child(row().w(12.0).h(pitch).center_y().child(label(&DAYS[day][..1], 8.0, 500.0, tertiary())));
        for &count in hours {
            let level = count as f32 / peak as f32;
            let (ink, scale) = if count == 0 {
                (primary().alpha(0.06), 0.4)
            } else {
                (accent().alpha(0.25 + 0.75 * level), 0.45 + 0.4 * level)
            };
            let dot = pitch * scale;
            line = line.child(el().size(pitch, pitch).center().child(el().size(dot, dot).radius(dot / 2.0).fill(ink)));
        }
        matrix = matrix.child(line);
    }
    let mut axis = row().h(10.0).child(el().w(12.0));
    for hour in 0..24 {
        axis = axis.child(
            el().w(pitch)
                .h(10.0)
                .child(label(if hour % 6 == 0 { hour.to_string() } else { String::new() }, 7.0, 500.0, tertiary()).nowrap()),
        );
    }
    col().size(area[0], area[1]).gap(4.0).child(header).child(matrix.child(axis))
}

// MARK: - Session queues

fn project_name<'a>(s: &'a AppState, session: &CoreSessionRecord) -> &'a str {
    session
        .project_id
        .as_deref()
        .and_then(|id| s.projects.iter().find(|project| project.id == id))
        .map_or("No project", |project| project.name.as_str())
}

fn since(session: &CoreSessionRecord) -> i64 {
    session.status_changed_at_unix_ms.unwrap_or(session.last_active_at_unix_ms) / 1000
}

/// `NeedsYouWidgetContent`.
pub(super) fn needs_you(s: &AppState, sessions: Vec<&CoreSessionRecord>, size: Size) -> El {
    if sessions.is_empty() {
        return all_clear(s, "All clear");
    }
    let waiting = color(dark::status::WAITING);
    if size == Size::Small {
        let oldest = sessions[0];
        let id = oldest.id.clone();
        return button_content("home-needs-you-oldest", "Open the oldest waiting session")
            .w_full()
            .h_full()
            .child(
                col()
                    .w_full()
                    .h_full()
                    .gap(2.0)
                    .child(el().grow(1.0))
                    .child(rune::text(sessions.len().to_string()).font(rounded(44.0, 700.0)).color(waiting))
                    .child(label(if sessions.len() == 1 { "session waiting" } else { "sessions waiting" }, 12.0, 400.0, secondary()))
                    .child(label(format!("oldest {}", compact_age(since(oldest))), 11.0, 400.0, tertiary())),
            )
            .on_press(move |s: &mut AppState| s.select(id.clone()));
    }
    let limit = if size == Size::Large { 6 } else { 3 };
    let mut list = col().w_full().gap(6.0);
    for session in sessions.into_iter().take(limit) {
        let ci = session.waiting_reason == Some(SessionWaitingReason::Ci) || s.ci_needs_you.contains(&session.id);
        let tint = if ci { color(dark::status::CRASHED) } else { waiting };
        let (glyph, reason) = match (ci, session.waiting_reason) {
            (true, _) => ("x", "CI Failing"),
            (_, Some(SessionWaitingReason::Permission)) => ("shield", "Needs Permission"),
            (_, Some(SessionWaitingReason::Question)) => ("hand", "Needs Answer"),
            (_, Some(SessionWaitingReason::PlanApproval)) => ("circle-check", "Plan Ready"),
            _ => ("hand", if session.status == Some(SessionStatus::WaitingForInput) { "Waiting for Input" } else { "Needs You" }),
        };
        let id = session.id.clone();
        list = list.child(
            button_content(format!("home-needs-you-session-{}", session.id), &session.title)
                .fill(rune::Color::TRANSPARENT)
                .w_full()
                .center_y()
                .gap(spacing::SMALL)
                .child(el().size(26.0, 26.0).center().radius(13.0).fill(tint.alpha(0.14)).child(icon(s, glyph, 12.0).pixels_tint(tint)))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(label(&session.title, 12.0, 600.0, primary()).truncate())
                        .child(
                            row()
                                .center_y()
                                .gap(4.0)
                                .child(logo(s, session.agent, 10.0))
                                .child(label(format!("{} · {reason}", project_name(s, session)), 11.0, 400.0, tertiary()).min_w(0.0).truncate()),
                        ),
                )
                .child(rune::text(compact_age(since(session))).font(rounded(11.0, 600.0)).color(tint))
                .on_press(move |s: &mut AppState| s.select(id.clone())),
        );
    }
    list
}

/// `ReviewQueueWidgetContent`.
pub(super) fn review(s: &AppState, sessions: Vec<&CoreSessionRecord>, size: Size) -> El {
    if sessions.is_empty() {
        return all_clear(s, "Nothing to review");
    }
    let limit = if size == Size::Large { 5 } else { 2 };
    let mut list = col().w_full().grow(1.0);
    for (index, session) in sessions.iter().take(limit).enumerate() {
        if index > 0 {
            list = list.child(row().w_full().child(el().w(30.0)).child(el().grow(1.0).h(1.0).fill(separator())));
        }
        let stat = s.diff_stats.get(&session.id);
        let branch = session.worktree.as_ref().map_or("main", |worktree| worktree.branch_name.as_str());
        let mut details = row()
            .w_full()
            .center_y()
            .gap(4.0)
            .child(icon(s, "git", 9.0).pixels_tint(tertiary()))
            .child(label(format!("{} · {branch}", project_name(s, session)), 11.0, 400.0, tertiary()).min_w(0.0).truncate_middle())
            .child(el().grow(1.0).min_w(4.0));
        if let Some(stat) = stat {
            details = details
                .child(rune::text(format!("+{}", thousands(stat.additions))).font(mono(11.0, 500.0)).color(color(dark::diff::ADDED)))
                .child(rune::text(format!("−{}", thousands(stat.deletions))).font(mono(11.0, 500.0)).color(color(dark::diff::REMOVED)))
                .child(label(format!("· {} files", stat.files), 11.0, 400.0, tertiary()));
        }
        let id = session.id.clone();
        list = list.child(
            button_content(format!("home-review-session-{}", session.id), &session.title)
                .fill(rune::Color::TRANSPARENT)
                .w_full()
                .py(7.0)
                .items_start()
                .gap(spacing::SMALL + 2.0)
                .child(el().size(22.0, 22.0).center().radius(6.0).fill(primary().alpha(0.06)).child(logo(s, session.agent, 16.0)))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            row()
                                .w_full()
                                .child(label(&session.title, 12.0, 600.0, primary()).min_w(0.0).truncate())
                                .child(el().grow(1.0).min_w(4.0))
                                .child(rune::text(compact_age(since(session))).font(rounded(11.0, 500.0)).color(tertiary())),
                        )
                        .child(details),
                )
                .on_press(move |s: &mut AppState| s.select(id.clone())),
        );
    }
    if size == Size::Large {
        let oldest = sessions[0];
        let id = oldest.id.clone();
        list = list.child(el().grow(1.0)).child(
            row()
                .w_full()
                .center_y()
                .child(label(format!("Oldest finished {} ago", compact_age(since(oldest))), 11.0, 400.0, tertiary()))
                .child(el().grow(1.0))
                .child(
                    button_content("home-review-oldest", "Review oldest")
                        .px(12.0)
                        .py(6.0)
                        .radius(14.0)
                        .fill(accent())
                        .child(label("Review oldest", 12.0, 600.0, rune::Color::BLACK))
                        .on_press(move |s: &mut AppState| s.select(id.clone())),
                ),
        );
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_numbers_and_ticks_match_swift_charts() {
        assert_eq!(compact(950), "950");
        assert_eq!(compact(9_500), "9.5K");
        assert_eq!(compact(27_300), "27K");
        assert_eq!(compact(-2_000), "-2K");
        assert_eq!(compact(1_250_000), "1.3M");
        // Mac capture: +3.6K / −1.6K over 14 days gives -2K, 0, 2K, 4K.
        assert_eq!(nice(-1_600.0, 3_600.0, 4), (-2_000.0, 4_000.0, 2_000.0));
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_429), (2025, 12, 7));
    }

    #[test]
    fn monotone_never_overshoots_flat_steps() {
        let curve = monotone(&[[0.0, 10.0], [1.0, 10.0], [2.0, 0.0], [3.0, 0.0]], 8);
        assert!(curve.iter().all(|p| (0.0..=10.0).contains(&p[1])));
        assert_eq!(curve.last(), Some(&[3.0, 0.0]));
    }
}

#[cfg(test)]
mod hover_tests {
    use super::{band, slice_at};

    #[test]
    fn band_maps_pointer_to_mark_index_inside_the_plot_only() {
        assert_eq!(band(9.9, 10.0, 100.0, 4), None);
        assert_eq!(band(10.0, 10.0, 100.0, 4), Some(0));
        assert_eq!(band(59.0, 10.0, 100.0, 4), Some(1));
        assert_eq!(band(109.9, 10.0, 100.0, 4), Some(3));
        assert_eq!(band(110.0, 10.0, 100.0, 4), None);
    }

    #[test]
    fn slice_at_walks_clockwise_from_twelve_o_clock() {
        // Three slices: a half (12→6), then two quarters (6→9, 9→12).
        let counts = [2, 1, 1];
        assert_eq!(slice_at(&counts, 1.0, -10.0), Some(0)); // just right of 12
        assert_eq!(slice_at(&counts, 10.0, 0.0), Some(0)); // 3 o'clock
        assert_eq!(slice_at(&counts, -5.0, 10.0), Some(1)); // about 7 o'clock
        assert_eq!(slice_at(&counts, -10.0, -1.0), Some(2)); // just above 9
        assert_eq!(slice_at(&counts, -1.0, -10.0), Some(2)); // just left of 12
    }
}
