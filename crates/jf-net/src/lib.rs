//! # jf-net
//!
//! Polite fetching (spec §4): a `Fetcher` trait with a `reqwest`
//! implementation, a per-host rate limiter with jitter and back-off on
//! 429/503/999, a persisted cooldown store, `robots.txt` checks and the SSRF
//! guard for custom portals.
//!
//! Time comes in through a `Clock` trait so the limiter is testable without
//! real sleeping.

pub mod clamp;
pub mod clock;
pub mod cooldown;
pub mod events;
pub mod fetch;
pub mod limiter;
pub mod retry;
pub mod robots;
pub mod ssrf;
