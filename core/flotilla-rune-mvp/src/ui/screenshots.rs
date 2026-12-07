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
    worker: Option<mpsc::Receiver<Vec<RawShot>>>,
    refresh_at: Option<Instant>,
}

impl ScreenshotPanel {
    pub(crate) fn close_preview(&mut self) {
        self.preview = None;
    }

    pub(crate) fn preview_open(&self) -> bool {
        self.preview.is_some()
    }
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

pub(super) fn preview(s: &AppState) -> El {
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
                .child(
                    button("screenshot-preview-close", "Close")
                        .on_press_tx(AppState::dismiss_overlay),
                ),
        )
        .child(
            el().grow(1.0)
                .min_h(0.0)
                .child(picture(s.screenshots.preview.as_ref().unwrap())),
        )
}
