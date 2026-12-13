use crate::api::dto::diff_dto::{OutlineArgs, OutlineDto, RowDto, RowsArgs};
use crate::common::error::AppError;
use crate::service::diff_service;
use crate::state::AppState;

pub fn diff_outline(state: &AppState, args: OutlineArgs) -> Result<OutlineDto, AppError> {
    diff_service::open_view(state, args.request)?;
    Err(AppError::NotBuilt { command: "diff_outline", lane: "S2" })
}

pub fn diff_rows(_state: &AppState, _args: RowsArgs) -> Result<Vec<RowDto>, AppError> {
    Err(AppError::NotBuilt { command: "diff_rows", lane: "S2" })
}
