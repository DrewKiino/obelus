use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use crate::api::dto::{NoArgs, ViewErrorArgs};
use crate::api::{diff, history, repo, stage, status};
use crate::common::error::AppError;
use crate::service::stage_service::PatchAction;
use crate::state::AppState;

pub const COMMANDS: [&str; 18] = [
    "open_repo",
    "repo",
    "status",
    "diff_outline",
    "diff_rows",
    "stage_file",
    "unstage_file",
    "stage_hunk",
    "unstage_hunk",
    "discard_hunk",
    "stage_lines",
    "unstage_lines",
    "discard_lines",
    "undo_discard",
    "commit",
    "history",
    "report_view_error",
    "view_started",
];

fn answered<A: DeserializeOwned, T: Serialize>(args_json: &str, handler: impl FnOnce(A) -> Result<T, AppError>) -> Result<Value, AppError> {
    let args = serde_json::from_str(args_json).map_err(|error| AppError::Invalid(format!("arguments: {error}")))?;
    let answer = handler(args)?;
    serde_json::to_value(answer).map_err(|error| AppError::Invalid(format!("answer: {error}")))
}

fn report_view_error(args: ViewErrorArgs) -> Result<(), AppError> {
    eprintln!("obelus view error: {} ({}:{})", args.message, args.source.unwrap_or_default(), args.line.unwrap_or_default());
    Ok(())
}

pub fn dispatch(state: &AppState, command: &str, args_json: &str) -> Result<Value, AppError> {
    match command {
        "open_repo" => answered(args_json, |args| repo::open_repo(state, args)),
        "repo" => answered(args_json, |args| repo::repo(state, args)),
        "status" => answered(args_json, |args| status::status(state, args)),
        "diff_outline" => answered(args_json, |args| diff::diff_outline(state, args)),
        "diff_rows" => answered(args_json, |args| diff::diff_rows(state, args)),
        "stage_file" => answered(args_json, |args| status::stage_file(state, args)),
        "unstage_file" => answered(args_json, |args| status::unstage_file(state, args)),
        "stage_hunk" => answered(args_json, |args| stage::hunk(state, PatchAction::Stage, args)),
        "unstage_hunk" => answered(args_json, |args| stage::hunk(state, PatchAction::Unstage, args)),
        "discard_hunk" => answered(args_json, |args| stage::hunk(state, PatchAction::Discard, args)),
        "stage_lines" => answered(args_json, |args| stage::lines(state, PatchAction::Stage, args)),
        "unstage_lines" => answered(args_json, |args| stage::lines(state, PatchAction::Unstage, args)),
        "discard_lines" => answered(args_json, |args| stage::lines(state, PatchAction::Discard, args)),
        "undo_discard" => answered(args_json, |args| stage::undo_discard(state, args)),
        "commit" => answered(args_json, |args| stage::commit(state, args)),
        "history" => answered(args_json, |args| history::history(state, args)),
        "report_view_error" => answered(args_json, report_view_error),
        "view_started" => answered(args_json, |_: NoArgs| {
            eprintln!("obelus view started");
            Ok(())
        }),
        _ => Err(AppError::NotFound(format!("command {command}"))),
    }
}

#[tauri::command]
pub async fn call(state: tauri::State<'_, AppState>, command: String, args_json: String) -> Result<Value, AppError> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || dispatch(&state, &command, &args_json))
        .await
        .map_err(|error| AppError::Invalid(error.to_string()))?
}
