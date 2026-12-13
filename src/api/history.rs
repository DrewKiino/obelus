use crate::api::dto::history_dto::{CommitDto, HistoryArgs};
use crate::common::error::AppError;
use crate::service::history_service;
use crate::state::AppState;

pub fn history(state: &AppState, args: HistoryArgs) -> Result<Vec<CommitDto>, AppError> {
    history_service::history(state, args.from, args.count).map(|commits| commits.iter().map(CommitDto::from).collect())
}
