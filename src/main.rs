mod adapters;
mod client;
mod commands;
mod events;
mod http;
mod login_path;
mod mcp;
mod paths;
mod protocol;
mod serve;
mod socket;
mod watching;

use std::path::PathBuf;
use std::process::ExitCode;

use adapters::git::GitRepo;
use adapters::language::LanguageServers;
use diff_core::{Fonts, Languages};
use paths::Paths;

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
    let repo = GitRepo::new(&folder, &baseline);
    let mut languages = LanguageServers {
        swift_cache: Paths::from_home()?.swift_cache(),
    }
    .for_folder(&folder);
    let sequences = diff_core::build(&repo, &baseline, &mut languages).map_err(|error| error.0)?;
    let out = PathBuf::from(out);
    std::fs::create_dir_all(&out).map_err(|error| format!("{}: {error}", out.display()))?;
    let json = serde_json::to_string_pretty(&sequences).map_err(|error| error.to_string())?;
    std::fs::write(out.join("sequences.json"), json).map_err(|error| error.to_string())?;
    std::fs::write(
        out.join("sequences.svg"),
        diff_core::svg(&sequences, Fonts::Embedded),
    )
    .map_err(|error| error.to_string())?;
    for problem in diff_core::problems(&sequences) {
        eprintln!("obelus: {problem}");
    }
    println!("{}", out.display());
    Ok(())
}

fn port_of(text: &str) -> Result<u16, String> {
    text.parse().map_err(|_| format!("{text} is not a port"))
}

fn run(arguments: &[String]) -> Result<(), String> {
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["graph", folder, baseline, out] => graph(folder, baseline, out),
        ["serve"] => serve::run(serve::DEFAULT_PORT),
        ["serve", "--port", port] => serve::run(port_of(port)?),
        ["mcp"] => mcp::run(Paths::from_home()?),
        ["watch", folder, baseline] => commands::watch(&Paths::from_home()?, folder, baseline),
        ["watches"] => commands::watches(&Paths::from_home()?),
        ["read", id] => commands::read(&Paths::from_home()?, id, None),
        ["read", id, "--file", file] => commands::read(&Paths::from_home()?, id, Some(file)),
        ["draw", id] => commands::draw(&Paths::from_home()?, id, None),
        ["draw", id, "--file", file] => commands::draw(&Paths::from_home()?, id, Some(file)),
        ["unwatch", id] => commands::unwatch(&Paths::from_home()?, id),
        _ => Err(USAGE.to_string()),
    }
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match run(&arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("obelus: {message}");
            ExitCode::FAILURE
        }
    }
}
