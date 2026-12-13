use std::time::Instant;

use crate::api::commands::dispatch;
use crate::common::error::AppError;
use crate::state::AppState;

const CALL_COMMAND: &str = "call";
const REPO_FLAG: &str = "--repo";
const TIMED_FLAG: &str = "--timed";
const EMPTY_ARGS: &str = "{}";

fn printed(command: &str, answer: Result<serde_json::Value, AppError>, took: Option<f64>) -> bool {
    if let Some(milliseconds) = took {
        eprintln!("{command}: {milliseconds:.2} ms");
    }
    match answer {
        Ok(value) => {
            println!("{value}");
            true
        }
        Err(error) => {
            println!("{}", serde_json::to_string(&error).unwrap_or_else(|_| error.to_string()));
            false
        }
    }
}

fn timed_dispatch(state: &AppState, command: &str, args_json: &str, timed: bool) -> bool {
    let started = Instant::now();
    let answer = dispatch(state, command, args_json);
    let took = timed.then(|| started.elapsed().as_secs_f64() * 1000.0);
    printed(command, answer, took)
}

pub fn run(arguments: &[String]) -> Option<i32> {
    let mut rest = arguments.iter().skip(1).map(String::as_str).peekable();
    if rest.next() != Some(CALL_COMMAND) {
        return None;
    }
    let state = AppState::default();
    let timed = rest.next_if_eq(&TIMED_FLAG).is_some();
    if rest.next_if_eq(&REPO_FLAG).is_some() {
        let path = rest.next().unwrap_or_default();
        let open_args = serde_json::json!({ "path": path }).to_string();
        if !timed_dispatch(&state, "open_repo", &open_args, timed) {
            return Some(1);
        }
    }
    while let Some(command) = rest.next() {
        let args_json = rest.next_if(|next| next.starts_with('{')).unwrap_or(EMPTY_ARGS);
        if !timed_dispatch(&state, command, args_json, timed) {
            return Some(1);
        }
    }
    Some(0)
}
