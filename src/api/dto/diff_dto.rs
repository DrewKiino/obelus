use serde::{Deserialize, Serialize};

use crate::domain::diff::{DiffRequest, LineKind};
use crate::domain::ids::{FileKey, HunkKey, LineId, ViewId};
use crate::domain::status::ChangeKind;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OutlineArgs {
    pub request: DiffRequest,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RowLayout {
    #[default]
    Unified,
    Split,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RowsArgs {
    pub view: ViewId,
    pub from: u32,
    pub count: u32,
    #[serde(default)]
    pub layout: RowLayout,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeRunDto {
    pub kind: LineKind,
    pub row: u32,
    pub split_row: u32,
    pub rows: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HunkOutlineDto {
    pub key: HunkKey,
    pub row: u32,
    pub rows: u32,
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    pub context: String,
    pub split_row: u32,
    pub split_rows: u32,
    pub changes: Vec<ChangeRunDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileOutlineDto {
    pub key: FileKey,
    pub row: u32,
    pub path: String,
    pub old_path: Option<String>,
    pub change: ChangeKind,
    pub binary: bool,
    pub old_mode: Option<String>,
    pub new_mode: Option<String>,
    pub additions: u32,
    pub deletions: u32,
    pub hunks: Vec<HunkOutlineDto>,
    pub split_row: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlineDto {
    pub view: ViewId,
    pub total_rows: u32,
    pub files: Vec<FileOutlineDto>,
    pub split_total_rows: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RowKind {
    FileHeader,
    HunkHeader,
    Line,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowDto {
    pub row: u32,
    pub kind: RowKind,
    pub file: FileKey,
    pub hunk: Option<HunkKey>,
    pub line: Option<LineId>,
    pub line_kind: Option<LineKind>,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    pub text: String,
    pub word_ranges: Vec<[u32; 2]>,
    pub split_row: u32,
}
