pub mod diff_dto;
pub mod history_dto;
pub mod repo_dto;
pub mod stage_dto;
pub mod status_dto;

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ViewErrorArgs {
    pub message: String,
    pub source: Option<String>,
    pub line: Option<u32>,
}
