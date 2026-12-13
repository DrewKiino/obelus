use crate::common::error::AppError;
use crate::domain::ids::{HunkKey, LineId, ViewId};
use crate::state::AppState;

const LANE: &str = "S1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchAction {
    Stage,
    Unstage,
    Discard,
}

impl PatchAction {
    fn hunk_command(self) -> &'static str {
        match self {
            PatchAction::Stage => "stage_hunk",
            PatchAction::Unstage => "unstage_hunk",
            PatchAction::Discard => "discard_hunk",
        }
    }

    fn lines_command(self) -> &'static str {
        match self {
            PatchAction::Stage => "stage_lines",
            PatchAction::Unstage => "unstage_lines",
            PatchAction::Discard => "discard_lines",
        }
    }
}

pub fn apply_hunk(_state: &AppState, action: PatchAction, _view: ViewId, _hunk: HunkKey) -> Result<(), AppError> {
    Err(AppError::NotBuilt { command: action.hunk_command(), lane: LANE })
}

pub fn apply_lines(_state: &AppState, action: PatchAction, _view: ViewId, _hunk: HunkKey, _lines: &[LineId]) -> Result<(), AppError> {
    Err(AppError::NotBuilt { command: action.lines_command(), lane: LANE })
}
