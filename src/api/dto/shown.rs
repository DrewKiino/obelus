use diff_core::sequences::ChangedFile;
use serde::Serialize;

use crate::domain::build::{DrawnFile, NotRead};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Started {
    pub id: String,
    pub folder: String,
    pub baseline: String,
    pub branch: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    pub id: String,
    pub folder: String,
    pub baseline: String,
    pub branch: String,
    pub building: bool,
    pub error: Option<String>,
    pub version: u64,
    pub drawn: bool,
    pub changed: Vec<ChangedFile>,
    pub files: Vec<DrawnFile>,
    pub not_read: Vec<NotRead>,
}
