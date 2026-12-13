use serde::{Deserialize, Serialize};

use crate::domain::ids::{EntryKey, SnapshotId};
use crate::domain::status::{ChangeKind, StatusEntry, StatusSnapshot};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileArgs {
    pub snapshot: SnapshotId,
    pub entries: Vec<EntryKey>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusEntryDto {
    pub key: EntryKey,
    pub path: String,
    pub old_path: Option<String>,
    pub staged: ChangeKind,
    pub unstaged: ChangeKind,
    pub untracked: bool,
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusDto {
    pub snapshot: SnapshotId,
    pub entries: Vec<StatusEntryDto>,
}

impl From<&StatusEntry> for StatusEntryDto {
    fn from(entry: &StatusEntry) -> Self {
        StatusEntryDto {
            key: entry.key,
            path: entry.path.shown(),
            old_path: entry.old_path.as_ref().map(|path| path.shown()),
            staged: entry.staged,
            unstaged: entry.unstaged,
            untracked: entry.untracked,
            additions: entry.additions,
            deletions: entry.deletions,
        }
    }
}

impl From<&StatusSnapshot> for StatusDto {
    fn from(snapshot: &StatusSnapshot) -> Self {
        StatusDto { snapshot: snapshot.id, entries: snapshot.entries.iter().map(StatusEntryDto::from).collect() }
    }
}
