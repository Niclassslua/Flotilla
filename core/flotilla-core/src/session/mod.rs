//! Session orchestration: unified status funnel, lifecycle state, and core worker.

pub mod lifecycle;
pub mod status;

#[cfg(test)]
mod tests;
