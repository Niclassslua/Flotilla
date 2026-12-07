//! Thin shims over the desktop's own tools: system notifications and a sleep inhibitor.
//! Both shell out so Rune needs no extra crates; a missing tool degrades to a no-op or an error.

use flotilla_core::settings::{CoreNotificationDelivery, CoreNotificationPreferences};
use std::process::{Child, Command, Stdio};

/// Mirrors the Mac `NotificationPreferences.shouldDeliver(isActive:)` gate.
pub(crate) fn should_deliver(prefs: &CoreNotificationPreferences, window_active: bool) -> bool {
    match prefs.delivery {
        CoreNotificationDelivery::Never => false,
        CoreNotificationDelivery::OnlyWhenNotActive => !window_active,
        CoreNotificationDelivery::Always => true,
    }
}

/// Fire-and-forget; title and body travel as argv, never through a shell or script source.
pub(crate) fn notify(title: &str, body: &str) {
    let mut command = if cfg!(target_os = "macos") {
        let mut c = Command::new("osascript");
        c.args([
            "-e",
            "on run argv",
            "-e",
            "display notification (item 2 of argv) with title (item 1 of argv)",
            "-e",
            "end run",
            title,
            body,
        ]);
        c
    } else {
        let mut c = Command::new("notify-send");
        c.args(["--app-name=Flotilla", title, body]);
        c
    };
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Reap on a thread so finished notifiers don't linger as zombies.
    std::thread::spawn(move || {
        let _ = command.status();
    });
}

/// Holds system sleep off while on (the display may still sleep), like the Mac toolbar toggle.
/// Off on every launch. The helper watches our pid, so it also ends if Flotilla crashes.
#[derive(Default)]
pub(crate) struct KeepAwake(Option<Child>);

impl KeepAwake {
    pub(crate) fn is_on(&self) -> bool {
        self.0.is_some()
    }

    pub(crate) fn toggle(&mut self) -> Result<(), String> {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(());
        }
        let pid = std::process::id().to_string();
        let mut command = if cfg!(target_os = "macos") {
            let mut c = Command::new("caffeinate");
            c.args(["-i", "-w", &pid]);
            c
        } else {
            let mut c = Command::new("systemd-inhibit");
            c.args([
                "--what=sleep",
                "--who=Flotilla",
                "--why=Keep Awake is on",
                "--mode=block",
                "tail",
                &format!("--pid={pid}"),
                "-f",
                "/dev/null",
            ]);
            c
        };
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| {
                if cfg!(target_os = "macos") {
                    "Keep Awake needs caffeinate.".to_owned()
                } else {
                    "Keep Awake needs systemd-inhibit (systemd-logind).".to_owned()
                }
            })?;
        // A refused inhibitor (no logind, polkit denial) exits at once.
        std::thread::sleep(std::time::Duration::from_millis(50));
        if let Ok(Some(_)) = child.try_wait() {
            return Err("The system refused to keep the computer awake.".into());
        }
        self.0 = Some(child);
        Ok(())
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        if let Some(child) = self.0.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delivery_gate_matches_mac() {
        let mut prefs = flotilla_core::settings::CoreAppSettings::default_with_worktree_dir("")
            .notifications;
        prefs.delivery = CoreNotificationDelivery::Never;
        assert!(!should_deliver(&prefs, false));
        prefs.delivery = CoreNotificationDelivery::OnlyWhenNotActive;
        assert!(should_deliver(&prefs, false));
        assert!(!should_deliver(&prefs, true));
        prefs.delivery = CoreNotificationDelivery::Always;
        assert!(should_deliver(&prefs, true));
    }
}
