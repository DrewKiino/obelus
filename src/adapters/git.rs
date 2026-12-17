use std::path::{Path, PathBuf};
use std::process::Command;

use diff_core::diff::{FileChange, parse_unified_zero};
use diff_core::{Liveness, PortError, Repo, Repos};

pub struct GitRepo {
    folder: PathBuf,
    baseline: String,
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
    pub fn new(folder: &Path, baseline: &str) -> GitRepo {
        GitRepo {
            folder: folder.to_path_buf(),
            baseline: baseline.to_string(),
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

pub struct GitRepos;

impl Repos for GitRepos {
    fn resolve(&self, folder: &Path, revision: &str) -> Result<String, PortError> {
        GitRepo::resolve_commit(folder, revision)
    }

    fn open(&self, folder: &Path, baseline: &str) -> Box<dyn Repo> {
        Box::new(GitRepo::new(folder, baseline))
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
        let baseline = format!("{}^{{commit}}", self.baseline);
        match run(&self.folder, &["cat-file", "-e", &baseline]) {
            Ok(Some(_)) => {}
            _ => {
                return Liveness::Gone {
                    reason: format!("the baseline commit {} no longer exists", self.baseline),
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

    fn changes(&self) -> Result<Vec<FileChange>, PortError> {
        let diff = run(
            &self.folder,
            &[
                "diff",
                "-U0",
                "--no-color",
                "--no-ext-diff",
                "--no-renames",
                &self.baseline,
                "--",
            ],
        )?
        .ok_or_else(|| PortError(format!("git diff {} failed", self.baseline)))?;
        let mut changes = parse_unified_zero(&text(diff));
        changes.extend(self.untracked()?);
        Ok(changes)
    }

    fn baseline_lines(&self, path: &str) -> Result<Option<Vec<String>>, PortError> {
        let blob = format!("{}:{path}", self.baseline);
        Ok(run(&self.folder, &["show", &blob])?.and_then(lines_of))
    }

    fn patch(&self, path: &str, context: u32) -> Result<String, PortError> {
        let context = format!("-U{context}");
        let tracked = run(
            &self.folder,
            &[
                "diff",
                &context,
                "--no-color",
                "--no-ext-diff",
                "--no-renames",
                &self.baseline,
                "--",
                path,
            ],
        )?
        .map(text)
        .unwrap_or_default();
        if !tracked.is_empty() || !self.folder.join(path).is_file() {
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
        Ok(std::fs::read(self.folder.join(path))
            .ok()
            .and_then(lines_of))
    }
}
