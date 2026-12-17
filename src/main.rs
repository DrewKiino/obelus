mod api;
mod common;
mod domain;
mod infra;
mod service;

use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match api::cli::run(&arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("obelus: {message}");
            ExitCode::FAILURE
        }
    }
}
