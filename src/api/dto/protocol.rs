use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const SERVER_NAME: &str = "obelus";
pub const START_WATCHING: &str = "start_watching";
pub const STOP_WATCHING: &str = "stop_watching";
pub const SET_RANGE: &str = "set_range";
pub const READ_GRAPH: &str = "read_graph";
pub const LIST_WATCHES: &str = "list_watches";
pub const DRAW: &str = "draw";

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
    "Obelus draws what changed in a git checkout since a baseline commit, as sequence diagrams of the changed functions and the calls between them. Calls come from each language's own language server. Start a watch on a folder and the commit your work started from; Obelus keeps its graph current as files change and shows it on a page the user opens from `obelus serve`. Read the graph as JSON to see which functions you changed and what they call."
}

pub fn tools() -> Value {
    json!([
        {
            "name": START_WATCHING,
            "description": "Start watching a git checkout. Obelus compares the folder (committed, uncommitted and untracked files) with the baseline commit and keeps a graph of the changed functions and their calls current. Starting the same folder and baseline again returns the same watch. The watch stays until the user closes it, stop_watching is called, or the folder, its git checkout or the baseline commit is gone.",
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
            "name": SET_RANGE,
            "description": "Set the commits a watch compares, keeping its id. The floor is the older side and the ceiling the newer side. With no floor, the floor is the last pushed commit of the folder's branch, and it moves after every push. With no ceiling, the newer side is the folder as it is now: committed, uncommitted and untracked files. With a ceiling, only committed work up to the ceiling counts. Pass neither to compare the last pushed commit with all work not pushed yet.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "The id start_watching returned."},
                    "floor": {"type": ["string", "null"], "description": "The older commit: a sha, branch or tag. Null for the last pushed commit."},
                    "ceiling": {"type": ["string", "null"], "description": "The newer commit: a sha, branch or tag. Null for the folder as it is now."}
                },
                "required": ["id"]
            }
        },
        {
            "name": STOP_WATCHING,
            "description": "Stop a watch.",
            "inputSchema": {
                "type": "object",
                "properties": {"id": {"type": "string", "description": "The id start_watching returned."}},
                "required": ["id"]
            }
        },
        {
            "name": READ_GRAPH,
            "description": "Read a watch's graph as JSON: the changed files, one sequence per entry function with its lifelines, call events and the files it passes through, and an overview. Waits for the graph of the folder as it is now. With file, only the sequences that pass through that file.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "The id start_watching returned."},
                    "file": {"type": "string", "description": "A changed file's path relative to the folder."}
                },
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
