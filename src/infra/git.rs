use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use diff::{FileChange, parse_unified_zero};
use uml::{Liveness, PortError, Range, Repo, Repos};

const PUSHED: &str = "@{upstream}";
const HEAD: &str = "HEAD";

pub struct GitRepo {
    folder: PathBuf,
    range: Range,
    floor: Result<String, PortError>,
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

impl GitRepo {
    pub fn open(folder: &Path, range: &Range, ceilings: &Path) -> GitRepo {
        GitRepo {
            folder: folder.to_path_buf(),
            range: range.clone(),
            floor: floor_of(folder, range),
            ceilings: ceilings.to_path_buf(),
        }
    }

    pub fn resolve_commit(folder: &Path, revision: &str) -> Result<String, PortError> {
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

    fn untracked(&self) -> Result<Vec<FileChange>, PortError> {
        let listed = run(
            &self.folder,
            &["ls-files", "--others", "--exclude-standard", "-z"],
        )?
        .unwrap_or_default();
        let mut changes = Vec::new();
        for path in listed
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
        {
            let path = String::from_utf8_lossy(path).to_string();
            let lines = std::fs::read(self.folder.join(&path))
                .ok()
                .and_then(lines_of)
                .map_or(0, |lines| lines.len());
            changes.push(FileChange::added_file(&path, lines));
        }
        Ok(changes)
    }
}

fn floor_of(folder: &Path, range: &Range) -> Result<String, PortError> {
    if let Some(floor) = &range.floor {
        return Ok(floor.clone());
    }
    let tip = range.ceiling.as_deref().unwrap_or(HEAD);
    run(folder, &["merge-base", tip, PUSHED])?
        .map(|sha| text(sha).trim().to_string())
        .filter(|sha| !sha.is_empty())
        .ok_or_else(|| {
            PortError(format!(
                "{} has no pushed commit to start from: push the branch or give a floor",
                folder.display()
            ))
        })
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
    fn resolve(&self, folder: &Path, revision: &str) -> Result<String, PortError> {
        GitRepo::resolve_commit(folder, revision)
    }

    fn open(&self, folder: &Path, range: &Range) -> Box<dyn Repo> {
        Box::new(GitRepo::open(folder, range, &self.ceilings))
    }
}

impl Repo for GitRepo {
    fn liveness(&self) -> Liveness {
        if !self.folder.is_dir() {
            return Liveness::Gone {
                reason: format!("{} no longer exists", self.folder.display()),
            };
        }
        match run(&self.folder, &["rev-parse", "--show-toplevel"]) {
            Ok(Some(_)) => {}
            _ => {
                return Liveness::Gone {
                    reason: format!("{} is no longer a git checkout", self.folder.display()),
                };
            }
        }
        for (end, commit) in [
            ("floor", &self.range.floor),
            ("ceiling", &self.range.ceiling),
        ] {
            let Some(commit) = commit else {
                continue;
            };
            let named = format!("{commit}^{{commit}}");
            if !matches!(run(&self.folder, &["cat-file", "-e", &named]), Ok(Some(_))) {
                return Liveness::Gone {
                    reason: format!("the {end} commit {commit} no longer exists"),
                };
            }
        }
        let branch = run(&self.folder, &["rev-parse", "--abbrev-ref", "HEAD"])
            .ok()
            .flatten()
            .map(|name| text(name).trim().to_string())
            .unwrap_or_default();
        Liveness::Live { branch }
    }

    fn floor(&self) -> Result<String, PortError> {
        self.floor.clone()
    }

    fn reading_folder(&self) -> Result<PathBuf, PortError> {
        match &self.range.ceiling {
            None => Ok(self.folder.clone()),
            Some(ceiling) => exported(&self.folder, ceiling, &self.ceilings),
        }
    }

    fn changes(&self) -> Result<Vec<FileChange>, PortError> {
        let floor = self.floor()?;
        let mut asked = vec![
            "diff",
            "-U0",
            "--no-color",
            "--no-ext-diff",
            "--no-renames",
            &floor,
        ];
        asked.extend(self.range.ceiling.as_deref());
        asked.push("--");
        let diff = run(&self.folder, &asked)?
            .ok_or_else(|| PortError(format!("git diff {floor} failed")))?;
        let mut changes = parse_unified_zero(&text(diff));
        if self.range.ceiling.is_none() {
            changes.extend(self.untracked()?);
        }
        Ok(changes)
    }

    fn baseline_lines(&self, path: &str) -> Result<Option<Vec<String>>, PortError> {
        let blob = format!("{}:{path}", self.floor()?);
        Ok(run(&self.folder, &["show", &blob])?.and_then(lines_of))
    }

    fn patch(&self, path: &str, context: u32) -> Result<String, PortError> {
        let floor = self.floor()?;
        let context = format!("-U{context}");
        let mut asked = vec![
            "diff",
            &context,
            "--no-color",
            "--no-ext-diff",
            "--no-renames",
            &floor,
        ];
        asked.extend(self.range.ceiling.as_deref());
        asked.extend(["--", path]);
        let tracked = run(&self.folder, &asked)?.map(text).unwrap_or_default();
        if !tracked.is_empty() || self.range.ceiling.is_some() || !self.folder.join(path).is_file()
        {
            return Ok(tracked);
        }
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.folder)
            .args([
                "diff",
                "--no-index",
                &context,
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

    fn folder_lines(&self, path: &str) -> Result<Option<Vec<String>>, PortError> {
        match &self.range.ceiling {
            None => Ok(std::fs::read(self.folder.join(path))
                .ok()
                .and_then(lines_of)),
            Some(ceiling) => {
                let blob = format!("{ceiling}:{path}");
                Ok(run(&self.folder, &["show", &blob])?.and_then(lines_of))
            }
        }
    }
}
