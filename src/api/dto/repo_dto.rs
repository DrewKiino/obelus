use serde::{Deserialize, Serialize};

use crate::domain::repo::Repo;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenRepoArgs {
    pub path: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoDto {
    pub root: String,
    pub branch: Option<String>,
    pub head: Option<String>,
}

impl From<&Repo> for RepoDto {
    fn from(repo: &Repo) -> Self {
        RepoDto { root: repo.root.display().to_string(), branch: repo.branch.clone(), head: repo.head.clone() }
    }
}
