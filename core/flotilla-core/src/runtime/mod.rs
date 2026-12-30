//! Process execution, PATH lookup, and tmux control.
//! See `docs/rust-core.md`.

pub mod command;
pub mod path;
mod spawn;
pub mod terminal_stream;
pub mod tmux;
#[cfg(test)]
mod tmux_tests;

pub use command::{run_command, CommandCancelToken, CommandError, CommandOutput, CommandSpec};
pub use path::{augmented_path, augmented_path_with_home, locate_executable};
pub use terminal_stream::{CoreTerminalStream, TerminalStreamError, TerminalStreamSink};
pub use tmux::*;
