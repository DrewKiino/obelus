use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const SERVER_NAME: &str = "obelus";
pub const START_WATCHING: &str = "start_watching";
pub const STOP_WATCHING: &str = "stop_watching";
pub const SET_DIFF: &str = "set_diff";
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
    "Obelus draws what changed in a git checkout, as sequence diagrams of the changed functions and the calls between them. Calls come from each language's own language server. Start a watch on a folder with a comparison that says which changes count; Obelus keeps its graph current as files change and shows it on a page the user opens from `obelus serve`. Read the graph as JSON to see which functions changed and what they call."
}

fn comparison_schema() -> Value {
    json!({
        "type": "object",
        "description": "Which changes count. mode onlyUncommitted: the work not committed yet. mode onlyUnpushed: every commit not pushed yet, and the work not committed. mode againstRebase: how the branch's own commits and uncommitted work differ from the commits pushed before a rebase, onto the branch given in onto (origin/HEAD when left out). mode rangeDiff: the commits from new.base to new.tip (the folder as it is now when tip is left out), and with old, how they differ from the commits from old.base to old.tip. mode againstBranch: what branch a has that branch b lacks, since the two split; leave a out for the folder as it is now. mode commits: what the commits in ids change together, applied in order onto the parent of the oldest one, with the uncommitted work on top when uncommitted is true; a commit that does not apply without the commits left out is skipped. Every commit name is a sha, branch, tag or git revision such as HEAD or @{upstream}, and it is looked up again on every redraw.",
        "properties": {
            "mode": {"type": "string", "enum": ["onlyUncommitted", "onlyUnpushed", "againstRebase", "rangeDiff", "againstBranch", "commits"]},
            "a": {"type": "string", "description": "againstBranch only: the branch whose changes show. Leave out for the folder as it is now."},
            "b": {"type": "string", "description": "againstBranch only: the branch a is compared with."},
            "ids": {"type": "array", "items": {"type": "string"}, "description": "commits only: the commits to show together."},
            "uncommitted": {"type": "boolean", "description": "commits only: also show the work not committed yet."},
            "onto": {"type": "string", "description": "againstRebase only: the branch the rebase moved the work onto."},
            "old": {
                "type": "object",
                "description": "rangeDiff only: the earlier series of commits.",
                "properties": {"base": {"type": "string"}, "tip": {"type": "string"}},
                "required": ["base", "tip"]
            },
            "new": {
                "type": "object",
                "description": "rangeDiff only: the later series of commits. Leave tip out for the folder as it is now.",
                "properties": {"base": {"type": "string"}, "tip": {"type": "string"}},
                "required": ["base"]
            }
        },
        "required": ["mode"]
    })
}

pub fn tools() -> Value {
    json!([
        {
            "name": START_WATCHING,
            "description": "Start watching a git checkout and keep a graph of the changed functions and their calls current. Starting the same folder and comparison again returns the same watch. The watch stays until the user closes it, stop_watching is called, or the folder or its git checkout is gone.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "folder": {"type": "string", "description": "Absolute path of the git checkout or worktree."},
                    "comparison": comparison_schema()
                },
                "required": ["folder"]
            }
        },
        {
            "name": SET_DIFF,
            "description": "Set which changes a watch counts, keeping its id.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "The id start_watching returned."},
                    "comparison": comparison_schema()
                },
                "required": ["id", "comparison"]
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
