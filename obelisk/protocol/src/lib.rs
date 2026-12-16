use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const SERVER_NAME: &str = "obelisk";
pub const START_WATCHING: &str = "start_watching";
pub const STOP_WATCHING: &str = "stop_watching";
pub const READ_GRAPH: &str = "read_graph";
pub const OBELISK_CLOSED: &str =
    "Obelisk isn't open. Ask the user to open Obelisk, then try again.";

const APP_FOLDER: &str = "Library/Application Support/Obelisk";
const SOCKET_NAME: &str = "bridge.sock";
const STORE_NAME: &str = "watches.db";

pub fn app_folder(home: &Path) -> PathBuf {
    home.join(APP_FOLDER)
}

pub fn socket_path(home: &Path) -> PathBuf {
    app_folder(home).join(SOCKET_NAME)
}

pub fn store_path(home: &Path) -> PathBuf {
    app_folder(home).join(STORE_NAME)
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ToolCall {
    pub tool: String,
    pub arguments: Value,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ToolReply {
    pub ok: bool,
    pub text: String,
}

impl ToolReply {
    pub fn answered(text: String) -> ToolReply {
        ToolReply { ok: true, text }
    }

    pub fn refused(text: String) -> ToolReply {
        ToolReply { ok: false, text }
    }
}

pub fn instructions() -> &'static str {
    "Obelisk draws what changed in a git checkout since a baseline commit, as sequence diagrams of the changed functions and the calls between them. Calls come from each language's own language server. Start a watch on a folder and the commit your work started from; Obelisk shows it in its own tab and keeps it current as files change. Read the graph as JSON to see which functions you changed and what they call."
}

pub fn tools() -> Value {
    json!([
        {
            "name": START_WATCHING,
            "description": "Start watching a git checkout. Obelisk compares the folder (committed, uncommitted and untracked files) with the baseline commit and keeps a graph of the changed functions and their calls current in its own tab. Starting the same folder and baseline again returns the same watch. The watch stays until the user closes its tab, stop_watching is called, or the folder, its git checkout or the baseline commit is gone.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "folder": {"type": "string", "description": "Absolute path of the git checkout or worktree."},
                    "baseline": {"type": "string", "description": "The commit the work started from: a sha, branch or tag that names a commit, such as the commit a worktree was made from."}
                },
                "required": ["folder", "baseline"]
            }
        },
        {
            "name": STOP_WATCHING,
            "description": "Stop a watch. Its tab closes.",
            "inputSchema": {
                "type": "object",
                "properties": {"id": {"type": "string", "description": "The id start_watching returned."}},
                "required": ["id"]
            }
        },
        {
            "name": READ_GRAPH,
            "description": "Read a watch's graph as JSON: the changed files, one sequence per entry function with its lifelines and call events, and an overview. Waits for the graph of the folder as it is now.",
            "inputSchema": {
                "type": "object",
                "properties": {"id": {"type": "string", "description": "The id start_watching returned."}},
                "required": ["id"]
            }
        }
    ])
}

pub fn encode<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value)
        .map(|line| line + "\n")
        .map_err(|error| error.to_string())
}

pub fn decode<T: for<'a> Deserialize<'a>>(line: &str) -> Result<T, String> {
    serde_json::from_str(line.trim_end()).map_err(|error| error.to_string())
}
