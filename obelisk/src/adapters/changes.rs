use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};

use diff_core::{Changes, PortError};
use indexmap::IndexSet;
use notify::{Event, RecursiveMode, Watcher};

use super::git::run;

const GIT_ENTRIES_THAT_COUNT: [&str; 3] = ["HEAD", "refs", "packed-refs"];
const LOCK_SUFFIX: &str = ".lock";

pub struct FileChanges;

fn canonical(path: &Path) -> Result<PathBuf, PortError> {
    path.canonicalize()
        .map_err(|error| PortError(format!("watching {}: {error}", path.display())))
}

fn git_dir(folder: &Path) -> Result<PathBuf, PortError> {
    let found = run(folder, &["rev-parse", "--absolute-git-dir"])?
        .ok_or_else(|| PortError(format!("{} is not a git checkout", folder.display())))?;
    canonical(Path::new(String::from_utf8_lossy(&found).trim()))
}

fn counts_in_git_dir(inside: &Path) -> bool {
    let first = inside
        .components()
        .next()
        .map(|part| part.as_os_str().to_string_lossy().to_string())
        .unwrap_or_default();
    GIT_ENTRIES_THAT_COUNT.contains(&first.as_str())
        && !inside.to_string_lossy().ends_with(LOCK_SUFFIX)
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

fn matters(folder: &Path, git_dir: &Path, events: &[Event]) -> bool {
    let mut working_tree = IndexSet::new();
    for path in events.iter().flat_map(|event| event.paths.iter()) {
        if let Ok(inside) = path.strip_prefix(git_dir) {
            if counts_in_git_dir(inside) {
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

fn report(
    folder: PathBuf,
    git_dir: PathBuf,
    received: Receiver<notify::Result<Event>>,
    changed: Box<dyn Fn() + Send + 'static>,
) {
    std::thread::spawn(move || {
        while let Ok(first) = received.recv() {
            let mut batch: Vec<Event> = first.into_iter().collect();
            batch.extend(received.try_iter().flatten());
            if matters(&folder, &git_dir, &batch) {
                changed();
            }
        }
    });
}

impl Changes for FileChanges {
    fn watch(
        &self,
        folder: &Path,
        changed: Box<dyn Fn() + Send + 'static>,
    ) -> Result<Box<dyn Send>, PortError> {
        let folder = canonical(folder)?;
        let git_dir = git_dir(&folder)?;
        let (sender, received) = channel();
        let mut watcher = notify::recommended_watcher(sender)
            .map_err(|error| PortError(format!("the file watcher could not start: {error}")))?;
        for watched in [&folder, &git_dir] {
            if watched == &folder || !git_dir.starts_with(&folder) {
                watcher
                    .watch(watched, RecursiveMode::Recursive)
                    .map_err(|error| {
                        PortError(format!("watching {}: {error}", watched.display()))
                    })?;
            }
        }
        report(folder, git_dir, received, changed);
        Ok(Box::new(watcher))
    }
}
