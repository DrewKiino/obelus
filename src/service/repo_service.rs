use std::path::{Path, PathBuf};

use crate::common::error::AppError;
use crate::domain::repo::Repo;
use crate::infra::git::{git_succeeded, run_git, GitAccess};

fn trimmed_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim_end_matches('\n').to_string()
}

fn optional_answer(root: &Path, args: &[&str]) -> Result<Option<String>, AppError> {
    let output = run_git(root, GitAccess::Read, args, None)?;
    Ok(output.succeeded().then(|| trimmed_text(&output.stdout)).filter(|answer| !answer.is_empty()))
}

pub fn open(path: &str) -> Result<Repo, AppError> {
    let asked = Path::new(path);
    if !asked.is_dir() {
        return Err(AppError::NotFound(format!("folder {path}")));
    }
    let places = trimmed_text(&git_succeeded(asked, GitAccess::Read, &["rev-parse", "--show-toplevel", "--absolute-git-dir"], None)?);
    let mut lines = places.lines();
    let root = PathBuf::from(lines.next().ok_or_else(|| AppError::Git("rev-parse gave no top level".to_string()))?);
    let git_dir = PathBuf::from(lines.next().ok_or_else(|| AppError::Git("rev-parse gave no git dir".to_string()))?);
    let branch = optional_answer(&root, &["symbolic-ref", "--short", "-q", "HEAD"])?;
    let head = optional_answer(&root, &["rev-parse", "-q", "--verify", "HEAD"])?;
    Ok(Repo { root, git_dir, branch, head })
}
