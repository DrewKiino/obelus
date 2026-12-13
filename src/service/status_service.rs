use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::os::unix::ffi::OsStringExt;
use std::path::Path;

use crate::common::error::AppError;
use crate::domain::ids::{EntryKey, SnapshotId};
use crate::domain::repo::RepoPath;
use crate::domain::status::{ChangeKind, StatusEntry, StatusSnapshot};
use crate::infra::git::{git_succeeded, run_git, GitAccess};
use crate::state::AppState;

const LITERAL_PATHSPECS: &str = "--literal-pathspecs";
const BINARY_SNIFF_BYTES: usize = 8000;
const READ_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Default)]
struct LineCounts {
    additions: u32,
    deletions: u32,
}

struct PorcelainRecord<'a> {
    fields: Vec<&'a [u8]>,
    path: &'a [u8],
    old_path: Option<&'a [u8]>,
}

fn fields(record: &[u8], count: usize) -> Option<(Vec<&[u8]>, &[u8])> {
    let mut parts = record.splitn(count + 1, |byte| *byte == b' ');
    let leading: Vec<&[u8]> = parts.by_ref().take(count).collect();
    let path = parts.next()?;
    (leading.len() == count).then_some((leading, path))
}

fn porcelain_records(output: &[u8]) -> Vec<PorcelainRecord<'_>> {
    let mut parts = output.split(|byte| *byte == 0).filter(|part| !part.is_empty());
    let mut records = Vec::new();
    while let Some(part) = parts.next() {
        let parsed = match part.first() {
            Some(b'1') => fields(part, 8).map(|(fields, path)| PorcelainRecord { fields, path, old_path: None }),
            Some(b'2') => fields(part, 9).map(|(fields, path)| PorcelainRecord { fields, path, old_path: parts.next() }),
            Some(b'u') => fields(part, 10).map(|(fields, path)| PorcelainRecord { fields, path, old_path: None }),
            Some(b'?') => part.get(2..).map(|path| PorcelainRecord { fields: vec![b"?"], path, old_path: None }),
            _ => None,
        };
        records.extend(parsed);
    }
    records
}

fn score(field: &[u8]) -> u8 {
    std::str::from_utf8(field.get(1..).unwrap_or_default()).ok().and_then(|digits| digits.parse().ok()).unwrap_or(0)
}

fn side_kind(letter: u8, is_submodule: bool, rename_score: u8) -> ChangeKind {
    match letter {
        b'.' => ChangeKind::Unchanged,
        _ if is_submodule => ChangeKind::Submodule,
        b'A' => ChangeKind::Added,
        b'D' => ChangeKind::Deleted,
        b'R' => ChangeKind::Renamed { similarity: rename_score },
        b'C' => ChangeKind::Copied { similarity: rename_score },
        b'T' => ChangeKind::TypeChanged,
        b'U' => ChangeKind::Conflicted,
        _ => ChangeKind::Modified,
    }
}

fn numstat(output: &[u8]) -> HashMap<Vec<u8>, Option<LineCounts>> {
    let mut parts = output.split(|byte| *byte == 0);
    let mut counts = HashMap::new();
    while let Some(part) = parts.next() {
        let mut columns = part.splitn(3, |byte| *byte == b'\t');
        let (Some(added), Some(deleted), Some(path)) = (columns.next(), columns.next(), columns.next()) else { continue };
        let path = if path.is_empty() {
            parts.next();
            parts.next().unwrap_or_default()
        } else {
            path
        };
        let number = |column: &[u8]| std::str::from_utf8(column).ok().and_then(|text| text.parse::<u32>().ok());
        let parsed = number(added).zip(number(deleted)).map(|(additions, deletions)| LineCounts { additions, deletions });
        counts.insert(path.to_vec(), parsed);
    }
    counts
}

fn untracked_counts(root: &Path, path: &[u8]) -> Option<LineCounts> {
    let mut file = File::open(root.join(OsString::from_vec(path.to_vec()))).ok()?;
    let mut buffer = vec![0u8; READ_CHUNK_BYTES];
    let mut lines = 0u32;
    let mut seen = 0usize;
    let mut last = None;
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        let chunk = &buffer[..read];
        if seen < BINARY_SNIFF_BYTES && chunk[..read.min(BINARY_SNIFF_BYTES - seen)].contains(&0) {
            return None;
        }
        seen += read;
        lines += chunk.iter().filter(|byte| **byte == b'\n').count() as u32;
        last = chunk.last().copied();
    }
    let unfinished_line = u32::from(last.is_some_and(|byte| byte != b'\n'));
    Some(LineCounts { additions: lines + unfinished_line, deletions: 0 })
}

fn summed(sides: [Option<&Option<LineCounts>>; 2]) -> Option<LineCounts> {
    let present: Vec<&Option<LineCounts>> = sides.into_iter().flatten().collect();
    if present.is_empty() {
        return Some(LineCounts::default());
    }
    present.into_iter().try_fold(LineCounts::default(), |total, side| {
        side.map(|counts| LineCounts { additions: total.additions + counts.additions, deletions: total.deletions + counts.deletions })
    })
}

fn has_head(root: &Path) -> Result<bool, AppError> {
    Ok(run_git(root, GitAccess::Read, &["rev-parse", "-q", "--verify", "HEAD"], None)?.succeeded())
}

fn status_entry(root: &Path, index: usize, record: &PorcelainRecord, staged_counts: &HashMap<Vec<u8>, Option<LineCounts>>, unstaged_counts: &HashMap<Vec<u8>, Option<LineCounts>>) -> StatusEntry {
    let key = EntryKey(index as u32);
    let path = RepoPath(record.path.to_vec());
    let old_path = record.old_path.map(|old| RepoPath(old.to_vec()));
    if record.fields[0] == b"?" {
        let counts = untracked_counts(root, record.path);
        return StatusEntry { key, path, old_path, staged: ChangeKind::Unchanged, unstaged: ChangeKind::Added, untracked: true, additions: counts.map(|c| c.additions), deletions: counts.map(|c| c.deletions) };
    }
    let letters = record.fields[1];
    let submodule = record.fields[2].first() == Some(&b'S');
    let rename_score = if record.fields[0] == b"2" { score(record.fields[8]) } else { 0 };
    let staged_letter = letters.first().copied().unwrap_or(b'.');
    let unstaged_letter = letters.get(1).copied().unwrap_or(b'.');
    let mut staged = side_kind(staged_letter, submodule, rename_score);
    let mut unstaged = side_kind(unstaged_letter, submodule, rename_score);
    let staged_side = staged_counts.get(record.path);
    let unstaged_side = unstaged_counts.get(record.path);
    if let [b"1" | b"2", _, _, head_mode, index_mode, worktree_mode, head_id, index_id, ..] = record.fields[..] {
        let no_lines = |side: Option<&Option<LineCounts>>| matches!(side, Some(Some(LineCounts { additions: 0, deletions: 0 })));
        if staged == ChangeKind::Modified && head_mode != index_mode && head_id == index_id {
            staged = ChangeKind::ModeOnly;
        }
        if unstaged == ChangeKind::Modified && index_mode != worktree_mode && no_lines(unstaged_side) {
            unstaged = ChangeKind::ModeOnly;
        }
    }
    let counts = summed([staged_side, unstaged_side]);
    StatusEntry { key, path, old_path, staged, unstaged, untracked: false, additions: counts.map(|c| c.additions), deletions: counts.map(|c| c.deletions) }
}

pub fn read_status(state: &AppState) -> Result<StatusSnapshot, AppError> {
    let repo = state.open_repo()?;
    let root = &repo.root;
    let porcelain = git_succeeded(root, GitAccess::Read, &["status", "--porcelain=v2", "-z", "--untracked-files=all"], None)?;
    let staged_counts = numstat(&git_succeeded(root, GitAccess::Read, &["diff", "--cached", "--numstat", "-z", "-M", "--no-ext-diff"], None)?);
    let unstaged_counts = numstat(&git_succeeded(root, GitAccess::Read, &["diff", "--numstat", "-z", "--no-ext-diff"], None)?);
    let entries = porcelain_records(&porcelain).iter().enumerate().map(|(index, record)| status_entry(root, index, record, &staged_counts, &unstaged_counts)).collect();
    let mut snapshots = state.status();
    let snapshot = StatusSnapshot { id: snapshots.next_id(), entries };
    snapshots.current = Some(snapshot.clone());
    Ok(snapshot)
}

fn chosen_entries(state: &AppState, snapshot: SnapshotId, keys: &[EntryKey]) -> Result<Vec<StatusEntry>, AppError> {
    if keys.is_empty() {
        return Err(AppError::Invalid("no file is chosen".to_string()));
    }
    let snapshots = state.status();
    let current = snapshots.current.as_ref().filter(|current| current.id == snapshot).ok_or_else(|| AppError::Stale(format!("snapshot {}", snapshot.0)))?;
    keys.iter()
        .map(|key| current.entries.iter().find(|entry| entry.key == *key).cloned().ok_or_else(|| AppError::Invalid(format!("snapshot {} has no entry {}", snapshot.0, key.0))))
        .collect()
}

fn path_arguments<'a>(command: &[&str], paths: impl Iterator<Item = &'a RepoPath>) -> Vec<OsString> {
    let mut args: Vec<OsString> = [LITERAL_PATHSPECS].iter().chain(command).map(OsString::from).collect();
    args.push("--".into());
    args.extend(paths.map(|path| OsString::from_vec(path.0.clone())));
    args
}

pub fn stage_files(state: &AppState, snapshot: SnapshotId, entries: &[EntryKey]) -> Result<(), AppError> {
    let chosen = chosen_entries(state, snapshot, entries)?;
    let repo = state.open_repo()?;
    let args = path_arguments(&["add", "--all"], chosen.iter().map(|entry| &entry.path));
    git_succeeded(&repo.root, GitAccess::Write, &args, None).map(|_| ())
}

pub fn unstage_files(state: &AppState, snapshot: SnapshotId, entries: &[EntryKey]) -> Result<(), AppError> {
    let chosen = chosen_entries(state, snapshot, entries)?;
    let repo = state.open_repo()?;
    let paths = chosen.iter().flat_map(|entry| std::iter::once(&entry.path).chain(entry.old_path.as_ref()));
    let command: &[&str] = if has_head(&repo.root)? { &["reset", "-q", "HEAD"] } else { &["rm", "--cached", "-q", "-r", "--ignore-unmatch"] };
    let args = path_arguments(command, paths);
    git_succeeded(&repo.root, GitAccess::Write, &args, None).map(|_| ())
}
