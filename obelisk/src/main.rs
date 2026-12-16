mod adapters;
mod app;
mod login_path;
mod socket;
mod watching;

use std::path::PathBuf;
use std::process::ExitCode;

use adapters::git::GitRepo;
use adapters::language::LanguageServers;
use diff_core::{Fonts, Languages};

const GRAPH_COMMAND: &str = "graph";
const USAGE: &str = "obelisk, or obelisk graph <folder> <baseline> <out folder>";

fn graph(folder: &str, baseline: &str, out: &str) -> Result<(), String> {
    let folder = PathBuf::from(folder)
        .canonicalize()
        .map_err(|error| format!("{folder}: {error}"))?;
    let baseline = GitRepo::resolve_commit(&folder, baseline).map_err(|error| error.0)?;
    let repo = GitRepo::new(&folder, &baseline);
    let mut languages = LanguageServers.for_folder(&folder);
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
        eprintln!("obelisk: {problem}");
    }
    println!("{}", out.display());
    Ok(())
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let done = match arguments.as_slice() {
        [command, folder, baseline, out] if command == GRAPH_COMMAND => {
            graph(folder, baseline, out)
        }
        [] => app::run(),
        _ => Err(USAGE.to_string()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("obelisk: {message}");
            ExitCode::FAILURE
        }
    }
}
