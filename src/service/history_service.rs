use crate::common::error::AppError;
use crate::domain::commit::Commit;
use crate::state::AppState;

pub fn history(_state: &AppState, _from: u32, _count: u32) -> Result<Vec<Commit>, AppError> {
    Err(AppError::NotBuilt { command: "history", lane: "S3" })
}
