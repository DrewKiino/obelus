use crate::domain::graph::GraphRow;

#[derive(Clone, Debug)]
pub struct Commit {
    pub id: String,
    pub parents: Vec<String>,
    pub title: String,
    pub author: String,
    pub time: i64,
    pub refs: Vec<String>,
    pub graph: GraphRow,
}
