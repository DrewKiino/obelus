use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::domain::ids::{FileKey, HunkKey, LineId, ViewId};
use crate::domain::repo::RepoPath;
use crate::domain::status::ChangeKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffSide {
    Staged,
    Unstaged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffContext {
    AroundChanges,
    EntireFile,
}

impl DiffContext {
    pub fn unified_flag(self) -> &'static str {
        match self {
            DiffContext::AroundChanges => "-U7",
            DiffContext::EntireFile => "-U1000000",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffRequest {
    pub side: DiffSide,
    pub context: DiffContext,
    pub ignore_whitespace: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LineKind {
    Context,
    Added,
    Deleted,
    NoNewline,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub id: LineId,
    pub kind: LineKind,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Hunk {
    pub key: HunkKey,
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    pub context: Vec<u8>,
    pub lines: Range<usize>,
}

#[derive(Clone, Debug)]
pub struct DiffFile {
    pub key: FileKey,
    pub old_path: Option<RepoPath>,
    pub new_path: Option<RepoPath>,
    pub change: ChangeKind,
    pub old_mode: Option<u32>,
    pub new_mode: Option<u32>,
    pub binary: bool,
    pub header: Vec<u8>,
    pub hunks: Vec<Hunk>,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug)]
pub struct DiffView {
    pub id: ViewId,
    pub request: DiffRequest,
    pub files: Vec<DiffFile>,
}
