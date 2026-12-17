use std::io::{ErrorKind, Write};
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::client;
use crate::paths::Paths;
use crate::protocol::{DRAW, LIST_WATCHES, READ_GRAPH, START_WATCHING, STOP_WATCHING};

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
    let baseline: String = started["baseline"]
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
            "{}  {}  {}  since {}  {}",
            watch["id"].as_str().unwrap_or_default(),
            watch["branch"].as_str().unwrap_or_default(),
            watch["folder"].as_str().unwrap_or_default(),
            watch["baseline"].as_str().unwrap_or_default(),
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
