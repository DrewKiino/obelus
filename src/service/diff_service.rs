use crate::common::error::AppError;
use crate::domain::diff::DiffRequest;
use crate::domain::ids::ViewId;
use crate::state::AppState;

pub fn open_view(_state: &AppState, _request: DiffRequest) -> Result<ViewId, AppError> {
    Err(AppError::NotBuilt { command: "diff_outline", lane: "S2" })
}
