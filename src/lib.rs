pub mod api;
pub mod check;
pub mod cli;
pub mod common;
pub mod domain;
pub mod infra;
pub mod service;
pub mod state;

use std::sync::Arc;

use serde::Serialize;
use tauri::Emitter;

use infra::watcher::ChangeArea;
use state::AppState;

const REPO_CHANGED_EVENT: &str = "repo-changed";
pub const HIDDEN_FLAG: &str = "--hidden";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RepoChanged {
    areas: Vec<ChangeArea>,
}

pub fn run(repo_path: Option<&str>, hidden: bool) {
    let state = AppState::default();
    if let Some(path) = repo_path {
        match service::repo_service::open(path) {
            Ok(repo) => state.set_repo(repo),
            Err(error) => eprintln!("obelus: {error}"),
        }
    }
    let watched_state = state.clone();
    let mut context = tauri::generate_context!();
    if hidden {
        for window in &mut context.config_mut().app.windows {
            window.visible = false;
            window.focus = false;
        }
    }
    tauri::Builder::default()
        .manage(state)
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            if hidden {
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            }
            let handle = app.handle().clone();
            watched_state.listen_for_changes(Arc::new(move |areas| {
                if let Err(error) = handle.emit(REPO_CHANGED_EVENT, RepoChanged { areas }) {
                    eprintln!("obelus: {error}");
                }
            }));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![api::commands::call])
        .run(context)
        .expect("the Obelus window opens");
}
