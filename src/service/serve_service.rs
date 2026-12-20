use std::fs::File;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;

use crate::api::calls::Engine;
use crate::api::events::Events;
use crate::api::{http, socket};
use crate::common::paths::Paths;
use crate::infra::git::GitRepos;
use crate::infra::highlight::TreeSitter;
use crate::infra::history::GitHistories;
use crate::infra::language::LanguageServers;
use crate::infra::login_path;
use crate::infra::settings::SqliteSettings;
use crate::infra::store::SqliteStore;
use crate::infra::watcher::FileChanges;
use crate::service::watch_service::{Ports, Watching};

pub const DEFAULT_PORT: u16 = 7337;
const KEY_BYTES: usize = 16;

fn page_key(paths: &Paths) -> Result<String, String> {
    if let Ok(key) = std::fs::read_to_string(paths.key())
        && !key.trim().is_empty()
    {
        return Ok(key.trim().to_string());
    }
    let mut bytes = [0u8; KEY_BYTES];
    File::open("/dev/urandom")
        .and_then(|mut random| random.read_exact(&mut bytes))
        .map_err(|error| format!("no random key: {error}"))?;
    let key: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    std::fs::write(paths.key(), &key)
        .map_err(|error| format!("{}: {error}", paths.key().display()))?;
    Ok(key)
}

fn announce(url: &str) -> Result<(), String> {
    let mut stdout = std::io::stdout();
    writeln!(stdout, "{url}")
        .and_then(|()| stdout.flush())
        .map_err(|error| error.to_string())
}

pub fn run(port: u16) -> Result<(), String> {
    let paths = Paths::from_home()?;
    let folder = paths.folder();
    std::fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let start = File::create(paths.start_lock())
        .map_err(|error| format!("{}: {error}", paths.start_lock().display()))?;
    start.lock().map_err(|error| error.to_string())?;
    if UnixStream::connect(paths.socket()).is_ok() {
        let url = std::fs::read_to_string(paths.url()).map_err(|error| error.to_string())?;
        return announce(url.trim());
    }
    login_path::adopt();
    let key = page_key(&paths)?;
    let page = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .map_err(|error| format!("port {port}: {error}"))?;
    let _ = std::fs::remove_file(paths.socket());
    let control = UnixListener::bind(paths.socket())
        .map_err(|error| format!("{}: {error}", paths.socket().display()))?;
    let url = format!("http://127.0.0.1:{port}/{key}/");
    std::fs::write(paths.url(), &url).map_err(|error| error.to_string())?;
    std::fs::write(paths.pid(), std::process::id().to_string())
        .map_err(|error| error.to_string())?;
    let store = SqliteStore::open(&paths.store()).map_err(|error| error.0)?;
    let events = Arc::new(Events::default());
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
        {
            let events = events.clone();
            Box::new(move || events.changed())
        },
    );
    watching.restore().map_err(|error| error.0)?;
    let settings = Arc::new(SqliteSettings::open(&paths.store()).map_err(|error| error.0)?);
    let engine = Engine { watching, settings };
    socket::listen(control, engine.clone());
    http::listen(page, key, engine, events);
    announce(&url)?;
    drop(start);
    loop {
        std::thread::park();
    }
}
