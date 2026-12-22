use serde::Serialize;
use uml::ChangedFile;

use crate::domain::build::NotRead;
use crate::domain::ports::Comparison;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Started {
    pub id: String,
    pub folder: String,
    pub comparison: Comparison,
    pub compared: Option<String>,
    pub branch: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    pub id: String,
    pub folder: String,
    pub range: String,
    pub comparison: Comparison,
    pub branch: String,
    pub building: bool,
    pub error: Option<String>,
    pub version: u64,
    pub mapped: u64,
    pub drawn: bool,
    pub changed: Vec<ChangedFile>,
    pub not_read: Vec<NotRead>,
}
