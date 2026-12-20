mod api;
mod common;
mod domain;
mod infra;
mod service;

use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let outcome = match api::app::opening(&arguments) {
        Some(opening) => api::app::run(opening),
        None => api::cli::run(&arguments),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("obelus: {message}");
            ExitCode::FAILURE
        }
    }
}
