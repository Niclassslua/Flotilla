//! Provider hook configuration, JSONL event parsing/tailing, and screen heuristics.

pub mod config;
pub mod events;
pub mod pi;
pub mod screen;
#[cfg(test)]
mod tests;

pub use config::*;
pub use events::*;
pub use screen::*;
