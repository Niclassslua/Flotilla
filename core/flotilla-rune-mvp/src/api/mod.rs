use std::path::PathBuf;

use flotilla_core::runtime::tmux::{TmuxConfig, TmuxServerLifetime};
use flotilla_core::session::lifecycle::{SessionEngine, SessionRuntimeConfig};

pub fn open_engine() -> Result<SessionEngine, String> {
    let root = std::env::var_os("FLOTILLA_RUNE_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
                })
                .join("flotilla-rune")
        });
    std::fs::create_dir_all(&root).map_err(|e| format!("Cannot create {}: {e}", root.display()))?;
    let mut config = SessionRuntimeConfig::memory_default(&root);
    config.db_path = root.join("sessions.sqlite").to_string_lossy().into_owned();
    config.tmux = Some(TmuxConfig {
        socket_name: std::env::var("FLOTILLA_RUNE_TMUX_SOCKET")
            .unwrap_or_else(|_| "flotilla-rune".into()),
        support_dir: root.to_string_lossy().into_owned(),
        lifetime: TmuxServerLifetime::Daemon,
        fallback_if_unavailable: false,
        tmux_tmp_dir: None,
    });
    config.tmux_executable = Some("tmux".into());
    config.host_bundle_identifier = None;
    SessionEngine::open(config).map_err(|e| format!("Cannot open session storage: {e}"))
}
