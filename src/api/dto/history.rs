use serde::Serialize;

use crate::domain::graph::GraphRow;
use crate::domain::ports::RefName;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryCommit {
    pub id: String,
    pub parents: Vec<String>,
    pub subject: String,
    pub author: String,
    pub time: i64,
    pub refs: Vec<RefName>,
    pub graph: GraphRow,
    pub on_head: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPage<'a> {
    pub total: usize,
    pub lanes: u32,
    pub head: Option<&'a str>,
    pub branch: Option<&'a str>,
    pub upstream: Option<&'a str>,
    pub own_commits: usize,
    pub commits: &'a [HistoryCommit],
}
