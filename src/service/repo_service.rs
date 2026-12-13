use crate::common::error::AppError;
use crate::domain::repo::Repo;

pub fn open(_path: &str) -> Result<Repo, AppError> {
    Err(AppError::NotBuilt { command: "open_repo", lane: "root" })
}
