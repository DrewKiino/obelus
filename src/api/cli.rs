use std::io::{ErrorKind, Write};
use std::path::PathBuf;

use draw::Fonts;
use serde_json::{Value, json};
use uml::{CommitSeries, Comparison, Languages, RangeDiff, Repo, Series};

use crate::api::dto::protocol::{
    DRAW, LIST_WATCHES, READ_GRAPH, SET_DIFF, START_WATCHING, STOP_WATCHING,
};
use crate::api::{client, mcp};
use crate::common::paths::Paths;
use crate::infra::git::GitRepo;
use crate::infra::language::LanguageServers;
use crate::service::serve_service;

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

fn series_of(text: &str) -> Result<(String, Option<String>), String> {
    match text.split_once("..") {
        Some((base, tip)) if !base.is_empty() && !tip.is_empty() => {
            Ok((base.to_string(), Some(tip.to_string())))
        }
        Some(_) => Err(format!("{text} needs a commit on both sides of ..")),
        None => Ok((text.to_string(), None)),
    }
}

fn comparison_of(words: &[&str]) -> Result<Comparison, String> {
    let new_series = |text: &str| -> Result<Series, String> {
        let (base, tip) = series_of(text)?;
        Ok(Series { base, tip })
    };
    match words {
        [] | ["uncommitted"] => Ok(Comparison::OnlyUncommitted),
        ["unpushed"] => Ok(Comparison::OnlyUnpushed),
        ["rebase"] => Ok(Comparison::AgainstRebase { onto: None }),
        ["rebase", onto] => Ok(Comparison::AgainstRebase {
            onto: Some(onto.to_string()),
        }),
        ["range", new] => Ok(Comparison::RangeDiff(RangeDiff {
            old: None,
            new: new_series(new)?,
        })),
        ["range", old, new] => {
            let (base, tip) = series_of(old)?;
            let tip = tip.ok_or_else(|| format!("{old} needs a tip: write <base>..<tip>"))?;
            Ok(Comparison::RangeDiff(RangeDiff {
                old: Some(CommitSeries { base, tip }),
                new: new_series(new)?,
            }))
        }
        ["branch", b] => Ok(Comparison::AgainstBranch {
            a: None,
            b: b.to_string(),
        }),
        ["branch", a, b] => Ok(Comparison::AgainstBranch {
            a: Some(a.to_string()),
            b: b.to_string(),
        }),
        ["commits", ids @ ..] if !ids.is_empty() => {
            let uncommitted = ids.contains(&"uncommitted");
            Ok(Comparison::Commits {
                ids: ids
                    .iter()
                    .filter(|id| **id != "uncommitted")
                    .map(|id| id.to_string())
                    .collect(),
                uncommitted,
            })
        }
        _ => Err(USAGE.to_string()),
    }
}

fn started_line(started: &Value) -> String {
    let comparison: Comparison =
        serde_json::from_value(started["comparison"].clone()).unwrap_or_default();
    format!(
        "watch {}: {} at {}, {} ({})",
        started["id"].as_str().unwrap_or_default(),
        started["branch"].as_str().unwrap_or_default(),
        started["folder"].as_str().unwrap_or_default(),
        comparison.label(),
        started["compared"].as_str().unwrap_or_default()
    )
}

pub fn watch(paths: &Paths, folder: &str, comparison: &Comparison) -> Result<(), String> {
    let folder = PathBuf::from(folder)
        .canonicalize()
        .map_err(|error| format!("{folder}: {error}"))?;
    let started = parsed(&asked(
        paths,
        START_WATCHING,
        json!({"folder": folder.to_string_lossy(), "comparison": comparison}),
    )?)?;
    emit(&started_line(&started))?;
    emit(&client::url(paths)?)
}

pub fn set_diff(paths: &Paths, id: &str, comparison: &Comparison) -> Result<(), String> {
    let started = parsed(&asked(
        paths,
        SET_DIFF,
        json!({"id": id, "comparison": comparison}),
    )?)?;
    emit(&started_line(&started))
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
  obelus serve [--port <port>]                 run the engine and print the page's URL
  obelus watch <folder> [<comparison>]         start watching a git checkout
  obelus diff <id> <comparison>                set which changes a watch counts
  obelus watches                               list watches and the page's URL
  obelus read <id> [--file <path>]             print a watch's graph as JSON
  obelus draw <id> [--file <path>]             print a watch's graph as SVG
  obelus unwatch <id>                          stop a watch
  obelus graph <folder> <out> [<comparison>]   write sequences.json and sequences.svg once
  obelus mcp                                   serve the obelus tools to an agent over stdio

comparison, uncommitted when left out:
  uncommitted                                  the work not committed yet
  unpushed                                     every commit not pushed yet, and the work not committed
  rebase [<onto>]                              the work against the commits pushed before a rebase onto <onto> (origin/HEAD)
  range [<old-base>..<old-tip>] <new-base>[..<new-tip>]
                                               the commits after <new-base>, up to <new-tip> or the folder as it is now,
                                               and with the old series, how they differ from it
  branch [<a>] <b>                             what <a> (the folder as it is now) has that <b> lacks, since they split
  commits <commit>... [uncommitted]            what the commits change together, applied in order onto the oldest one's parent";

fn graph(folder: &str, out: &str, comparison: &Comparison) -> Result<(), String> {
    let folder = PathBuf::from(folder)
        .canonicalize()
        .map_err(|error| format!("{folder}: {error}"))?;
    let paths = Paths::from_home()?;
    let repo = GitRepo::open(&folder, comparison, &paths.ceilings());
    let mut languages = LanguageServers {
        swift_cache: paths.swift_cache(),
    }
    .for_folder(&repo.reading_folder().map_err(|error| error.0)?);
    let sequences = uml::build(&repo, &mut languages).map_err(|error| error.0)?;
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
        ["graph", folder, out, comparison @ ..] => graph(folder, out, &comparison_of(comparison)?),
        ["serve"] => serve_service::run(serve_service::DEFAULT_PORT),
        ["serve", "--port", port] => serve_service::run(port_of(port)?),
        ["mcp"] => mcp::run(Paths::from_home()?),
        ["watch", folder, comparison @ ..] => {
            watch(&Paths::from_home()?, folder, &comparison_of(comparison)?)
        }
        ["diff", id, comparison @ ..] if !comparison.is_empty() => {
            set_diff(&Paths::from_home()?, id, &comparison_of(comparison)?)
        }
        ["watches"] => watches(&Paths::from_home()?),
        ["read", id] => read(&Paths::from_home()?, id, None),
        ["read", id, "--file", file] => read(&Paths::from_home()?, id, Some(file)),
        ["draw", id] => draw(&Paths::from_home()?, id, None),
        ["draw", id, "--file", file] => draw(&Paths::from_home()?, id, Some(file)),
        ["unwatch", id] => unwatch(&Paths::from_home()?, id),
        _ => Err(USAGE.to_string()),
    }
}
