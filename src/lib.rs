pub mod api;
pub mod cli;
pub mod common;
pub mod domain;
pub mod infra;
pub mod service;
pub mod state;

use state::AppState;

pub fn run(repo_path: Option<&str>) {
    let state = AppState::default();
    if let Some(path) = repo_path {
        match service::repo_service::open(path) {
            Ok(repo) => state.set_repo(repo),
            Err(error) => eprintln!("obelus: {error}"),
        }
    }
    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![api::commands::call])
        .run(tauri::generate_context!())
        .expect("the Obelus window opens");
}
