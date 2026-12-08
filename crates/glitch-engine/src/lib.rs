//! Deterministic strategy evaluation and replay.

#![forbid(unsafe_code)]

pub mod carry_v1;
pub mod catalog;
pub mod contract;
#[cfg(unix)]
pub mod forward;
pub mod hourly_paper;
pub mod ibs;
pub mod inventory;
pub mod maker_competition;
pub mod pit;
pub mod solana_paper;
