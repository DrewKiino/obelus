use std::io::{ErrorKind, Write};
use std::path::PathBuf;

use draw::Fonts;
use serde_json::{Value, json};
use uml::{Languages, Range};

use crate::api::dto::protocol::{DRAW, LIST_WATCHES, READ_GRAPH, START_WATCHING, STOP_WATCHING};
use crate::api::{client, mcp};
use crate::common::paths::Paths;
use crate::infra::git::GitRepo;
use crate::infra::language::LanguageServers;
use crate::service::serve_service;

const SHORT_SHA: usize = 10;

fn asked(paths: &Paths, tool: &str, arguments: Value) -> Result<String, String> {
    let reply = client::call(paths, tool, arguments)?;
    if reply.ok {
        Ok(reply.text)
    } else {
        Err(reply.text)
    }
}

fn emit(text: &str) -> Result<(), String> {
    let mut stdout = std::io::stdout().lock();
    match writeln!(stdout, "{text}").and_then(|()| stdout.flush()) {
        Err(error) if error.kind() != ErrorKind::BrokenPipe => Err(error.to_string()),
        _ => Ok(()),
    }
}

fn parsed(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|error| error.to_string())
}

pub fn watch(paths: &Paths, folder: &str, baseline: &str) -> Result<(), String> {
    let folder = PathBuf::from(folder)
        .canonicalize()
        .map_err(|error| format!("{folder}: {error}"))?;
    let started = parsed(&asked(
        paths,
        START_WATCHING,
        json!({"folder": folder.to_string_lossy(), "baseline": baseline}),
    )?)?;
    let baseline: String = started["floor"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(SHORT_SHA)
        .collect();
    emit(&format!(
        "watch {}: {} at {} since {baseline}",
        started["id"].as_str().unwrap_or_default(),
        started["branch"].as_str().unwrap_or_default(),
        started["folder"].as_str().unwrap_or_default()
    ))?;
    emit(&client::url(paths)?)
}

fn state_of(watch: &Value) -> String {
    if watch["building"].as_bool() == Some(true) {
        "drawing".to_string()
    } else if let Some(error) = watch["error"].as_str() {
        format!("failed: {error}")
    } else {
        "up to date".to_string()
    }
}

pub fn watches(paths: &Paths) -> Result<(), String> {
    let listed = parsed(&asked(paths, LIST_WATCHES, json!({}))?)?;
    let listed = listed.as_array().cloned().unwrap_or_default();
    if listed.is_empty() {
        emit("no watches")?;
    }
    for watch in &listed {
        emit(&format!(
            "{}  {}  {}  {}  {}",
            watch["id"].as_str().unwrap_or_default(),
            watch["branch"].as_str().unwrap_or_default(),
            watch["folder"].as_str().unwrap_or_default(),
            watch["range"].as_str().unwrap_or_default(),
            state_of(watch)
        ))?;
    }
    emit(&client::url(paths)?)
}

pub fn read(paths: &Paths, id: &str, file: Option<&str>) -> Result<(), String> {
    emit(&asked(paths, READ_GRAPH, json!({"id": id, "file": file}))?)
}

pub fn draw(paths: &Paths, id: &str, file: Option<&str>) -> Result<(), String> {
    emit(&asked(
        paths,
        DRAW,
        json!({"id": id, "file": file, "fonts": "embedded"}),
    )?)
}

pub fn unwatch(paths: &Paths, id: &str) -> Result<(), String> {
    emit(&asked(paths, STOP_WATCHING, json!({"id": id}))?)
}

const USAGE: &str = "usage:
  obelus serve [--port <port>]           run the engine and print the page's URL
  obelus watch <folder> <baseline>       start watching a git checkout
  obelus watches                         list watches and the page's URL
  obelus read <id> [--file <path>]       print a watch's graph as JSON
  obelus draw <id> [--file <path>]       print a watch's graph as SVG
  obelus unwatch <id>                    stop a watch
  obelus graph <folder> <baseline> <out> write sequences.json and sequences.svg once
  obelus mcp                             serve the obelus tools to an agent over stdio";

fn graph(folder: &str, baseline: &str, out: &str) -> Result<(), String> {
    let folder = PathBuf::from(folder)
        .canonicalize()
        .map_err(|error| format!("{folder}: {error}"))?;
    let baseline = GitRepo::resolve_commit(&folder, baseline).map_err(|error| error.0)?;
    let paths = Paths::from_home()?;
    let range = Range {
        floor: Some(baseline.clone()),
        ceiling: None,
    };
    let repo = GitRepo::open(&folder, &range, &paths.ceilings());
    let mut languages = LanguageServers {
        swift_cache: paths.swift_cache(),
    }
    .for_folder(&folder);
    let sequences = uml::build(&repo, &baseline, &mut languages).map_err(|error| error.0)?;
    let out = PathBuf::from(out);
    std::fs::create_dir_all(&out).map_err(|error| format!("{}: {error}", out.display()))?;
    let json = serde_json::to_string_pretty(&sequences).map_err(|error| error.to_string())?;
    std::fs::write(out.join("sequences.json"), json).map_err(|error| error.to_string())?;
    std::fs::write(
        out.join("sequences.svg"),
        draw::svg(&sequences, Fonts::Embedded),
    )
    .map_err(|error| error.to_string())?;
    for problem in draw::problems(&sequences) {
        eprintln!("obelus: {problem}");
    }
    println!("{}", out.display());
    Ok(())
}

fn port_of(text: &str) -> Result<u16, String> {
    text.parse().map_err(|_| format!("{text} is not a port"))
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["graph", folder, baseline, out] => graph(folder, baseline, out),
        ["serve"] => serve_service::run(serve_service::DEFAULT_PORT),
        ["serve", "--port", port] => serve_service::run(port_of(port)?),
        ["mcp"] => mcp::run(Paths::from_home()?),
        ["watch", folder, baseline] => watch(&Paths::from_home()?, folder, baseline),
        ["watches"] => watches(&Paths::from_home()?),
        ["read", id] => read(&Paths::from_home()?, id, None),
        ["read", id, "--file", file] => read(&Paths::from_home()?, id, Some(file)),
        ["draw", id] => draw(&Paths::from_home()?, id, None),
        ["draw", id, "--file", file] => draw(&Paths::from_home()?, id, Some(file)),
        ["unwatch", id] => unwatch(&Paths::from_home()?, id),
        _ => Err(USAGE.to_string()),
    }
}
