pub mod diff_dto;
pub mod history_dto;
pub mod repo_dto;
pub mod stage_dto;
pub mod status_dto;

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}
