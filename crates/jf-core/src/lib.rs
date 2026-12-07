//! # jf-core
//!
//! Pure domain logic for JobFinder: the config model and deep-merge, text
//! normalisation and term matching, the query/skill parser, salary
//! parse/convert, fit analysis, location/eligibility scoring, AHP weights and
//! TOPSIS evaluation.
//!
//! Invariant (CLAUDE.md "Code"): **no I/O, no clock, no globals** — time comes
//! in through a `Clock` trait and HTTP through a `Fetcher` trait, so every
//! function here is unit-testable on any OS.

pub mod config;
