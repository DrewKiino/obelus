use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use diff::interdiff::{self, PATCH_CONTEXT_LINES};
use diff::review::{self, FileDiff};
use diff::{FileChange, FileKind, parse_unified_zero};
use indexmap::{IndexMap, IndexSet};
use uml::{Liveness, PortError, RangeDiff, Repo, Repos};

const HEAD: &str = "HEAD";
const SHORT_SHA: usize = 10;
const WORKING_TREE: &str = "working tree";

struct OlderSeries {
    from: String,
    tip: String,
}

struct Resolved {
    older: Option<OlderSeries>,
    from: String,
    tip: Option<String>,
}

pub struct GitRepo {
    folder: PathBuf,
    reads_working_tree: bool,
    resolved: Result<Resolved, PortError>,
    ceilings: PathBuf,
}

pub(super) fn run(folder: &Path, args: &[&str]) -> Result<Option<Vec<u8>>, PortError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(args)
        .output()
        .map_err(|error| PortError(format!("git could not start: {error}")))?;
    Ok(output.status.success().then_some(output.stdout))
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8_lossy(&bytes).replace("\r\n", "\n")
}

fn lines_of(bytes: Vec<u8>) -> Option<Vec<String>> {
    String::from_utf8(bytes)
        .ok()
        .map(|text| text.lines().map(str::to_string).collect())
}

fn short(sha: &str) -> String {
    sha.chars().take(SHORT_SHA).collect()
}

fn commit_of(folder: &Path, revision: &str) -> Result<String, PortError> {
    let asked = format!("{revision}^{{commit}}");
    run(folder, &["rev-parse", "--verify", "--quiet", &asked])?
        .map(|sha| text(sha).trim().to_string())
        .ok_or_else(|| {
            PortError(format!(
                "{revision} is not a commit in {}",
                folder.display()
            ))
        })
}

fn fork_point(folder: &Path, base: &str, tip: &str) -> Result<String, PortError> {
    let base = commit_of(folder, base)?;
    run(folder, &["merge-base", &base, tip])?
        .map(|sha| text(sha).trim().to_string())
        .filter(|sha| !sha.is_empty())
        .ok_or_else(|| {
            PortError(format!(
                "{} and {} share no commit",
                short(&base),
                short(tip)
            ))
        })
}

fn resolve(folder: &Path, range_diff: &RangeDiff) -> Result<Resolved, PortError> {
    let tip = range_diff
        .new
        .tip
        .as_deref()
        .map(|tip| commit_of(folder, tip))
        .transpose()?;
    let from = fork_point(folder, &range_diff.new.base, tip.as_deref().unwrap_or(HEAD))?;
    let older = range_diff
        .old
        .as_ref()
        .map(|series| {
            let tip = commit_of(folder, &series.tip)?;
            Ok(OlderSeries {
                from: fork_point(folder, &series.base, &tip)?,
                tip,
            })
        })
        .transpose()?;
    Ok(Resolved { older, from, tip })
}

impl GitRepo {
    pub fn open(folder: &Path, range_diff: &RangeDiff, ceilings: &Path) -> GitRepo {
        GitRepo {
            folder: folder.to_path_buf(),
            reads_working_tree: range_diff.new.tip.is_none(),
            resolved: resolve(folder, range_diff),
            ceilings: ceilings.to_path_buf(),
        }
    }

    fn resolved(&self) -> Result<&Resolved, PortError> {
        self.resolved.as_ref().map_err(Clone::clone)
    }

    fn diff_text(
        &self,
        from: &str,
        tip: Option<&str>,
        context: u32,
        path: Option<&str>,
    ) -> Result<String, PortError> {
        let context = format!("-U{context}");
        let mut asked = vec![
            "diff",
            &context,
            "--no-color",
            "--no-ext-diff",
            "--no-renames",
            from,
        ];
        asked.extend(tip);
        asked.push("--");
        asked.extend(path);
        run(&self.folder, &asked)?
            .map(text)
            .ok_or_else(|| PortError(format!("git diff {} failed", short(from))))
    }

    fn untracked_paths(&self) -> Result<Vec<String>, PortError> {
        let listed = run(
            &self.folder,
            &["ls-files", "--others", "--exclude-standard", "-z"],
        )?
        .unwrap_or_default();
        Ok(listed
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
            .map(|path| String::from_utf8_lossy(path).to_string())
            .collect())
    }

    fn untracked(&self) -> Result<Vec<FileChange>, PortError> {
        Ok(self
            .untracked_paths()?
            .into_iter()
            .map(|path| {
                let lines = std::fs::read(self.folder.join(&path))
                    .ok()
                    .and_then(lines_of)
                    .map_or(0, |lines| lines.len());
                FileChange::added_file(&path, lines)
            })
            .collect())
    }

    fn untracked_patch(&self, path: &str, context: u32) -> Result<String, PortError> {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.folder)
            .args([
                "diff",
                "--no-index",
                &format!("-U{context}"),
                "--no-color",
                "--no-ext-diff",
                "--",
                "/dev/null",
                path,
            ])
            .output()
            .map_err(|error| PortError(format!("git could not start: {error}")))?;
        Ok(text(output.stdout))
    }

    fn newer_patch(&self, path: &str, context: u32) -> Result<String, PortError> {
        let resolved = self.resolved()?;
        let tracked =
            self.diff_text(&resolved.from, resolved.tip.as_deref(), context, Some(path))?;
        if !tracked.is_empty() || resolved.tip.is_some() || !self.folder.join(path).is_file() {
            return Ok(tracked);
        }
        self.untracked_patch(path, context)
    }

    fn newer_patches(&self) -> Result<IndexMap<String, String>, PortError> {
        let resolved = self.resolved()?;
        let mut patches = interdiff::split_patch(&self.diff_text(
            &resolved.from,
            resolved.tip.as_deref(),
            PATCH_CONTEXT_LINES,
            None,
        )?);
        if resolved.tip.is_none() {
            for path in self.untracked_paths()? {
                let patch = self.untracked_patch(&path, PATCH_CONTEXT_LINES)?;
                patches.insert(path, patch);
            }
        }
        Ok(patches)
    }

    fn older_patch(&self, older: &OlderSeries, path: &str) -> Result<String, PortError> {
        self.diff_text(
            &older.from,
            Some(&older.tip),
            PATCH_CONTEXT_LINES,
            Some(path),
        )
    }

    fn holds(&self, commit: &str, path: &str) -> bool {
        let named = format!("{commit}:{path}");
        matches!(run(&self.folder, &["cat-file", "-e", &named]), Ok(Some(_)))
    }

    fn kind_across(&self, older: &OlderSeries, path: &str) -> Result<FileKind, PortError> {
        let resolved = self.resolved()?;
        let in_newer = match &resolved.tip {
            None => self.folder.join(path).is_file(),
            Some(tip) => self.holds(tip, path),
        };
        Ok(if !in_newer {
            FileKind::Deleted
        } else if !self.holds(&older.tip, path) {
            FileKind::Added
        } else {
            FileKind::Modified
        })
    }

    fn rebased_changes(&self, older: &OlderSeries) -> Result<Vec<FileChange>, PortError> {
        let older_patches = interdiff::split_patch(&self.diff_text(
            &older.from,
            Some(&older.tip),
            PATCH_CONTEXT_LINES,
            None,
        )?);
        let newer_patches = self.newer_patches()?;
        let paths: IndexSet<&String> = older_patches.keys().chain(newer_patches.keys()).collect();
        let mut changes = Vec::new();
        for path in paths {
            let rows = interdiff::interdiff(
                older_patches.get(path).map_or("", String::as_str),
                newer_patches.get(path).map_or("", String::as_str),
            );
            if interdiff::changed(&rows) {
                let kind = self.kind_across(older, path)?;
                changes.push(interdiff::change_of(path, kind, &rows));
            }
        }
        Ok(changes)
    }
}

fn export(folder: &Path, commit: &str, into: &Path) -> Result<(), PortError> {
    let could_not = |error: std::io::Error| {
        PortError(format!(
            "exporting {commit} into {}: {error}",
            into.display()
        ))
    };
    std::fs::create_dir_all(into).map_err(could_not)?;
    let mut archive = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(["archive", "--format=tar", commit])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(could_not)?;
    let tar = archive
        .stdout
        .take()
        .ok_or_else(|| PortError(format!("git archive {commit} gave no output")))?;
    let unpacked = Command::new("tar")
        .args(["-x", "-f", "-", "-C"])
        .arg(into)
        .stdin(Stdio::from(tar))
        .stderr(Stdio::null())
        .status()
        .map_err(could_not)?;
    let archived = archive.wait().map_err(could_not)?;
    if archived.success() && unpacked.success() {
        Ok(())
    } else {
        Err(PortError(format!("exporting {commit} failed")))
    }
}

fn exported(folder: &Path, commit: &str, ceilings: &Path) -> Result<PathBuf, PortError> {
    let target = ceilings.join(commit);
    if target.is_dir() {
        return Ok(target);
    }
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let partial = ceilings.join(format!("{commit}.partial-{started}"));
    let outcome = export(folder, commit, &partial).and_then(|()| {
        std::fs::rename(&partial, &target).or_else(|error| {
            if target.is_dir() {
                Ok(())
            } else {
                Err(PortError(format!(
                    "keeping the export of {commit}: {error}"
                )))
            }
        })
    });
    if partial.exists() {
        let _ = std::fs::remove_dir_all(&partial);
    }
    outcome.map(|()| target)
}

pub struct GitRepos {
    ceilings: PathBuf,
}

impl GitRepos {
    pub fn new(ceilings: &Path) -> GitRepos {
        GitRepos {
            ceilings: ceilings.to_path_buf(),
        }
    }
}

impl Repos for GitRepos {
    fn open(&self, folder: &Path, range_diff: &RangeDiff) -> Box<dyn Repo> {
        Box::new(GitRepo::open(folder, range_diff, &self.ceilings))
    }
}

impl Repo for GitRepo {
    fn liveness(&self) -> Liveness {
        if !self.folder.is_dir() {
            return Liveness::Gone {
                reason: format!("{} no longer exists", self.folder.display()),
            };
        }
        if !matches!(
            run(&self.folder, &["rev-parse", "--show-toplevel"]),
            Ok(Some(_))
        ) {
            return Liveness::Gone {
                reason: format!("{} is no longer a git checkout", self.folder.display()),
            };
        }
        let branch = run(&self.folder, &["rev-parse", "--abbrev-ref", HEAD])
            .ok()
            .flatten()
            .map(|name| text(name).trim().to_string())
            .unwrap_or_default();
        Liveness::Live { branch }
    }

    fn compared(&self) -> Result<String, PortError> {
        let resolved = self.resolved()?;
        let newer = format!(
            "{}..{}",
            short(&resolved.from),
            resolved
                .tip
                .as_deref()
                .map_or(WORKING_TREE.to_string(), short)
        );
        Ok(match &resolved.older {
            None => newer,
            Some(older) => format!("{}..{} vs {newer}", short(&older.from), short(&older.tip)),
        })
    }

    fn reading_folder(&self) -> Result<PathBuf, PortError> {
        if self.reads_working_tree {
            return Ok(self.folder.clone());
        }
        match &self.resolved()?.tip {
            None => Ok(self.folder.clone()),
            Some(tip) => exported(&self.folder, tip, &self.ceilings),
        }
    }

    fn changes(&self) -> Result<Vec<FileChange>, PortError> {
        let resolved = self.resolved()?;
        if let Some(older) = &resolved.older {
            return self.rebased_changes(older);
        }
        let diff = self.diff_text(&resolved.from, resolved.tip.as_deref(), 0, None)?;
        let mut changes = parse_unified_zero(&diff);
        if resolved.tip.is_none() {
            changes.extend(self.untracked()?);
        }
        Ok(changes)
    }

    fn older_lines(&self, path: &str) -> Result<Option<Vec<String>>, PortError> {
        let resolved = self.resolved()?;
        let commit = resolved
            .older
            .as_ref()
            .map_or(&resolved.from, |older| &older.tip);
        let blob = format!("{commit}:{path}");
        Ok(run(&self.folder, &["show", &blob])?.and_then(lines_of))
    }

    fn folder_lines(&self, path: &str) -> Result<Option<Vec<String>>, PortError> {
        match &self.resolved()?.tip {
            None => Ok(std::fs::read(self.folder.join(path))
                .ok()
                .and_then(lines_of)),
            Some(tip) => {
                let blob = format!("{tip}:{path}");
                Ok(run(&self.folder, &["show", &blob])?.and_then(lines_of))
            }
        }
    }

    fn file_diff(&self, path: &str, context: u32) -> Result<FileDiff, PortError> {
        let resolved = self.resolved()?;
        match &resolved.older {
            None => Ok(review::file_diff(&self.newer_patch(path, context)?)),
            Some(older) => {
                let rows = interdiff::interdiff(
                    &self.older_patch(older, path)?,
                    &self.newer_patch(path, PATCH_CONTEXT_LINES)?,
                );
                Ok(interdiff::shown(rows, context))
            }
        }
    }
}
