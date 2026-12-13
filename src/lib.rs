pub mod api;
pub mod cli;
pub mod common;
pub mod domain;
pub mod infra;
pub mod service;
pub mod state;

use state::AppState;

pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![api::commands::call])
        .run(tauri::generate_context!())
        .expect("the Obelus window opens");
}
