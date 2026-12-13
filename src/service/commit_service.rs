use crate::common::error::AppError;
use crate::state::AppState;

pub fn commit(_state: &AppState, _title: &str, _description: &str) -> Result<String, AppError> {
    Err(AppError::NotBuilt { command: "commit", lane: "S1" })
}
