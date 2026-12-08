use super::*;
use home::screenshots::{for_session, RawShot};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(crate) struct ScreenshotPanel {
    session: Option<String>,
    shots: Option<Vec<Image>>,
    preview: Option<Image>,
    /// Mac `ImageZoomController`: `None` is fitted; otherwise zoom relative to actual pixels.
    zoom: Option<f32>,
    /// The preview viewport's size and backing scale, from layout.
    viewport: [f32; 3],
    worker: Option<mpsc::Receiver<Vec<RawShot>>>,
    refresh_at: Option<Instant>,
}

impl ScreenshotPanel {
    pub(crate) fn close_preview(&mut self) {
        self.preview = None;
        self.zoom = None;
    }

    /// The image's size in points at 100 % (actual pixels).
    fn actual_size(&self) -> Option<[f32; 2]> {
        let [w, h] = self.preview.as_ref()?.size()?;
        let scale = self.viewport[2].max(1.0);
        Some([w as f32 / scale, h as f32 / scale])
    }

    fn fit_zoom(&self) -> f32 {
        let [vw, vh, _] = self.viewport;
        self.actual_size().map_or(1.0, |actual| fit_zoom(actual, [vw, vh]))
    }

    fn current_zoom(&self) -> f32 {
        self.zoom.unwrap_or_else(|| self.fit_zoom())
    }

    pub(crate) fn preview_open(&self) -> bool {
        self.preview.is_some()
    }

    /// Mac `ZoomableImageView` bounds: half the smaller of fit and actual, up to 8× the larger.
    fn set_zoom(&mut self, zoom: f32) {
        self.zoom = Some(clamp_zoom(zoom, self.fit_zoom()));
    }
}

/// The zoom (relative to actual pixels) that shows the whole image in the viewport.
fn fit_zoom([w, h]: [f32; 2], [vw, vh]: [f32; 2]) -> f32 {
    if w <= 0.0 || h <= 0.0 || vw <= 0.0 || vh <= 0.0 {
        return 1.0;
    }
    (vw / w).min(vh / h)
}

fn clamp_zoom(zoom: f32, fit: f32) -> f32 {
    zoom.clamp(fit.min(1.0) * 0.5, fit.max(1.0) * 8.0)
}

#[cfg(test)]
#[test]
fn zoom_fits_the_viewport_and_stays_in_mac_bounds() {
    assert_eq!(fit_zoom([2000.0, 1000.0], [1000.0, 800.0]), 0.5);
    assert_eq!(fit_zoom([0.0, 0.0], [1000.0, 800.0]), 1.0);
    assert_eq!(clamp_zoom(0.1, 0.5), 0.25);
    assert_eq!(clamp_zoom(20.0, 0.5), 8.0);
    assert_eq!(clamp_zoom(1.25, 0.5), 1.25);
}

fn zoom_key(s: &mut AppState, event: &rune::KeyEvent) -> bool {
    let shots = &mut s.screenshots;
    let bound = |bind: &str| rune::Keybind::new(bind).matches(event);
    if bound("mod+=") || bound("mod+shift+=") {
        shots.set_zoom(shots.current_zoom() * 1.25);
    } else if bound("mod+-") {
        shots.set_zoom(shots.current_zoom() / 1.25);
    } else if bound("mod+0") {
        shots.zoom = Some(1.0);
    } else if bound("mod+9") {
        shots.zoom = None;
    } else {
        return false;
    }
    true
}

pub(super) fn toggle(s: &mut AppState, id: &str, tx: &mut crate::Tx) {
    if s.screenshots.session.as_deref() == Some(id) {
        s.screenshots = ScreenshotPanel::default();
        tx.focus("session-screenshots", true);
    } else {
        s.screenshots = ScreenshotPanel {
            session: Some(id.to_owned()),
            ..Default::default()
        };
        s.inspector_open = false;
        poll(s);
        tx.focus("screenshots-close", true);
    }
}

pub(crate) fn poll(s: &mut AppState) -> bool {
    let Some(id) = s.screenshots.session.clone() else {
        return false;
    };
    if s.selected.as_deref() != Some(id.as_str())
        || s.inspector_open
        || s.presentation != shell::Presentation::Focus
    {
        s.screenshots = ScreenshotPanel::default();
        return true;
    }
    let panel = &mut s.screenshots;
    if let Some(worker) = &panel.worker {
        let shots = match worker.try_recv() {
            Ok(shots) => shots,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => Vec::new(),
        };
        panel.worker = None;
        panel.refresh_at = Some(Instant::now() + Duration::from_secs(5));
        panel.shots = Some(s.assets.as_ref().map_or_else(Vec::new, |assets| {
            shots
                .into_iter()
                .map(|shot| assets.cache.load(shot.bytes))
                .collect()
        }));
        return true;
    }
    if panel.refresh_at.is_some_and(|at| Instant::now() < at) {
        return false;
    }
    let Some(session) = s.sessions.iter().find(|row| row.id == id).cloned() else {
        return false;
    };
    let (send, receive) = mpsc::channel();
    panel.worker = Some(receive);
    std::thread::spawn(move || {
        let home = std::env::var("HOME").unwrap_or_default();
        let _ = send.send(for_session(&session, &home, 24));
    });
    false
}

pub(super) fn is_open(s: &AppState, id: &str) -> bool {
    s.screenshots.session.as_deref() == Some(id) && !s.inspector_open
}

fn picture(image: &Image) -> El {
    el().w_full()
        .h_full()
        .pixels_fit(image.pixels(), rune::SurfaceFit::Fit)
}

pub(super) fn pane(s: &AppState, id: &str) -> Option<El> {
    if !is_open(s, id) {
        return None;
    }
    let id = id.to_owned();
    let mut list = col().w_full().gap(spacing::SMALL);
    match &s.screenshots.shots {
        None => list = list.child(caption("Loading screenshots…")),
        Some(shots) if shots.is_empty() => {
            list = list.child(caption("No agent screenshots yet.").wrap())
        }
        Some(shots) => {
            for (index, image) in shots.iter().enumerate() {
                let preview = image.clone();
                list = list.child(
                    button_content(
                        format!("session-shot-{index}"),
                        &format!("Open screenshot {}", index + 1),
                    )
                    .w_full()
                    .h(132.0)
                    .center()
                    .child(picture(image))
                    .on_press_tx(move |s: &mut AppState, tx| {
                        s.remember_overlay_focus(tx);
                        s.screenshots.preview = Some(preview.clone());
                        s.screenshots.zoom = None;
                        tx.focus("screenshot-preview-close", true);
                    }),
                );
            }
        }
    }
    Some(
        col()
            .key("session-screenshot-panel")
            .w(238.0)
            .shrink()
            .min_w(160.0)
            .min_h(0.0)
            .h_full()
            .fill(color(dark::surfaces::PANEL))
            .border_sides(
                [0.0, 0.0, 0.0, borders::HAIRLINE],
                color(dark::stroke::SUBTLE),
            )
            .padding(spacing::MEDIUM)
            .gap(spacing::MEDIUM)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .justify_between()
                    .child(home::heading("Screenshots", 15.0))
                    .child(
                        icon_button(s, "screenshots-close", "Close screenshots", "x")
                            .on_press_tx(move |s: &mut AppState, tx| toggle(s, &id, tx)),
                    ),
            )
            .child(
                col()
                    .grow(1.0)
                    .min_h(0.0)
                    .child(list)
                    .scroll(rune::ScrollSpec::default()),
            ),
    )
}

fn zoom_controls(s: &AppState) -> El {
    let shots = &s.screenshots;
    let percent = format!("{}%", (shots.current_zoom() * 100.0).round());
    row()
        .key("screenshot-zoom")
        .center_y()
        .gap(spacing::X_SMALL)
        .child(
            icon_button(s, "screenshot-zoom-out", "Zoom out (⌘−)", "minus")
                .on_press(|s: &mut AppState| { let z = s.screenshots.current_zoom(); s.screenshots.set_zoom(z / 1.25) }),
        )
        .child(caption(&percent).label(&format!("Zoom {percent}")).font(theme::MONO_CAPTION).w(44.0))
        .child(
            icon_button(s, "screenshot-zoom-in", "Zoom in (⌘+)", "plus")
                .on_press(|s: &mut AppState| { let z = s.screenshots.current_zoom(); s.screenshots.set_zoom(z * 1.25) }),
        )
        .child(button("screenshot-zoom-fit", "Fit").help("Fit (⌘9)").disabled(shots.zoom.is_none()).on_press(|s: &mut AppState| s.screenshots.zoom = None))
        .child(button("screenshot-zoom-actual", "100%").help("Actual pixels (⌘0)").disabled(shots.zoom == Some(1.0)).on_press(|s: &mut AppState| s.screenshots.zoom = Some(1.0)))
}

pub(super) fn preview(s: &AppState) -> El {
    let shots = &s.screenshots;
    let image = shots.preview.as_ref().unwrap();
    let canvas = match (shots.zoom, shots.actual_size()) {
        (Some(zoom), Some([w, h])) => col()
            .key("screenshot-preview-canvas")
            .w_full()
            .h_full()
            .scroll(rune::ScrollSpec::default())
            .scroll_x()
            .child(el().w(w * zoom).h(h * zoom).pixels_fit(image.pixels(), rune::SurfaceFit::Fill)),
        _ => picture(image),
    };
    col()
        .key("screenshot-preview")
        .role("dialog")
        .w_frac(0.85)
        .h_frac(0.85)
        .max_w(1120.0)
        .padding(spacing::LARGE)
        .gap(spacing::MEDIUM)
        .radius(radii::LARGE)
        .fill(color(dark::surfaces::ELEVATED))
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(home::heading("Agent screenshot", 17.0))
                .child(el().grow(1.0))
                .child(zoom_controls(s))
                .child(
                    button("screenshot-preview-close", "Close")
                        .on_press_tx(AppState::dismiss_overlay),
                ),
        )
        .child(
            el().grow(1.0)
                .min_h(0.0)
                .w_full()
                .clip_rounded(0.0)
                .on_layout_tx(|s: &mut AppState, [_, _, w, h], tx| s.screenshots.viewport = [w, h, tx.scale()])
                .child(canvas),
        )
        .on_key(|s: &mut AppState, event, _| zoom_key(s, event))
}
