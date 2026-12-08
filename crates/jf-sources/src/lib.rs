//! # jf-sources
//!
//! Job sources (spec §3): the built-in Lithuanian portals and remote-EU
//! boards (HTML, JSON APIs, RSS), detail-page parsing (LinkedIn blocks,
//! schema.org JSON-LD, text fallback) and user's own custom portals including
//! automatic job-link detection.
//!
//! Parsing stays pure: HTML/JSON/RSS in, `Job` listings out.

pub mod card;
pub mod detail;
pub mod html;
pub mod job;
pub mod portal;
pub mod sites;
pub mod source;
