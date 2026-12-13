use std::fs;
use std::path::{Path, PathBuf};

use crate::common::error::AppError;
use crate::domain::repo::Repo;
use crate::infra::git::{git_succeeded, GitAccess};
use crate::service::stage_service::{apply_args, BuiltPatch};
use crate::state::AppState;

const DISCARDED_FOLDER: [&str; 2] = ["obelus", "discarded"];
const EXACT_SUFFIX: &str = "patch";
const IGNORING_WHITESPACE_SUFFIX: &str = "ignore-whitespace.patch";

struct SavedDiscard {
    number: u64,
    path: PathBuf,
    ignore_whitespace: bool,
}

fn discarded_folder(repo: &Repo) -> PathBuf {
    DISCARDED_FOLDER.iter().fold(repo.git_dir.clone(), |folder, part| folder.join(part))
}

fn saved_discard(path: PathBuf) -> Option<SavedDiscard> {
    let name = path.file_name()?.to_str()?.to_string();
    let (number, suffix) = name.split_once('.')?;
    let ignore_whitespace = match suffix {
        EXACT_SUFFIX => false,
        IGNORING_WHITESPACE_SUFFIX => true,
        _ => return None,
    };
    Some(SavedDiscard { number: number.parse().ok()?, path, ignore_whitespace })
}

fn saved_discards(folder: &Path) -> Result<Vec<SavedDiscard>, AppError> {
    let listing = match fs::read_dir(folder) {
        Ok(listing) => listing,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(AppError::Git(format!("reading {}: {error}", folder.display()))),
    };
    Ok(listing.filter_map(Result::ok).filter_map(|entry| saved_discard(entry.path())).collect())
}

pub fn save_discard(repo: &Repo, patch: &BuiltPatch) -> Result<PathBuf, AppError> {
    let folder = discarded_folder(repo);
    fs::create_dir_all(&folder).map_err(|error| AppError::Git(format!("creating {}: {error}", folder.display())))?;
    let next = saved_discards(&folder)?.iter().map(|saved| saved.number).max().map_or(1, |newest| newest + 1);
    let suffix = if patch.ignore_whitespace { IGNORING_WHITESPACE_SUFFIX } else { EXACT_SUFFIX };
    let path = folder.join(format!("{next}.{suffix}"));
    fs::write(&path, &patch.bytes).map_err(|error| AppError::Git(format!("writing {}: {error}", path.display())))?;
    Ok(path)
}

pub fn forget(path: &Path) {
    let _ = fs::remove_file(path);
}

pub fn undo_discard(state: &AppState) -> Result<(), AppError> {
    let repo = state.open_repo()?;
    let newest = saved_discards(&discarded_folder(&repo))?.into_iter().max_by_key(|saved| saved.number).ok_or_else(|| AppError::NotFound("a discard to undo".to_string()))?;
    let patch = fs::read(&newest.path).map_err(|error| AppError::Git(format!("reading {}: {error}", newest.path.display())))?;
    git_succeeded(&repo.root, GitAccess::Write, &apply_args(&[], newest.ignore_whitespace), Some(&patch))?;
    fs::remove_file(&newest.path).map_err(|error| AppError::Git(format!("removing {}: {error}", newest.path.display())))
}
