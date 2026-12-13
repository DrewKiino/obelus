use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::Duration;

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;

use crate::common::error::AppError;
use crate::infra::git::{run_git, GitAccess};

const QUIET_BEFORE_REPORT: Duration = Duration::from_millis(100);
const IGNORED_GIT_FOLDERS: [&str; 3] = ["objects", "logs", "obelus"];
const LOCK_SUFFIX: &str = ".lock";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeArea {
    WorkingTree,
    Index,
    Head,
    Refs,
}

pub struct RepoWatcher {
    _watcher: RecommendedWatcher,
}

fn git_area(relative: &Path) -> Option<ChangeArea> {
    let first = relative.components().next()?.as_os_str().to_str()?;
    if IGNORED_GIT_FOLDERS.contains(&first) || relative.to_string_lossy().ends_with(LOCK_SUFFIX) {
        return None;
    }
    match first {
        "index" => Some(ChangeArea::Index),
        "HEAD" => Some(ChangeArea::Head),
        "refs" | "packed-refs" => Some(ChangeArea::Refs),
        _ => None,
    }
}

fn any_not_ignored(root: &Path, paths: &BTreeSet<PathBuf>) -> bool {
    let mut listed = Vec::new();
    for path in paths {
        listed.extend_from_slice(path.as_os_str().as_encoded_bytes());
        listed.push(0);
    }
    let Ok(answer) = run_git(root, GitAccess::Read, &["check-ignore", "-z", "--stdin"], Some(&listed)) else { return true };
    let ignored = answer.stdout.split(|byte| *byte == 0).filter(|path| !path.is_empty()).count();
    ignored < paths.len()
}

fn areas_of(root: &Path, git_dir: &Path, events: &[Event]) -> Vec<ChangeArea> {
    let mut areas = BTreeSet::new();
    let mut working_tree_paths = BTreeSet::new();
    for path in events.iter().flat_map(|event| event.paths.iter()) {
        if let Ok(inside_git) = path.strip_prefix(git_dir) {
            areas.extend(git_area(inside_git));
        } else if let Ok(relative) = path.strip_prefix(root) {
            if !relative.as_os_str().is_empty() {
                working_tree_paths.insert(relative.to_path_buf());
            }
        }
    }
    if !working_tree_paths.is_empty() && any_not_ignored(root, &working_tree_paths) {
        areas.insert(ChangeArea::WorkingTree);
    }
    areas.into_iter().collect()
}

fn report_quietly(root: PathBuf, git_dir: PathBuf, received: Receiver<notify::Result<Event>>, changed: impl Fn(Vec<ChangeArea>) + Send + 'static) {
    std::thread::spawn(move || {
        while let Ok(first) = received.recv() {
            let mut batch: Vec<Event> = first.into_iter().collect();
            loop {
                match received.recv_timeout(QUIET_BEFORE_REPORT) {
                    Ok(next) => batch.extend(next),
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            let areas = areas_of(&root, &git_dir, &batch);
            if !areas.is_empty() {
                changed(areas);
            }
        }
    });
}

pub fn watch(root: &Path, git_dir: &Path, changed: impl Fn(Vec<ChangeArea>) + Send + 'static) -> Result<RepoWatcher, AppError> {
    let root = root.canonicalize().map_err(|error| AppError::Invalid(format!("watching {}: {error}", root.display())))?;
    let git_dir = git_dir.canonicalize().map_err(|error| AppError::Invalid(format!("watching {}: {error}", git_dir.display())))?;
    let (sender, received) = channel();
    let mut watcher = notify::recommended_watcher(sender).map_err(|error| AppError::Invalid(format!("file watcher: {error}")))?;
    watcher.watch(&root, RecursiveMode::Recursive).map_err(|error| AppError::Invalid(format!("watching {}: {error}", root.display())))?;
    if !git_dir.starts_with(&root) {
        watcher.watch(&git_dir, RecursiveMode::Recursive).map_err(|error| AppError::Invalid(format!("watching {}: {error}", git_dir.display())))?;
    }
    report_quietly(root, git_dir, received, changed);
    Ok(RepoWatcher { _watcher: watcher })
}
