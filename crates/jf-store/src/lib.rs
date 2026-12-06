//! # jf-store
//!
//! SQLite persistence (spec §2.3): `jobs.db` in WAL mode, a migration runner
//! keyed on `PRAGMA user_version` (additive schema changes only) and the
//! repositories for jobs, runs and results.
