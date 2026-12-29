//! Session orchestration: unified status funnel, lifecycle state, and core worker.

pub mod companion;
pub mod lifecycle;
pub mod status;

#[cfg(test)]
mod tests;
