use std::fs::File;
use std::io::{IsTerminal, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Arc, OnceLock};

use serde_json::{Value, json};
use tauri::http::{Request, Response, StatusCode, header::CONTENT_TYPE};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{
    ActivationPolicy, App, AppHandle, Emitter, Manager, RunEvent, State, TitleBarStyle, WebviewUrl,
    WebviewWindowBuilder, WindowEvent,
};

use crate::api::calls::{Engine, Published};
use crate::api::dto::protocol::SHOW_WINDOW;
use crate::api::{client, page, socket};
use crate::common::paths::Paths;
use crate::infra::git::GitRepos;
use crate::infra::highlight::TreeSitter;
use crate::infra::history::GitHistories;
use crate::infra::languages::LanguageServers;
use crate::infra::link_store::SqliteLinks;
use crate::infra::login_path;
use crate::infra::machine::own_name;
use crate::infra::settings::SqliteSettings;
use crate::infra::ssh::Ssh;
use crate::infra::store::SqliteStore;
use crate::infra::watcher::FileChanges;
use crate::service::link_service::{LinkPorts, Links};
use crate::service::watch_service::{Ports, Watching};

pub const HELPER_FLAG: &str = "--helper";
pub const READY: &str = "ready";
const MAIN_WINDOW: &str = "main";
const SCHEME: &str = "obelus";
const PAGE_URL: &str = "obelus://localhost/index.html";
const CHANGED_EVENT: &str = "changed";
const TRAY_ID: &str = "obelus";
const OPEN_ITEM: &str = "open";
const QUIT_ITEM: &str = "quit";
const TRAY_IMAGE: &[u8] = include_bytes!("../../icons/tray.png");
const WINDOW_WIDTH: f64 = 1440.0;
const WINDOW_HEIGHT: f64 = 900.0;
const SMALLEST_WIDTH: f64 = 900.0;
const SMALLEST_HEIGHT: f64 = 560.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Opening {
    Window,
    Helper,
}

pub fn opening(arguments: &[String]) -> Option<Opening> {
    match arguments {
        [flag] if flag == HELPER_FLAG => Some(Opening::Helper),
        [] if !std::io::stdin().is_terminal() => Some(Opening::Window),
        _ => None,
    }
}

#[tauri::command]
async fn call(
    engine: State<'_, Engine>,
    command: String,
    arguments: Value,
) -> Result<String, String> {
    let engine = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || engine.answer(&command, &arguments))
        .await
        .map_err(|error| error.to_string())?
}

fn announce_ready() {
    let mut stdout = std::io::stdout();
    let _ = writeln!(stdout, "{READY}").and_then(|()| stdout.flush());
}

fn page_response(request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    match page::file(request.uri().path()) {
        Some((content_type, body)) => Response::builder()
            .header(CONTENT_TYPE, content_type)
            .body(body.into_owned().into_bytes()),
        None => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Vec::new()),
    }
    .unwrap_or_default()
}

fn build_window(app: &AppHandle) -> Result<(), String> {
    let url = PAGE_URL.parse().map_err(|error| format!("{error}"))?;
    WebviewWindowBuilder::new(app, MAIN_WINDOW, WebviewUrl::CustomProtocol(url))
        .title("Obelus")
        .hidden_title(true)
        .title_bar_style(TitleBarStyle::Overlay)
        .inner_size(WINDOW_WIDTH, WINDOW_HEIGHT)
        .min_inner_size(SMALLEST_WIDTH, SMALLEST_HEIGHT)
        .disable_drag_drop_handler()
        .build()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn show_window(app: &AppHandle) {
    let _ = app.set_activation_policy(ActivationPolicy::Regular);
    match app.get_webview_window(MAIN_WINDOW) {
        Some(window) => {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
        None => {
            if let Err(error) = build_window(app) {
                eprintln!("obelus: the window would not open: {error}");
            }
        }
    }
}

fn close_window(app: &AppHandle) {
    match app.get_webview_window(MAIN_WINDOW) {
        Some(window) => {
            let _ = window.close();
        }
        None => {
            let _ = app.set_activation_policy(ActivationPolicy::Accessory);
        }
    }
}

fn add_tray(app: &App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, OPEN_ITEM, "Open Obelus", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT_ITEM, "Quit Obelus", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &PredefinedMenuItem::separator(app)?, &quit])?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon_templated(Image::from_bytes(TRAY_IMAGE)?)
        .tooltip("Obelus")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().as_ref() {
            OPEN_ITEM => show_window(app),
            QUIT_ITEM => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(())
}

fn engine(paths: &Paths, window_host: Arc<OnceLock<AppHandle>>) -> Result<Engine, String> {
    let store = SqliteStore::open(&paths.store()).map_err(|error| error.0)?;
    let refresh_window: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        if let Some(app) = window_host.get() {
            let _ = app.emit(CHANGED_EVENT, ());
        }
    });
    let publishing = Arc::new(OnceLock::<Links>::new());
    let refresh = refresh_window.clone();
    let publish = publishing.clone();
    let watching = Watching::new(
        Ports {
            store: Box::new(store),
            repos: Box::new(GitRepos::new(&paths.ceilings())),
            languages: Box::new(LanguageServers {
                swift_cache: paths.swift_cache(),
            }),
            changes: Box::new(FileChanges),
            highlighter: Box::new(TreeSitter::new()),
            histories: Box::new(GitHistories),
        },
        Box::new(move || {
            refresh();
            if let Some(links) = publish.get() {
                links.publish();
            }
        }),
    );
    let links = Links::new(
        own_name(),
        LinkPorts {
            store: Box::new(SqliteLinks::open(&paths.store()).map_err(|error| error.0)?),
            dialer: Box::new(Ssh),
            publisher: Box::new(Published {
                watching: watching.clone(),
            }),
        },
        Box::new(move || refresh_window()),
    );
    let _ = publishing.set(links.clone());
    watching.restore().map_err(|error| error.0)?;
    let settings = Arc::new(SqliteSettings::open(&paths.store()).map_err(|error| error.0)?);
    links.restore().map_err(|error| error.0)?;
    Ok(Engine {
        watching,
        settings,
        links,
    })
}

fn hand_to_running(paths: &Paths, opening: Opening) -> Result<(), String> {
    match opening {
        Opening::Window => client::call(paths, SHOW_WINDOW, json!({})).map(|_| ()),
        Opening::Helper => {
            announce_ready();
            Ok(())
        }
    }
}

pub fn run(opening: Opening) -> Result<(), String> {
    let paths = Paths::from_home()?;
    let folder = paths.folder();
    std::fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let start = File::create(paths.start_lock())
        .map_err(|error| format!("{}: {error}", paths.start_lock().display()))?;
    start.lock().map_err(|error| error.to_string())?;
    if UnixStream::connect(paths.socket()).is_ok() {
        return hand_to_running(&paths, opening);
    }
    login_path::adopt();
    let _ = std::fs::remove_file(paths.socket());
    let control = UnixListener::bind(paths.socket())
        .map_err(|error| format!("{}: {error}", paths.socket().display()))?;
    std::fs::write(paths.pid(), std::process::id().to_string())
        .map_err(|error| error.to_string())?;
    let window_host = Arc::new(OnceLock::new());
    let engine = engine(&paths, window_host.clone())?;
    let mut start = Some(start);
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .register_uri_scheme_protocol(SCHEME, |_, request| page_response(&request))
        .manage(engine.clone())
        .invoke_handler(tauri::generate_handler![call])
        .setup(move |app| {
            let _ = window_host.set(app.handle().clone());
            let shower = app.handle().clone();
            let links = engine.links.clone();
            socket::listen(
                control,
                move |tool, arguments| {
                    if tool == SHOW_WINDOW {
                        let host = shower.clone();
                        let _ = shower.run_on_main_thread(move || show_window(&host));
                        return Ok(String::new());
                    }
                    engine.answer(tool, arguments)
                },
                move |wire| links.accept(wire),
            );
            add_tray(app)?;
            match opening {
                Opening::Window => show_window(app.handle()),
                Opening::Helper => app.set_activation_policy(ActivationPolicy::Accessory),
            }
            announce_ready();
            drop(start.take());
            Ok(())
        })
        .build(tauri::generate_context!())
        .map_err(|error| error.to_string())?;
    app.run(|app, event| match event {
        RunEvent::WindowEvent {
            label,
            event: WindowEvent::Destroyed,
            ..
        } if label == MAIN_WINDOW => {
            let _ = app.set_activation_policy(ActivationPolicy::Accessory);
        }
        RunEvent::ExitRequested {
            api, code: None, ..
        } => {
            api.prevent_exit();
            close_window(app);
        }
        RunEvent::Reopen { .. } => show_window(app),
        _ => {}
    });
    Ok(())
}
