use serde_json::Value;

use crate::common::error::AppError;
use crate::state::AppState;

pub fn dispatch(_state: &AppState, command: &str, _args_json: &str) -> Result<Value, AppError> {
    Err(AppError::NotFound(format!("command {command}")))
}

#[tauri::command]
pub async fn call(state: tauri::State<'_, AppState>, command: String, args_json: String) -> Result<Value, AppError> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || dispatch(&state, &command, &args_json))
        .await
        .map_err(|error| AppError::Invalid(error.to_string()))?
}
