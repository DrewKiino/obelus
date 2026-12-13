use crate::api::commands::dispatch;
use crate::state::AppState;

const CALL_COMMAND: &str = "call";
const REPO_FLAG: &str = "--repo";
const EMPTY_ARGS: &str = "{}";

fn printed(answer: Result<serde_json::Value, crate::common::error::AppError>) -> i32 {
    match answer {
        Ok(value) => {
            println!("{value}");
            0
        }
        Err(error) => {
            println!("{}", serde_json::to_string(&error).unwrap_or_else(|_| error.to_string()));
            1
        }
    }
}

pub fn run(arguments: &[String]) -> Option<i32> {
    let mut rest = arguments.iter().skip(1).map(String::as_str);
    if rest.next() != Some(CALL_COMMAND) {
        return None;
    }
    let state = AppState::default();
    let mut next = rest.next();
    if next == Some(REPO_FLAG) {
        let path = rest.next().unwrap_or_default();
        let opened = dispatch(&state, "open_repo", &serde_json::json!({ "path": path }).to_string());
        if opened.is_err() {
            return Some(printed(opened));
        }
        next = rest.next();
    }
    let command = next.unwrap_or_default();
    let args_json = rest.next().unwrap_or(EMPTY_ARGS);
    Some(printed(dispatch(&state, command, args_json)))
}
