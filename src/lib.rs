//! Auauah: one page for all the Amaru Light bots on a machine.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod amaru_bot;
mod attention;
mod client;
pub mod fleet;
mod github;
pub mod metrics;
mod pulls;
pub mod safe;
pub mod settings;
pub mod triage;
mod tunnel;
pub mod web;
