//! # jf-core
//!
//! Pure domain logic for JobFinder: the config model and deep-merge, the
//! overrides store (`config.json`), text normalisation, term matching and
//! job-URL slug words, the query/skill parser, salary parse/convert, fit analysis, location/eligibility
//! scoring, AHP weights and TOPSIS evaluation.
//!
//! Invariant (CLAUDE.md "Code"): **no I/O, no clock, no globals** — time comes
//! in through a `Clock` trait and HTTP through a `Fetcher` trait, so every
//! function here is unit-testable on any OS. The one exception is the
//! overrides store: plain `std::fs` against an explicit path, no globals, no
//! clock and no I/O crates, so it stays testable on any OS too.

pub mod config;
pub mod evaluate;
pub mod fit;
pub mod job;
pub mod location;
pub mod overrides;
pub mod query;
pub mod rank;
pub mod salary;
pub mod settings;
pub mod text;
