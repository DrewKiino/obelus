use std::ffi::OsStr;
use std::fs::Metadata;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use indexmap::IndexSet;
use notify::{Event, RecursiveMode, Watcher};
use uml::PortError;

use crate::domain::ports::Changes;

use super::git::run;

const OWN_GIT_ENTRIES_THAT_COUNT: [&str; 3] = ["HEAD", "refs", "packed-refs"];
const SHARED_GIT_ENTRIES_THAT_COUNT: [&str; 2] = ["refs", "packed-refs"];
const LOCK_SUFFIX: &str = ".lock";
const LOOK_PAUSE: Duration = Duration::from_millis(500);
const PAUSE_PER_LOOK: u32 = 12;
const RENAMED_ENTRY: &[u8] = b"2 ";
const STATUS: [&str; 6] = [
    "--no-optional-locks",
    "status",
    "--porcelain=v2",
    "--branch",
    "-z",
    "--untracked-files=all",
];
const REFS: [&str; 2] = ["for-each-ref", "--format=%(objectname) %(refname)"];

pub struct FileChanges;

struct GitDirs {
    own: PathBuf,
    shared: PathBuf,
}

fn canonical(path: &Path) -> Result<PathBuf, PortError> {
    path.canonicalize()
        .map_err(|error| PortError(format!("watching {}: {error}", path.display())))
}

fn git_path(folder: &Path, asked: &[&str]) -> Result<PathBuf, PortError> {
    let found = run(folder, asked)?
        .ok_or_else(|| PortError(format!("{} is not a git checkout", folder.display())))?;
    canonical(Path::new(String::from_utf8_lossy(&found).trim()))
}

fn git_dirs(folder: &Path) -> Result<GitDirs, PortError> {
    Ok(GitDirs {
        own: git_path(folder, &["rev-parse", "--absolute-git-dir"])?,
        shared: git_path(
            folder,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?,
    })
}

fn counts_in_git_dir(inside: &Path, entries_that_count: &[&str]) -> bool {
    let first = inside
        .components()
        .next()
        .map(|part| part.as_os_str().to_string_lossy().to_string())
        .unwrap_or_default();
    entries_that_count.contains(&first.as_str()) && !inside.to_string_lossy().ends_with(LOCK_SUFFIX)
}

fn any_not_ignored(folder: &Path, paths: &IndexSet<PathBuf>) -> bool {
    let mut listed = Vec::new();
    for path in paths {
        listed.extend_from_slice(path.as_os_str().as_encoded_bytes());
        listed.push(0);
    }
    let Ok(ignored) = ignored_count(folder, &listed) else {
        return true;
    };
    ignored < paths.len()
}

fn ignored_count(folder: &Path, listed: &[u8]) -> std::io::Result<usize> {
    let mut child = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(["check-ignore", "-z", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(listed)?;
    }
    let output = child.wait_with_output()?;
    Ok(output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .count())
}

fn matters(folder: &Path, git_dirs: &GitDirs, events: &[Event]) -> bool {
    let mut working_tree = IndexSet::new();
    for path in events.iter().flat_map(|event| event.paths.iter()) {
        if let Ok(inside) = path.strip_prefix(&git_dirs.own) {
            if counts_in_git_dir(inside, &OWN_GIT_ENTRIES_THAT_COUNT) {
                return true;
            }
        } else if let Ok(inside) = path.strip_prefix(&git_dirs.shared) {
            if counts_in_git_dir(inside, &SHARED_GIT_ENTRIES_THAT_COUNT) {
                return true;
            }
        } else if let Ok(relative) = path.strip_prefix(folder) {
            if relative.as_os_str().is_empty() {
                return true;
            }
            working_tree.insert(relative.to_path_buf());
        }
    }
    !working_tree.is_empty() && any_not_ignored(folder, &working_tree)
}

fn path_of(entry: &[u8]) -> Option<&[u8]> {
    let fields_before_path = match entry.first()? {
        b'1' => 8,
        b'2' => 9,
        b'u' => 10,
        b'?' => 1,
        _ => return None,
    };
    entry
        .splitn(fields_before_path + 1, |byte| *byte == b' ')
        .nth(fields_before_path)
}

fn changed_paths(status: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut entries = status.split(|byte| *byte == 0);
    std::iter::from_fn(move || {
        loop {
            let entry = entries.next()?;
            if entry.starts_with(RENAMED_ENTRY) {
                entries.next();
            }
            if let Some(path) = path_of(entry) {
                return Some(path);
            }
        }
    })
}

fn state_of(folder: &Path, top: &Path) -> Option<Vec<u8>> {
    let mut state = run(folder, &STATUS).ok()??;
    let stamps: Vec<u8> = changed_paths(&state)
        .filter_map(|path| {
            top.join(OsStr::from_bytes(path))
                .symlink_metadata()
                .ok()
                .map(stamp_of)
        })
        .flatten()
        .collect();
    state.extend(stamps);
    state.extend(run(folder, &REFS).ok()??);
    Some(state)
}

fn stamp_of(metadata: Metadata) -> [u8; 24] {
    let mut stamp = [0; 24];
    stamp[..8].copy_from_slice(&metadata.mtime().to_le_bytes());
    stamp[8..16].copy_from_slice(&metadata.mtime_nsec().to_le_bytes());
    stamp[16..].copy_from_slice(&metadata.len().to_le_bytes());
    stamp
}

fn report(
    folder: PathBuf,
    top: PathBuf,
    git_dirs: GitDirs,
    received: Receiver<notify::Result<Event>>,
    streamed: Arc<AtomicBool>,
    changed: Box<dyn Fn() + Send + 'static>,
) {
    std::thread::spawn(move || {
        let mut reported: Option<Vec<u8>> = None;
        let mut pause = LOOK_PAUSE;
        loop {
            let notified = match received.recv_timeout(pause) {
                Ok(first) => {
                    let mut batch: Vec<Event> = first.into_iter().collect();
                    batch.extend(received.try_iter().flatten());
                    matters(&folder, &git_dirs, &batch)
                }
                Err(RecvTimeoutError::Timeout) => false,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            if !streamed.load(Ordering::Relaxed) {
                reported = None;
                pause = LOOK_PAUSE;
                if notified {
                    changed();
                }
                continue;
            }
            let started = Instant::now();
            let state = state_of(&folder, &top);
            pause = LOOK_PAUSE.max(started.elapsed() * PAUSE_PER_LOOK);
            if state.is_none() {
                if notified {
                    changed();
                }
            } else if state != reported {
                changed();
                reported = state;
            }
        }
    });
}

impl Changes for FileChanges {
    fn watch(
        &self,
        folder: &Path,
        streamed: Arc<AtomicBool>,
        changed: Box<dyn Fn() + Send + 'static>,
    ) -> Result<Box<dyn Send>, PortError> {
        let folder = canonical(folder)?;
        let git_dirs = git_dirs(&folder)?;
        let top = git_path(&folder, &["rev-parse", "--show-toplevel"])?;
        let (sender, received) = channel();
        let mut watcher = notify::recommended_watcher(sender)
            .map_err(|error| PortError(format!("the file watcher could not start: {error}")))?;
        let mut watched: Vec<&Path> = Vec::new();
        for candidate in [folder.as_path(), &git_dirs.shared, &git_dirs.own] {
            if watched.iter().any(|covered| candidate.starts_with(covered)) {
                continue;
            }
            watcher
                .watch(candidate, RecursiveMode::Recursive)
                .map_err(|error| PortError(format!("watching {}: {error}", candidate.display())))?;
            watched.push(candidate);
        }
        report(folder, top, git_dirs, received, streamed, changed);
        Ok(Box::new(watcher))
    }
}
