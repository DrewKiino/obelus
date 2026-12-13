use crate::api::dto::history_dto::{CommitDto, HistoryArgs, HistoryDto};
use crate::common::error::AppError;
use crate::service::history_service;
use crate::state::AppState;

pub fn history(state: &AppState, args: HistoryArgs) -> Result<HistoryDto, AppError> {
    let (total, commits) = history_service::history(state, args.from, args.count)?;
    Ok(HistoryDto { total, commits: commits.iter().map(CommitDto::from).collect() })
}
