use std::path::Path;

use obelisk_protocol::{app_folder, socket_path, store_path};
use tauri::{Emitter, Manager, State};

use crate::adapters::changes::FileChanges;
use crate::adapters::git::GitRepos;
use crate::adapters::language::LanguageServers;
use crate::adapters::store::SqliteStore;
use crate::watching::{Ports, Shown, Watching};
use crate::{login_path, socket};

const WATCHES_CHANGED: &str = "watches-changed";

#[tauri::command]
fn watches(watching: State<'_, Watching>) -> Vec<Shown> {
    watching.shown()
}

#[tauri::command]
fn stop_watching(watching: State<'_, Watching>, id: String) -> Result<(), String> {
    watching.stop(&id).map_err(|error| error.0)
}

#[tauri::command]
fn drawing(
    watching: State<'_, Watching>,
    id: String,
    file: Option<String>,
) -> Result<String, String> {
    watching
        .drawing(&id, file.as_deref())
        .map_err(|error| error.0)
}

#[tauri::command]
fn font_faces() -> String {
    diff_core::font_faces_css()
}

fn open_watching(home: &Path, handle: tauri::AppHandle) -> Result<Watching, String> {
    std::fs::create_dir_all(app_folder(home))
        .map_err(|error| format!("{}: {error}", app_folder(home).display()))?;
    let store = SqliteStore::open(&store_path(home)).map_err(|error| error.0)?;
    let watching = Watching::new(
        Ports {
            store: Box::new(store),
            repos: Box::new(GitRepos),
            languages: Box::new(LanguageServers),
            changes: Box::new(FileChanges),
        },
        Box::new(move || {
            let _ = handle.emit(WATCHES_CHANGED, ());
        }),
    );
    socket::listen(&socket_path(home), watching.clone())?;
    watching.restore().map_err(|error| error.0)?;
    Ok(watching)
}

pub fn run() -> Result<(), String> {
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    login_path::adopt();
    tauri::Builder::default()
        .setup(move |app| {
            let watching = open_watching(Path::new(&home), app.handle().clone())?;
            app.manage(watching);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            watches,
            stop_watching,
            drawing,
            font_faces
        ])
        .run(tauri::generate_context!())
        .map_err(|error| error.to_string())
}
