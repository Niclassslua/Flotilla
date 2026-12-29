//! Settings ▸ iPhone Companion and its pairing sheet, like the Mac's
//! `CompanionSettingsPane`.

use super::settings::{form_row, note, section, switch};
use super::*;
use flotilla_companion::host::{Handy, Host, Pairing, Status, View};
use flotilla_companion::PairedDevice;
use flotilla_core::present::sidebar::relative_activity;
use std::{sync::Arc, time::Duration};
use rune::Tx;

const QR_SIZE: f32 = 260.0;
/// White around the code, which scanners need.
const QUIET: f32 = 16.0;

#[derive(Default)]
pub(crate) struct CompanionUi {
    generation: u64,
    /// The latest state while the pane or the sheet shows it.
    view: View,
    pub sheet: bool,
    copied: bool,
    remove: Option<String>,
}

fn host(s: &AppState) -> Option<Arc<Host>> {
    s.service.companion.clone()
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |now| now.as_millis() as i64)
}

pub(crate) fn poll(s: &mut AppState, tx: &mut Tx) -> bool {
    let Some(host) = host(s) else { return false };
    if s.companion.sheet && s.companion.view.pairing.is_some() {
        // The countdown.
        tx.wake_after(Duration::from_millis(500));
    }
    let generation = host.generation();
    if generation == s.companion.generation {
        return s.companion.sheet;
    }
    s.companion.generation = generation;
    s.companion.view = host.view();
    true
}

/// Opening the pane asks Handy, which may ask the person at the computer.
pub(super) fn shown(s: &mut AppState) {
    s.companion.remove = None;
    if let Some(host) = host(s) {
        host.check_handy();
    }
}

/// Also turns the link on, for the onboarding's Pair button.
pub(super) fn open_sheet(s: &mut AppState, tx: &mut Tx) {
    let Some(host) = host(s) else { return };
    host.set_enabled(true);
    host.begin_pairing();
    s.companion.view = host.view();
    s.companion.copied = false;
    s.companion.sheet = true;
    tx.focus("companion-done", true);
}

pub(crate) fn close_sheet(s: &mut AppState, tx: &mut Tx) {
    s.companion.sheet = false;
    if let Some(host) = host(s) {
        host.cancel_pairing();
    }
    tx.focus(if s.onboarding.is_open() { "onboarding-pair" } else { "CompanionSettings.Pair" }, true);
}

fn value(content: impl Into<String>) -> El {
    text(content).font(theme::CAPTION).color(color(dark::text::SECONDARY)).selectable(true).wrap()
}

fn problem(message: &str) -> El {
    note(message).color(color(dark::status::CRASHED))
}

pub(super) fn pane(s: &AppState, page: El) -> El {
    let ui = &s.companion;
    let view = &ui.view;
    let unavailable = s.service.companion.is_none();
    let enabled = view.status != Status::Off;
    let listening = matches!(view.status, Status::Listening(_));
    let status = match &view.status {
        Status::Off => caption("Off"),
        Status::Listening(port) => {
            caption(format!("Listening on port {port} · {} connected", view.connected.len())).color(color(dark::status::WORKING))
        }
        Status::Failed(message) => caption(message).color(color(dark::status::CRASHED)).wrap(),
    };
    let mut link = vec![
        form_row(
            "Allow iPhone companion",
            switch("CompanionSettings.Enabled", "Allow iPhone companion", enabled, unavailable).on_press(move |s: &mut AppState| {
                if let Some(host) = host(s) {
                    host.set_enabled(!enabled);
                }
            }),
        ),
        form_row("Status", status),
    ];
    link.extend([&view.error, &view.bridge_error].into_iter().flatten().map(|message| problem(message)));
    link.push(note("While Flotilla runs, paired iPhones can watch and control your sessions over your local network or Tailscale. Everything is end-to-end encrypted."));
    link.push(note("Codex, OpenCode and Antigravity sessions started before this was turned on need a restart before the iPhone can answer their dialogs."));

    let addresses = |list: &[String]| if list.is_empty() { "Not connected".to_owned() } else { list.join(", ") };
    let tailscale = col().items_end().child(value(addresses(&view.tailscale))).children(view.tailscale_name.as_deref().map(value));

    let devices = if view.devices.is_empty() {
        vec![note("No iPhones paired yet.")]
    } else {
        view.devices.iter().map(|device| device_row(s, device)).collect()
    };

    let check = button("companion-handy-check", "Check Connection")
        .disabled(unavailable || view.handy == Some(Handy::Checking))
        .on_press(|s: &mut AppState| {
            if let Some(host) = host(s) {
                host.check_handy();
            }
        });
    let handy = match &view.handy {
        Some(Handy::Connected(_)) => caption("Connected & Ready").color(color(dark::status::WORKING)),
        Some(Handy::Disconnected(_)) => caption("Not Connected").color(color(dark::status::CRASHED)),
        _ => caption("Checking…"),
    };
    let mut speech = vec![form_row("Status", row().center_y().gap(spacing::SMALL).child(handy).child(check))];
    match &view.handy {
        Some(Handy::Connected(Some(model))) if !model.is_empty() => speech.push(form_row("Model", value(model))),
        Some(Handy::Disconnected(reason)) => speech.push(problem(reason)),
        _ => {}
    }
    speech.push(note("Paired iPhones can dictate prompts into your sessions using Handy on this computer. Audio travels over the encrypted connection, is transcribed locally and is never stored."));

    page.child(section(s, "iPhone Companion", "smartphone", link))
        .child(section(
            s,
            "Pairing",
            "scan",
            vec![
                form_row(
                    "New iPhone",
                    button("CompanionSettings.Pair", "Pair iPhone…").disabled(!listening).on_press_tx(open_sheet),
                ),
                note("Open Flotilla on your iPhone and scan the code. Each code works once and expires after five minutes."),
            ],
        ))
        .child(section(
            s,
            "Reachable at",
            "network",
            vec![form_row("Local network", value(addresses(&view.lan))), form_row("Tailscale", tailscale)],
        ))
        .child(section(s, "Paired iPhones", "smartphone", devices))
        .child(section(s, "Speech to Text (Handy)", "signal", speech))
}

fn device_row(s: &AppState, device: &PairedDevice) -> El {
    let ui = &s.companion;
    if ui.remove.as_ref() == Some(&device.id) {
        let id = device.id.clone();
        return col()
            .w_full()
            .gap(spacing::SMALL)
            .px(spacing::MEDIUM)
            .py(spacing::SMALL)
            .child(text(format!("Remove “{}”?", device.name)))
            .child(caption("The iPhone is disconnected and can't reconnect until it's paired again.").wrap())
            .child(
                row()
                    .gap(spacing::SMALL)
                    .child(button("companion-remove-cancel", "Cancel").on_press(|s: &mut AppState| s.companion.remove = None))
                    .child(button("companion-remove-confirm", "Remove").color(color(dark::status::CRASHED)).on_press(
                        move |s: &mut AppState| {
                            s.companion.remove = None;
                            if let Some(host) = host(s) {
                                host.revoke(&id);
                            }
                        },
                    )),
            );
    }
    let ago = |since: i64| match relative_activity(since, now_ms()).as_str() {
        "now" => "just now".into(),
        time => format!("{time} ago"),
    };
    let mut detail = format!("Paired {}", ago(device.paired_at));
    if let Some(seen) = device.last_seen {
        detail += &format!(" · last seen {}", ago(seen));
    }
    let id = device.id.clone();
    let connected = ui.view.connected.contains(&device.id);
    row()
        .w_full()
        .center_y()
        .gap(spacing::MEDIUM)
        .px(spacing::MEDIUM)
        .py(spacing::SMALL)
        .child(icon(s, "smartphone", 16.0))
        .child(col().grow(1.0).min_w(0.0).child(text(&device.name).truncate()).child(caption(detail)))
        .children(connected.then(|| caption("Connected").color(color(dark::status::WORKING))))
        .child(
            button(format!("companion-remove-{}", device.id), "Remove…")
                .on_press(move |s: &mut AppState| s.companion.remove = Some(id.clone())),
        )
}

/// The code as black squares on white, whatever the theme: scanners need it.
fn qr_code(link: &str) -> Option<El> {
    let code = qrcode::QrCode::with_error_correction_level(link, qrcode::EcLevel::M).ok()?;
    let width = code.width();
    let modules = code.to_colors();
    let unit = QR_SIZE / width as f32;
    let mut shape = rune::Shape::new();
    for (y, line) in modules.chunks(width).enumerate() {
        let mut x = 0;
        while x < width {
            let length = line[x..].iter().take_while(|module| **module == qrcode::Color::Dark).count();
            if length > 0 {
                let rect = [x as f32 * unit, y as f32 * unit, length as f32 * unit, unit];
                shape = shape.rect(rect, rune::Color::BLACK);
            }
            x += length.max(1);
        }
    }
    Some(
        row()
            .key("companion-qr")
            .label("Pairing QR code")
            .padding(QUIET)
            .radius(12.0)
            .fill(rune::Color::WHITE)
            .child(rune::canvas(shape).size(QR_SIZE, QR_SIZE)),
    )
}

pub(super) fn sheet(s: &AppState) -> El {
    let view = &s.companion.view;
    let done = button("companion-done", "Done").on_press_tx(close_sheet);
    let title = |value: &str| text(value).font(rune::TextStyle::new(20.0, 600.0).family(theme::BODY.family));
    let centered = |value: String| caption(value).wrap().align(rune::Align::Center);
    let panel = col()
        .key("companion-pairing")
        .label("Pair an iPhone")
        .role("dialog")
        .w(420.0)
        .padding(spacing::X_LARGE)
        .gap(spacing::LARGE)
        .items_center()
        .fill(color(dark::surfaces::PANEL))
        .radius(radii::LARGE)
        .border(borders::THIN, color(dark::stroke::SUBTLE));
    if let Some(device) = &view.recently_paired {
        return panel
            .child(icon(s, "circle-check", 48.0).pixels_tint(color(dark::status::WORKING)))
            .child(title("iPhone paired"))
            .child(centered(format!("{} is ready to use with this computer.", device.name)))
            .child(done);
    }
    let show = |label: &str| {
        button("companion-new-code", label).on_press(|s: &mut AppState| {
            s.companion.copied = false;
            if let Some(host) = host(s) {
                host.begin_pairing();
            }
        })
    };
    let Some(pairing) = &view.pairing else {
        let (heading, message) = match (&view.status, &view.error) {
            (Status::Failed(message), _) => ("Pairing isn't available", message.clone()),
            _ => ("Code Expired", "Show a new code to pair an iPhone.".into()),
        };
        return panel
            .child(title(heading))
            .child(centered(message))
            .child(row().gap(spacing::SMALL).child(show("Show New Code")).child(done));
    };
    let Pairing { link, expires_at, has_lan, has_tailscale, .. } = pairing;
    let left = (expires_at - now_ms()).max(0) / 1000;
    let path = |included: bool, yes: &str, no: &str| {
        row()
            .center_y()
            .gap(spacing::X_SMALL)
            .child(icon(s, if included { "circle-check" } else { "circle-minus" }, 13.0))
            .child(caption(if included { yes } else { no }))
    };
    let copy = link.clone();
    panel
        .child(title("Pair an iPhone"))
        .child(centered("In Flotilla on your iPhone, tap Pair a Mac and scan this code.".into()))
        .children(qr_code(link))
        .child(caption(format!("Expires in {}:{:02}", left / 60, left % 60)).font(theme::MONO_CAPTION))
        .child(
            col()
                .gap(spacing::X_SMALL)
                .child(path(*has_lan, "Local network: included", "Local network: this computer has no LAN address"))
                .child(path(*has_tailscale, "Tailscale: included", "Tailscale: not connected on this computer")),
        )
        .child(
            row()
                .gap(spacing::SMALL)
                .child(
                    button("companion-copy", if s.companion.copied { "Copied" } else { "Copy Pairing Link" }).on_press_tx(
                        move |s: &mut AppState, tx| {
                            tx.copy(copy.clone());
                            s.companion.copied = true;
                        },
                    ),
                )
                .child(done),
        )
}
