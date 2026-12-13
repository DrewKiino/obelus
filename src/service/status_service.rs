use crate::common::error::AppError;
use crate::domain::ids::{EntryKey, SnapshotId};
use crate::domain::status::StatusSnapshot;
use crate::state::AppState;

const LANE: &str = "S1";

pub fn read_status(_state: &AppState) -> Result<StatusSnapshot, AppError> {
    Err(AppError::NotBuilt { command: "status", lane: LANE })
}

pub fn stage_files(_state: &AppState, _snapshot: SnapshotId, _entries: &[EntryKey]) -> Result<(), AppError> {
    Err(AppError::NotBuilt { command: "stage_file", lane: LANE })
}

pub fn unstage_files(_state: &AppState, _snapshot: SnapshotId, _entries: &[EntryKey]) -> Result<(), AppError> {
    Err(AppError::NotBuilt { command: "unstage_file", lane: LANE })
}
