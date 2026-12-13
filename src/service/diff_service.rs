use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::Path;

use crate::common::error::AppError;
use crate::domain::diff::{DiffRequest, DiffSide, DiffView};
use crate::domain::diff_parse::{parse_raw_patch, Numbering};
use crate::domain::ids::ViewId;
use crate::infra::git::{git_succeeded, run_git, GitAccess};
use crate::state::AppState;

const NO_INDEX_DIFFERENCES_CODE: i32 = 1;
const EMPTY_SIDE: &str = "/dev/null";

fn shared_flags(request: &DiffRequest) -> Vec<OsString> {
    let mut flags: Vec<OsString> = ["--raw", "-p", "-z", "--src-prefix=a/", "--dst-prefix=b/", "--full-index", request.context.unified_flag(), "--no-color", "--word-diff=none", "--no-ext-diff", "--submodule=short"]
        .into_iter()
        .map(OsString::from)
        .collect();
    if request.ignore_whitespace {
        flags.push("--ignore-all-space".into());
    }
    flags
}

fn tracked_diff(root: &Path, request: &DiffRequest) -> Result<Vec<u8>, AppError> {
    let mut args: Vec<OsString> = vec!["diff".into()];
    if request.side == DiffSide::Staged {
        args.push("--cached".into());
    }
    args.extend(shared_flags(request));
    args.extend(["-C".into(), "-M".into()]);
    git_succeeded(root, GitAccess::Read, &args, None)
}

fn untracked_paths(root: &Path) -> Result<Vec<Vec<u8>>, AppError> {
    let listed = git_succeeded(root, GitAccess::Read, &["ls-files", "-z", "--others", "--exclude-standard"], None)?;
    Ok(listed.split(|byte| *byte == 0).filter(|path| !path.is_empty()).map(<[u8]>::to_vec).collect())
}

fn untracked_diff(root: &Path, request: &DiffRequest, path: Vec<u8>) -> Result<Vec<u8>, AppError> {
    let mut args: Vec<OsString> = vec!["diff".into(), "--no-index".into()];
    args.extend(shared_flags(request));
    args.extend(["--".into(), EMPTY_SIDE.into(), OsString::from_vec(path)]);
    let output = run_git(root, GitAccess::Read, &args, None)?;
    match output.code {
        Some(0) | Some(NO_INDEX_DIFFERENCES_CODE) => Ok(output.stdout),
        _ => Err(AppError::Git(output.stderr_text())),
    }
}

pub fn read_view(root: &Path, request: DiffRequest, id: ViewId) -> Result<DiffView, AppError> {
    let mut numbering = Numbering::default();
    let mut files = parse_raw_patch(&tracked_diff(root, &request)?, &mut numbering);
    if request.side == DiffSide::Unstaged {
        for path in untracked_paths(root)? {
            files.extend(parse_raw_patch(&untracked_diff(root, &request, path)?, &mut numbering));
        }
    }
    Ok(DiffView { id, request, files })
}

pub fn open_view(state: &AppState, request: DiffRequest) -> Result<ViewId, AppError> {
    let repo = state.open_repo()?;
    let id = state.views().next_id();
    let view = read_view(&repo.root, request, id)?;
    state.views().hold(view);
    Ok(id)
}
