const APP_COMMANDS: &[&str] = &["watches", "stop_watching", "drawing", "font_faces"];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(APP_COMMANDS)),
    )
    .expect("the app's commands and capabilities are valid");
}
