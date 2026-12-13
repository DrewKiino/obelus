use std::time::Instant;

use crate::api::commands::dispatch;
use crate::common::error::AppError;
use crate::state::AppState;

const CALL_COMMAND: &str = "call";
const WATCH_COMMAND: &str = "watch";
const CHECK_COMMAND: &str = "check";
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

fn watch_and_print(path: &str) -> i32 {
    let state = AppState::default();
    let open_args = serde_json::json!({ "path": path }).to_string();
    if !timed_dispatch(&state, "open_repo", &open_args, false) {
        return 1;
    }
    state.listen_for_changes(std::sync::Arc::new(|areas| {
        let since_epoch = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        println!("{} {}", since_epoch.as_millis(), serde_json::to_string(&areas).unwrap_or_default());
    }));
    loop {
        std::thread::park();
    }
}

pub fn run(arguments: &[String]) -> Option<i32> {
    let mut rest = arguments.iter().skip(1).map(String::as_str).peekable();
    match rest.next() {
        Some(CALL_COMMAND) => {}
        Some(WATCH_COMMAND) => return Some(watch_and_print(rest.next().unwrap_or_default())),
        Some(CHECK_COMMAND) => return Some(crate::check::run_checks(rest)),
        _ => return None,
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
