use serde::{Deserialize, Serialize};
use uml::ChangedFile;

use crate::domain::build::NotRead;
use crate::domain::link::StreamState;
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

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream: Option<StreamState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub viewers: Vec<String>,
}
