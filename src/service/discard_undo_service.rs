use crate::common::error::AppError;
use crate::state::AppState;

pub fn undo_discard(_state: &AppState) -> Result<(), AppError> {
    Err(AppError::NotBuilt { command: "undo_discard", lane: "S1" })
}
