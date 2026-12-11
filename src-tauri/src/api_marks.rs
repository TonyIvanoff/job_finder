//! The user's marks on jobs (D63): favourite, status (applied / rejected),
//! the Favourites and Archive lists, and clearing the archive. Old ads are
//! archived after each scan and at startup ([`archive_due`]).

use crate::api_runs::{HistoryItem, history_items};
use crate::commands::CmdError;
use crate::state::AppState;
use jf_engine::lock::ScanLock;
use jf_platform::constants::SCAN_LOCK_FILE;
use jf_store::Store;
use jf_store::marks::JobStatus;
use jf_store::time::to_iso;
use std::sync::{Mutex, PoisonError};
use tauri::State;

/// A database error as a command error.
fn db(e: jf_store::StoreError) -> CmdError {
    CmdError::new(e.code(), e)
}

/// The current local time.
fn local_now() -> chrono::NaiveDateTime {
    chrono::Local::now().naive_local()
}

/// Archive the ads that are due (first seen more than 90 days ago); returns
/// how many. Used after each scan and at startup.
pub fn archive_due(store: &Mutex<Store>, now: chrono::NaiveDateTime) -> Result<usize, CmdError> {
    store
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .archive_due(now)
        .map_err(db)
}

/// Parse a status from the UI: `applied`, `rejected`, or none (cleared).
pub fn parse_status(status: Option<&str>) -> Result<Option<JobStatus>, CmdError> {
    match status {
        None | Some("") => Ok(None),
        Some(s) => JobStatus::parse(s)
            .map(Some)
            .ok_or_else(|| CmdError::new("BAD_STATUS", s)),
    }
}

/// Mark or unmark a job as favourite (a favourite is never archived).
#[tauri::command]
pub fn set_favourite(state: State<'_, AppState>, job_id: String, on: bool) -> Result<(), CmdError> {
    let mut store = state.store.lock().unwrap_or_else(PoisonError::into_inner);
    store.set_favourite(&job_id, on).map_err(db)
}

/// Set (`applied` / `rejected`) or clear (`null`) a job's status.
#[tauri::command]
pub fn set_status(state: State<'_, AppState>, job_id: String, status: Option<String>) -> Result<(), CmdError> {
    let status = parse_status(status.as_deref())?;
    let mut store = state.store.lock().unwrap_or_else(PoisonError::into_inner);
    store.set_status(&job_id, status, &to_iso(local_now())).map_err(db)
}

/// The favourite jobs, in the Full history shape.
#[tauri::command]
pub fn get_favourites(state: State<'_, AppState>) -> Result<Vec<HistoryItem>, CmdError> {
    let store = state.store.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(history_items(store.favourites().map_err(db)?))
}

/// The archived jobs, in the Full history shape.
#[tauri::command]
pub fn get_archive(state: State<'_, AppState>) -> Result<Vec<HistoryItem>, CmdError> {
    let store = state.store.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(history_items(store.archive().map_err(db)?))
}

/// Delete the archived jobs for good; returns how many. Refused while a
/// scan runs (it may be saving those jobs).
#[tauri::command]
pub fn clear_archive(state: State<'_, AppState>) -> Result<usize, CmdError> {
    if state.is_scanning() || ScanLock::is_held(&state.data_dir.join(SCAN_LOCK_FILE)) {
        return Err(CmdError::new("SCAN_RUNNING", "a scan is running"));
    }
    let mut store = state.store.lock().unwrap_or_else(PoisonError::into_inner);
    store.clear_archive().map_err(db)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn statuses_from_the_ui() {
        assert_eq!(parse_status(None).unwrap(), None);
        assert_eq!(parse_status(Some("")).unwrap(), None);
        assert_eq!(parse_status(Some("applied")).unwrap(), Some(JobStatus::Applied));
        assert_eq!(parse_status(Some("rejected")).unwrap(), Some(JobStatus::Rejected));
        assert_eq!(parse_status(Some("hired")).unwrap_err().code, "BAD_STATUS");
    }

    #[test]
    fn archive_due_on_an_empty_store() {
        let store = Mutex::new(Store::open(std::path::Path::new(":memory:")).unwrap());
        assert_eq!(archive_due(&store, local_now()).unwrap(), 0);
    }
}
