use serde::{Deserialize, Serialize};

use crate::domain::ids::{HunkKey, LineId, ViewId};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HunkArgs {
    pub view: ViewId,
    pub hunk: HunkKey,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LinesArgs {
    pub view: ViewId,
    pub hunk: HunkKey,
    pub lines: Vec<LineId>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommitArgs {
    pub title: String,
    pub description: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitDoneDto {
    pub id: String,
}
