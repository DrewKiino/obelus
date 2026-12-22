use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use diff::{FileChange, FileKind, parse_unified_zero};
use indexmap::{IndexMap, IndexSet};
use uml::{PortError, Repo};

use crate::domain::interdiff::{self, PATCH_CONTEXT_LINES};
use crate::domain::ports::{Checkout, Comparison, Liveness, Marks, RangeDiff, Repos};
use crate::domain::review::{self, FileDiff};

const HEAD: &str = "HEAD";
const SHORT_SHA: usize = 10;
const WORKING_TREE: &str = "working tree";
const UNCOMMITTED: &str = "uncommitted";
const PICKED_NAME: &str = "obelus";
const PICKED_EMAIL: &str = "obelus@localhost";
const PICKED_DATE: &str = "@0 +0000";

struct OlderSeries {
    from: String,
    tip: String,
}

struct Chosen {
    applied: Vec<String>,
    skipped: Vec<String>,
    uncommitted: bool,
}

struct Resolved {
    older: Option<OlderSeries>,
    from: String,
    tip: Option<String>,
    chosen: Option<Chosen>,
}

pub struct GitRepo {
    folder: PathBuf,
    reads_working_tree: bool,
    resolved: Result<Resolved, PortError>,
    ceilings: PathBuf,
    older_path_of_renamed: OnceLock<IndexMap<String, String>>,
}

enum Renames {
    Found,
    AsTwoFiles,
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
    Ok(Resolved {
        older,
        from,
        tip,
        chosen: None,
    })
}

fn rev_list(folder: &Path, range: &str) -> Result<Vec<String>, PortError> {
    run(folder, &["rev-list", range])?
        .map(|listed| text(listed).lines().map(str::to_string).collect())
        .ok_or_else(|| PortError(format!("git rev-list {range} failed")))
}

fn oldest_first(folder: &Path, ids: &[String]) -> Result<Vec<String>, PortError> {
    let commits = ids
        .iter()
        .map(|id| commit_of(folder, id))
        .collect::<Result<IndexSet<String>, PortError>>()?;
    let mut walk = Command::new("git")
        .arg("-C")
        .arg(folder)
        .arg("rev-list")
        .arg("--topo-order")
        .args(&commits)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| PortError(format!("git could not start: {error}")))?;
    let mut newest_first = Vec::new();
    if let Some(listed) = walk.stdout.take() {
        for line in BufReader::new(listed).lines().map_while(Result::ok) {
            if commits.contains(&line) {
                newest_first.push(line);
                if newest_first.len() == commits.len() {
                    break;
                }
            }
        }
    }
    let _ = walk.kill();
    let _ = walk.wait();
    newest_first.reverse();
    Ok(newest_first)
}

fn picked_command(folder: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(folder)
        .args(args)
        .env("GIT_AUTHOR_NAME", PICKED_NAME)
        .env("GIT_AUTHOR_EMAIL", PICKED_EMAIL)
        .env("GIT_AUTHOR_DATE", PICKED_DATE)
        .env("GIT_COMMITTER_NAME", PICKED_NAME)
        .env("GIT_COMMITTER_EMAIL", PICKED_EMAIL)
        .env("GIT_COMMITTER_DATE", PICKED_DATE);
    command
}

fn applied_tree(
    folder: &Path,
    base: &str,
    onto: &str,
    commit: &str,
) -> Result<Option<String>, PortError> {
    let merge_base = format!("--merge-base={base}");
    let output = picked_command(
        folder,
        &["merge-tree", "--write-tree", &merge_base, onto, commit],
    )
    .output()
    .map_err(|error| PortError(format!("git could not start: {error}")))?;
    match output.status.code() {
        Some(0) => Ok(text(output.stdout).lines().next().map(str::to_string)),
        Some(1) => Ok(None),
        _ => Err(PortError(format!(
            "git merge-tree could not apply {}",
            short(commit)
        ))),
    }
}

fn commit_tree(folder: &Path, tree: &str, parent: &str) -> Result<String, PortError> {
    let output = picked_command(
        folder,
        &["commit-tree", tree, "-p", parent, "-m", PICKED_NAME],
    )
    .output()
    .map_err(|error| PortError(format!("git could not start: {error}")))?;
    if !output.status.success() {
        return Err(PortError(format!("git commit-tree {} failed", short(tree))));
    }
    Ok(text(output.stdout).trim().to_string())
}

fn working_tree_commit(folder: &Path, head: &str) -> Result<String, PortError> {
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let index = std::env::temp_dir().join(format!("obelus-index-{}-{started}", std::process::id()));
    let staged = |args: &[&str]| -> Result<Vec<u8>, PortError> {
        let output = Command::new("git")
            .arg("-C")
            .arg(folder)
            .args(args)
            .env("GIT_INDEX_FILE", &index)
            .output()
            .map_err(|error| PortError(format!("git could not start: {error}")))?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            Err(PortError(format!("git {} failed", args.join(" "))))
        }
    };
    let real_index = run(folder, &["rev-parse", "--git-path", "index"])?
        .map(|path| folder.join(text(path).trim()))
        .ok_or_else(|| PortError("git could not find the index".to_string()))?;
    let copied = std::fs::copy(&real_index, &index).is_ok();
    let tree = (if copied {
        Ok(Vec::new())
    } else {
        staged(&["read-tree", head])
    })
    .and_then(|_| staged(&["add", "--all"]))
    .and_then(|_| staged(&["write-tree"]));
    let _ = std::fs::remove_file(&index);
    commit_tree(folder, text(tree?).trim(), head)
}

fn resolve_picked(folder: &Path, ids: &[String], uncommitted: bool) -> Result<Resolved, PortError> {
    let head = commit_of(folder, HEAD)?;
    let ordered = oldest_first(folder, ids)?;
    let (Some(oldest), Some(newest)) = (ordered.first(), ordered.last()) else {
        if !uncommitted {
            return Err(PortError("no commits are selected".to_string()));
        }
        return Ok(Resolved {
            older: None,
            from: head,
            tip: None,
            chosen: Some(Chosen {
                applied: Vec::new(),
                skipped: Vec::new(),
                uncommitted,
            }),
        });
    };
    let from = commit_of(folder, &format!("{oldest}^")).map_err(|_| {
        PortError(format!(
            "{} is the first commit, so it has no parent to compare with",
            short(oldest)
        ))
    })?;
    let run_of = rev_list(folder, &format!("{from}..{newest}"))?;
    let whole_run = run_of.len() == ordered.len()
        && run_of.iter().all(|id| ordered.contains(id))
        && (!uncommitted || *newest == head);
    if whole_run {
        return Ok(Resolved {
            older: None,
            from,
            tip: (!uncommitted).then(|| newest.clone()),
            chosen: Some(Chosen {
                applied: ordered,
                skipped: Vec::new(),
                uncommitted,
            }),
        });
    }
    let mut current = from.clone();
    let mut applied = Vec::new();
    let mut skipped = Vec::new();
    for commit in ordered {
        let parent = format!("{commit}^");
        match applied_tree(folder, &parent, &current, &commit)? {
            Some(tree) => {
                current = commit_tree(folder, &tree, &current)?;
                applied.push(commit);
            }
            None => skipped.push(commit),
        }
    }
    let mut kept_uncommitted = false;
    if uncommitted {
        let work = working_tree_commit(folder, &head)?;
        match applied_tree(folder, &head, &current, &work)? {
            Some(tree) => {
                current = commit_tree(folder, &tree, &current)?;
                kept_uncommitted = true;
            }
            None => skipped.push(UNCOMMITTED.to_string()),
        }
    }
    Ok(Resolved {
        older: None,
        from,
        tip: Some(current),
        chosen: Some(Chosen {
            applied,
            skipped,
            uncommitted: kept_uncommitted,
        }),
    })
}

fn resolve_comparison(folder: &Path, comparison: &Comparison) -> Result<Resolved, PortError> {
    match comparison.picked() {
        Some((ids, uncommitted)) => resolve_picked(folder, ids, uncommitted),
        None => resolve(folder, &comparison.range_diff()),
    }
}

impl GitRepo {
    pub fn open(folder: &Path, comparison: &Comparison, ceilings: &Path) -> GitRepo {
        let resolved = resolve_comparison(folder, comparison);
        let reads_working_tree = match &resolved {
            Ok(resolved) => resolved.tip.is_none(),
            Err(_) => comparison.range_diff().new.tip.is_none(),
        };
        GitRepo {
            folder: folder.to_path_buf(),
            reads_working_tree,
            resolved,
            ceilings: ceilings.to_path_buf(),
            older_path_of_renamed: OnceLock::new(),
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
        renames: Renames,
        paths: &[&str],
    ) -> Result<String, PortError> {
        let context = format!("-U{context}");
        let mut asked = vec![
            "-c",
            "core.quotePath=false",
            "diff",
            &context,
            "--no-color",
            "--no-ext-diff",
            match renames {
                Renames::Found => "--find-renames",
                Renames::AsTwoFiles => "--no-renames",
            },
            from,
        ];
        asked.extend(tip);
        asked.push("--");
        asked.extend(paths);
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
                FileChange::untracked_file(&path, lines)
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

    fn older_path(&self, path: &str) -> Result<Option<&str>, PortError> {
        let resolved = self.resolved()?;
        if resolved.older.is_some() {
            return Ok(None);
        }
        if self.older_path_of_renamed.get().is_none() {
            let renamed = self.renamed(resolved)?;
            let _ = self.older_path_of_renamed.set(renamed);
        }
        Ok(self
            .older_path_of_renamed
            .get()
            .and_then(|renamed| renamed.get(path))
            .map(String::as_str))
    }

    fn renamed(&self, resolved: &Resolved) -> Result<IndexMap<String, String>, PortError> {
        let mut asked = vec![
            "diff",
            "--name-status",
            "--find-renames",
            "--diff-filter=R",
            "-z",
            resolved.from.as_str(),
        ];
        asked.extend(resolved.tip.as_deref());
        asked.push("--");
        let listed = run(&self.folder, &asked)?.unwrap_or_default();
        let words: Vec<String> = listed
            .split(|byte| *byte == 0)
            .map(|word| String::from_utf8_lossy(word).to_string())
            .collect();
        Ok(words
            .chunks_exact(3)
            .map(|entry| (entry[2].clone(), entry[1].clone()))
            .collect())
    }

    fn newer_patch(&self, path: &str, context: u32) -> Result<String, PortError> {
        let resolved = self.resolved()?;
        let paths: Vec<&str> = self.older_path(path)?.into_iter().chain([path]).collect();
        let tracked = self.diff_text(
            &resolved.from,
            resolved.tip.as_deref(),
            context,
            Renames::Found,
            &paths,
        )?;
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
            Renames::AsTwoFiles,
            &[],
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
            Renames::AsTwoFiles,
            &[path],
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
            Renames::AsTwoFiles,
            &[],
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
    fn open(&self, folder: &Path, comparison: &Comparison) -> Box<dyn Checkout> {
        Box::new(GitRepo::open(folder, comparison, &self.ceilings))
    }

    fn remove_exports(&self, in_use: &[PathBuf]) {
        let Ok(entries) = std::fs::read_dir(&self.ceilings) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let exporting = entry.file_name().to_string_lossy().contains(".partial-");
            if !exporting && !in_use.contains(&path) {
                let _ = std::fs::remove_dir_all(&path);
            }
        }
    }
}

impl Repo for GitRepo {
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

    fn changes(&self) -> Result<Vec<FileChange>, PortError> {
        let resolved = self.resolved()?;
        if let Some(older) = &resolved.older {
            return self.rebased_changes(older);
        }
        let diff = self.diff_text(
            &resolved.from,
            resolved.tip.as_deref(),
            0,
            Renames::Found,
            &[],
        )?;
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
        let blob = format!("{commit}:{}", self.older_path(path)?.unwrap_or(path));
        Ok(run(&self.folder, &["show", &blob])?.and_then(lines_of))
    }

    fn newer_lines(&self, path: &str) -> Result<Option<Vec<String>>, PortError> {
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
}

impl Checkout for GitRepo {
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

    fn reading_folder(&self) -> Result<PathBuf, PortError> {
        if self.reads_working_tree {
            return Ok(self.folder.clone());
        }
        match &self.resolved()?.tip {
            None => Ok(self.folder.clone()),
            Some(tip) => exported(&self.folder, tip, &self.ceilings),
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

    fn fixed_commits(&self) -> Option<String> {
        if self.reads_working_tree {
            return None;
        }
        let resolved = self.resolved().ok()?;
        let tip = resolved.tip.as_deref()?;
        Some(match &resolved.older {
            None => format!("{}..{tip}", resolved.from),
            Some(older) => format!("{}..{} {}..{tip}", older.from, older.tip, resolved.from),
        })
    }

    fn marks(&self) -> Result<Marks, PortError> {
        let resolved = self.resolved()?;
        let older = match &resolved.older {
            Some(older) => rev_list(&self.folder, &format!("{}..{}", older.from, older.tip))?,
            None => Vec::new(),
        };
        Ok(match &resolved.chosen {
            Some(chosen) => Marks {
                newer: chosen.applied.clone(),
                older,
                skipped: chosen.skipped.clone(),
                uncommitted: chosen.uncommitted,
            },
            None => Marks {
                newer: rev_list(
                    &self.folder,
                    &format!(
                        "{}..{}",
                        resolved.from,
                        resolved.tip.as_deref().unwrap_or(HEAD)
                    ),
                )?,
                older,
                skipped: Vec::new(),
                uncommitted: resolved.tip.is_none(),
            },
        })
    }
}
