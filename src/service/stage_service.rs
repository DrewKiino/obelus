use std::collections::HashSet;

use crate::common::error::AppError;
use crate::domain::diff::{DiffFile, DiffSide, DiffView, Hunk};
use crate::domain::ids::{HunkKey, LineId, ViewId};
use crate::domain::patch::{build_patch, PatchMode, Selection};
use crate::infra::git::{git_succeeded, GitAccess};
use crate::service::discard_undo_service;
use crate::state::AppState;

const IGNORE_WHITESPACE_FLAG: &str = "--ignore-whitespace";
const NO_WHITESPACE_WARNINGS_FLAG: &str = "--whitespace=nowarn";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchAction {
    Stage,
    Unstage,
    Discard,
}

impl PatchAction {
    fn mode(self) -> PatchMode {
        match self {
            PatchAction::Stage => PatchMode::Index,
            PatchAction::Unstage | PatchAction::Discard => PatchMode::Worktree,
        }
    }

    fn view_side(self) -> DiffSide {
        match self {
            PatchAction::Stage | PatchAction::Discard => DiffSide::Unstaged,
            PatchAction::Unstage => DiffSide::Staged,
        }
    }

    fn apply_flags(self) -> &'static [&'static str] {
        match self {
            PatchAction::Stage => &["--cached"],
            PatchAction::Unstage => &["--cached", "--reverse"],
            PatchAction::Discard => &["--reverse"],
        }
    }
}

pub struct BuiltPatch {
    pub bytes: Vec<u8>,
    pub ignore_whitespace: bool,
}

fn found_hunk(view: &DiffView, key: HunkKey) -> Result<(&DiffFile, &Hunk), AppError> {
    view.files
        .iter()
        .find_map(|file| file.hunks.iter().find(|hunk| hunk.key == key).map(|hunk| (file, hunk)))
        .ok_or_else(|| AppError::Invalid(format!("view {} has no hunk {}", view.id.0, key.0)))
}

fn built_patch(state: &AppState, action: PatchAction, view: ViewId, hunk: HunkKey, selection: Selection) -> Result<BuiltPatch, AppError> {
    let views = state.views();
    let held = views.held.get(&view).ok_or_else(|| AppError::Stale(format!("view {}", view.0)))?;
    if held.request.side != action.view_side() {
        return Err(AppError::Invalid(format!("view {} shows the other side", view.0)));
    }
    let (file, hunk) = found_hunk(held, hunk)?;
    if let Selection::Lines(ids) = &selection {
        let hunk_ids: HashSet<LineId> = file.lines[hunk.lines.clone()].iter().map(|line| line.id).collect();
        if let Some(outside) = ids.iter().find(|id| !hunk_ids.contains(id)) {
            return Err(AppError::Invalid(format!("line {} is not in hunk {}", outside.0, hunk.key.0)));
        }
    }
    let bytes = build_patch(file, hunk, selection, action.mode()).ok_or_else(|| AppError::Invalid("no changed line is selected".to_string()))?;
    Ok(BuiltPatch { bytes, ignore_whitespace: held.request.ignore_whitespace })
}

pub fn apply_args(leading: &[&'static str], ignore_whitespace: bool) -> Vec<&'static str> {
    let mut args = vec!["apply"];
    args.extend_from_slice(leading);
    args.push(NO_WHITESPACE_WARNINGS_FLAG);
    if ignore_whitespace {
        args.push(IGNORE_WHITESPACE_FLAG);
    }
    args.push("-");
    args
}

fn applied(state: &AppState, action: PatchAction, patch: BuiltPatch) -> Result<(), AppError> {
    let repo = state.open_repo()?;
    let args = apply_args(action.apply_flags(), patch.ignore_whitespace);
    if action != PatchAction::Discard {
        return git_succeeded(&repo.root, GitAccess::Write, &args, Some(&patch.bytes)).map(|_| ());
    }
    let saved = discard_undo_service::save_discard(&repo, &patch)?;
    git_succeeded(&repo.root, GitAccess::Write, &args, Some(&patch.bytes)).map(|_| ()).inspect_err(|_| discard_undo_service::forget(&saved))
}

pub fn apply_hunk(state: &AppState, action: PatchAction, view: ViewId, hunk: HunkKey) -> Result<(), AppError> {
    let patch = built_patch(state, action, view, hunk, Selection::WholeHunk)?;
    applied(state, action, patch)
}

pub fn apply_lines(state: &AppState, action: PatchAction, view: ViewId, hunk: HunkKey, lines: &[LineId]) -> Result<(), AppError> {
    let selected: HashSet<LineId> = lines.iter().copied().collect();
    let patch = built_patch(state, action, view, hunk, Selection::Lines(&selected))?;
    applied(state, action, patch)
}
