use crate::api::dto::status_dto::{FileArgs, StatusDto};
use crate::api::dto::NoArgs;
use crate::common::error::AppError;
use crate::service::status_service;
use crate::state::AppState;

pub fn current_status(state: &AppState) -> Result<StatusDto, AppError> {
    status_service::read_status(state).map(|snapshot| StatusDto::from(&snapshot))
}

pub fn status(state: &AppState, _args: NoArgs) -> Result<StatusDto, AppError> {
    current_status(state)
}

pub fn stage_file(state: &AppState, args: FileArgs) -> Result<StatusDto, AppError> {
    status_service::stage_files(state, args.snapshot, &args.entries)?;
    current_status(state)
}

pub fn unstage_file(state: &AppState, args: FileArgs) -> Result<StatusDto, AppError> {
    status_service::unstage_files(state, args.snapshot, &args.entries)?;
    current_status(state)
}
