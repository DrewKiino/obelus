use crate::api::dto::stage_dto::{CommitArgs, CommitDoneDto, HunkArgs, LinesArgs};
use crate::api::dto::status_dto::StatusDto;
use crate::api::dto::NoArgs;
use crate::api::status::current_status;
use crate::common::error::AppError;
use crate::service::stage_service::{self, PatchAction};
use crate::service::{commit_service, discard_undo_service};
use crate::state::AppState;

pub fn hunk(state: &AppState, action: PatchAction, args: HunkArgs) -> Result<StatusDto, AppError> {
    stage_service::apply_hunk(state, action, args.view, args.hunk)?;
    current_status(state)
}

pub fn lines(state: &AppState, action: PatchAction, args: LinesArgs) -> Result<StatusDto, AppError> {
    stage_service::apply_lines(state, action, args.view, args.hunk, &args.lines)?;
    current_status(state)
}

pub fn undo_discard(state: &AppState, _args: NoArgs) -> Result<StatusDto, AppError> {
    discard_undo_service::undo_discard(state)?;
    current_status(state)
}

pub fn commit(state: &AppState, args: CommitArgs) -> Result<CommitDoneDto, AppError> {
    commit_service::commit(state, &args.title, &args.description).map(|id| CommitDoneDto { id })
}
