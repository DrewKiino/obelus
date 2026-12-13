use crate::api::dto::repo_dto::{OpenRepoArgs, RepoDto};
use crate::common::error::AppError;
use crate::service::repo_service;
use crate::state::AppState;

pub fn open_repo(state: &AppState, args: OpenRepoArgs) -> Result<RepoDto, AppError> {
    let repo = repo_service::open(&args.path)?;
    let answer = RepoDto::from(&repo);
    state.set_repo(repo);
    Ok(answer)
}
