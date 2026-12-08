//! # jf-engine
//!
//! The scan pipeline (spec §5): orchestration of `jf-sources` + `jf-net` +
//! `jf-store` + `jf-core`, re-scoring without network, progress events,
//! CSV/HTML reports (spec §10) and notification text (spec §9).

pub mod i18n;
pub mod lock;
pub mod progress;
pub mod report;
pub mod rescore;
pub mod scan;
