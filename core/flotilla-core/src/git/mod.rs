//! Git parsing, commands, and worktree management.
//! See `docs/rust-core-runtime.md`.

pub mod commands;
pub mod parsers;
#[cfg(test)]
mod tests;
pub mod worktree;

pub use commands::{
    Git, GitAheadBehind, GitAttributionEntry, GitChangesSnapshot, GitCommitDetail,
    GitCommitDetailFile, GitCommitIdentity, GitError, GitFileChurnEntry, GitStatusEntry,
};
pub use parsers::*;
pub use worktree::{
    plan_checkout, sweep_worktree_trash, sweep_worktree_trash_sync, CheckoutDecision, GitWorktree,
};
