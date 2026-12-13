use serde::Serialize;

use crate::domain::ids::{EntryKey, SnapshotId};
use crate::domain::repo::RepoPath;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ChangeKind {
    Unchanged,
    Added,
    Deleted,
    Modified,
    Renamed { similarity: u8 },
    Copied { similarity: u8 },
    ModeOnly,
    TypeChanged,
    Submodule,
    Conflicted,
}

#[derive(Clone, Debug)]
pub struct StatusEntry {
    pub key: EntryKey,
    pub path: RepoPath,
    pub old_path: Option<RepoPath>,
    pub staged: ChangeKind,
    pub unstaged: ChangeKind,
    pub untracked: bool,
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct StatusSnapshot {
    pub id: SnapshotId,
    pub entries: Vec<StatusEntry>,
}
