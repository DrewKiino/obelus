use std::path::Path;

use crate::common::error::AppError;
use crate::domain::commit::Commit;
use crate::domain::graph::{laid_out_rows, GraphRow, LaidOutCommit};
use crate::infra::git::{git_succeeded, run_git, GitAccess};
use crate::state::AppState;

const MOST_COMMITS: &str = "-n50000";
const FIELD_SEPARATOR: u8 = 0x1f;
const LOG_FORMAT: &str = "--format=%H%x1f%P%x1f%an%x1f%at%x1f%D%x1f%s";
const HEAD_POINTER: &str = "HEAD -> ";
const HEAD_ALONE: &str = "HEAD";

fn refs_signature(root: &Path) -> Result<Vec<u8>, AppError> {
    let mut signature = run_git(root, GitAccess::Read, &["rev-parse", "-q", "--verify", "HEAD"], None)?.stdout;
    signature.extend(git_succeeded(root, GitAccess::Read, &["for-each-ref", "--format=%(objectname) %(refname)"], None)?);
    Ok(signature)
}

fn text(field: &[u8]) -> String {
    String::from_utf8_lossy(field).into_owned()
}

fn ref_names(decoration: &str) -> Vec<String> {
    decoration
        .split(", ")
        .filter(|name| !name.is_empty() && *name != HEAD_ALONE)
        .map(|name| name.strip_prefix(HEAD_POINTER).unwrap_or(name).to_string())
        .collect()
}

fn parsed_commit(record: &[u8]) -> Option<Commit> {
    let fields: Vec<&[u8]> = record.splitn(6, |byte| *byte == FIELD_SEPARATOR).collect();
    let [id, parents, author, time, decoration, title] = fields[..] else { return None };
    Some(Commit {
        id: text(id),
        parents: text(parents).split_whitespace().map(str::to_string).collect(),
        title: text(title),
        author: text(author),
        time: text(time).parse().unwrap_or(0),
        refs: ref_names(&text(decoration)),
        graph: GraphRow::default(),
    })
}

fn read_history(root: &Path) -> Result<Vec<Commit>, AppError> {
    let has_head = run_git(root, GitAccess::Read, &["rev-parse", "-q", "--verify", "HEAD"], None)?.succeeded();
    if !has_head {
        return Ok(Vec::new());
    }
    let log = git_succeeded(root, GitAccess::Read, &["-c", "log.showSignature=false", "log", "-z", "--topo-order", MOST_COMMITS, "--decorate-refs=refs/heads", "--decorate-refs=refs/remotes", "--decorate-refs=refs/tags", "--decorate=short", LOG_FORMAT, "HEAD"], None)?;
    let mut commits: Vec<Commit> = log.split(|byte| *byte == 0).filter(|record| !record.is_empty()).filter_map(parsed_commit).collect();
    let laid_out: Vec<LaidOutCommit> = commits.iter().map(|commit| LaidOutCommit { id: &commit.id, parents: &commit.parents }).collect();
    let rows = laid_out_rows(&laid_out);
    for (commit, row) in commits.iter_mut().zip(rows) {
        commit.graph = row;
    }
    Ok(commits)
}

pub fn history(state: &AppState, from: u32, count: u32) -> Result<(u32, Vec<Commit>), AppError> {
    let repo = state.open_repo()?;
    let signature = refs_signature(&repo.root)?;
    let mut cache = state.history();
    if cache.refs_signature != signature || cache.commits.is_empty() {
        cache.commits = read_history(&repo.root)?;
        cache.refs_signature = signature;
    }
    let total = cache.commits.len() as u32;
    let page = cache.commits.iter().skip(from as usize).take(count as usize).cloned().collect();
    Ok((total, page))
}
