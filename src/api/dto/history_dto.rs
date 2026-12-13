use serde::{Deserialize, Serialize};

use crate::domain::commit::Commit;
use crate::domain::graph::GraphRow;

const SHORT_ID_LENGTH: usize = 7;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryArgs {
    pub from: u32,
    pub count: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitDto {
    pub id: String,
    pub short_id: String,
    pub parents: Vec<String>,
    pub title: String,
    pub author: String,
    pub time: i64,
    pub refs: Vec<String>,
    pub graph: GraphRow,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryDto {
    pub total: u32,
    pub commits: Vec<CommitDto>,
}

impl From<&Commit> for CommitDto {
    fn from(commit: &Commit) -> Self {
        CommitDto {
            id: commit.id.clone(),
            short_id: commit.id.chars().take(SHORT_ID_LENGTH).collect(),
            parents: commit.parents.clone(),
            title: commit.title.clone(),
            author: commit.author.clone(),
            time: commit.time,
            refs: commit.refs.clone(),
            graph: commit.graph.clone(),
        }
    }
}
