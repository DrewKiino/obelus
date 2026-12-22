use std::path::Path;

use uml::PortError;

use crate::domain::ports::{DEFAULT_BRANCH, Histories, Logged, LoggedCommit, RefKind, RefName};

use super::git::run;

const FIELD_SEPARATOR: u8 = 0x1f;
const LOG_FORMAT: &str = "--format=%H%x1f%P%x1f%an%x1f%at%x1f%D%x1f%s";
const HEAD_POINTER: &str = "HEAD -> ";
const HEAD_ALONE: &str = "HEAD";
const TAG_PREFIX: &str = "tag: refs/tags/";
const BRANCH_PREFIX: &str = "refs/heads/";
const REMOTE_PREFIX: &str = "refs/remotes/";
const SYMBOLIC_HEAD_SUFFIX: &str = "/HEAD";

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim().to_string()
}

fn answer(folder: &Path, args: &[&str]) -> Result<Option<String>, PortError> {
    Ok(run(folder, args)?
        .map(|bytes| text(&bytes))
        .filter(|answer| !answer.is_empty()))
}

fn ref_of(decoration: &str) -> Option<RefName> {
    let decoration = decoration.strip_prefix(HEAD_POINTER).unwrap_or(decoration);
    let (name, kind) = if let Some(name) = decoration.strip_prefix(TAG_PREFIX) {
        (name, RefKind::Tag)
    } else if let Some(name) = decoration.strip_prefix(BRANCH_PREFIX) {
        (name, RefKind::Branch)
    } else if let Some(name) = decoration.strip_prefix(REMOTE_PREFIX) {
        (name, RefKind::Remote)
    } else {
        return None;
    };
    (!name.ends_with(SYMBOLIC_HEAD_SUFFIX)).then(|| RefName {
        name: name.to_string(),
        kind,
    })
}

fn refs_of(decorations: &str) -> Vec<RefName> {
    decorations
        .split(", ")
        .filter(|decoration| !decoration.is_empty() && *decoration != HEAD_ALONE)
        .filter_map(ref_of)
        .collect()
}

fn commit_of(record: &[u8]) -> Option<LoggedCommit> {
    let fields: Vec<&[u8]> = record.splitn(6, |byte| *byte == FIELD_SEPARATOR).collect();
    let [id, parents, author, time, decorations, subject] = fields[..] else {
        return None;
    };
    Some(LoggedCommit {
        id: text(id),
        parents: text(parents)
            .split_whitespace()
            .map(str::to_string)
            .collect(),
        subject: text(subject),
        author: text(author),
        time: text(time).parse().unwrap_or(0),
        refs: refs_of(&text(decorations)),
    })
}

pub struct GitHistories;

impl Histories for GitHistories {
    fn signature(&self, folder: &Path) -> Result<Vec<u8>, PortError> {
        let mut signature = run(folder, &["symbolic-ref", "-q", HEAD_ALONE])?.unwrap_or_default();
        signature
            .extend(run(folder, &["rev-parse", "-q", "--verify", HEAD_ALONE])?.unwrap_or_default());
        signature.extend(
            run(
                folder,
                &["for-each-ref", "--format=%(objectname) %(refname)"],
            )?
            .unwrap_or_default(),
        );
        Ok(signature)
    }

    fn logged(&self, folder: &Path) -> Result<Logged, PortError> {
        let Some(head) = answer(folder, &["rev-parse", "-q", "--verify", HEAD_ALONE])? else {
            return Ok(Logged::default());
        };
        let log = run(
            folder,
            &[
                "-c",
                "log.showSignature=false",
                "log",
                "-z",
                "--topo-order",
                "--decorate-refs=refs/heads",
                "--decorate-refs=refs/remotes",
                "--decorate-refs=refs/tags",
                "--decorate=full",
                LOG_FORMAT,
                HEAD_ALONE,
                "--branches",
                "--remotes",
                "--tags",
            ],
        )?
        .ok_or_else(|| PortError(format!("git log failed in {}", folder.display())))?;
        Ok(Logged {
            commits: log
                .split(|byte| *byte == 0)
                .filter(|record| !record.is_empty())
                .filter_map(commit_of)
                .collect(),
            head: Some(head),
            branch: answer(folder, &["symbolic-ref", "-q", "--short", HEAD_ALONE])?,
            upstream: answer(folder, &["rev-parse", "--abbrev-ref", "@{upstream}"])?,
            default: answer(
                folder,
                &[
                    "rev-parse",
                    "-q",
                    "--verify",
                    &format!("{DEFAULT_BRANCH}^{{commit}}"),
                ],
            )?,
        })
    }
}
