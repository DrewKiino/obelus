use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const SERVER_NAME: &str = "obelus";
pub const START_WATCHING: &str = "start_watching";
pub const STOP_WATCHING: &str = "stop_watching";
pub const SET_DIFF: &str = "set_diff";
pub const READ_CHANGES: &str = "read_changes";
pub const LIST_WATCHES: &str = "list_watches";
pub const LIST_MACHINES: &str = "list_machines";
pub const CONNECT_MACHINE: &str = "connect_machine";
pub const DISCONNECT_MACHINE: &str = "disconnect_machine";
pub const SUBSCRIBE: &str = "subscribe";
pub const UNSUBSCRIBE: &str = "unsubscribe";
pub const SHOW_WINDOW: &str = "show_window";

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
    "Obelus shows what changed in a git checkout: the diff of each changed file, and a change map of the folders with changed code and the calls between them. Calls come from each language's own language server. Start a watch on a folder with a comparison that says which changes count; Obelus keeps them current as files change and shows them in the Obelus app. Read the changes as JSON to see which files changed and which folders call which. When the user works from another machine, start the watch here, then subscribe that machine to it, and the tab opens in the Obelus there."
}

fn comparison_schema() -> Value {
    json!({
        "type": "object",
        "description": "Which changes count. mode onlyUncommitted: the work not committed yet. mode onlyUnpushed: every commit not pushed yet, and the work not committed. mode againstDefault: what the folder as it is now has that the default branch (origin/HEAD) lacks, since the two split. mode rangeDiff: the commits from new.base to new.tip (the folder as it is now when tip is left out), and with old, how they differ from the commits from old.base to old.tip. mode againstBranch: what branch a has that branch b lacks, since the two split; leave a out for the folder as it is now. mode commits: what the commits in ids change together, applied in order onto the parent of the oldest one, with the uncommitted work on top when uncommitted is true; a commit that does not apply without the commits left out is skipped. Every commit name is a sha, branch, tag or git revision such as HEAD or @{upstream}, and it is looked up again on every redraw.",
        "properties": {
            "mode": {"type": "string", "enum": ["onlyUncommitted", "onlyUnpushed", "againstDefault", "rangeDiff", "againstBranch", "commits"]},
            "a": {"type": "string", "description": "againstBranch only: the branch whose changes show. Leave out for the folder as it is now."},
            "b": {"type": "string", "description": "againstBranch only: the branch a is compared with."},
            "ids": {"type": "array", "items": {"type": "string"}, "description": "commits only: the commits to show together."},
            "uncommitted": {"type": "boolean", "description": "commits only: also show the work not committed yet."},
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

fn subscription_schema(change: &str) -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": {"type": "string", "description": "A watch on this machine, such as 3, or a watch of another machine as list_watches gives it, such as ajax/3."},
            "viewer": {"type": "string", "description": format!("The connected machine that {change} a watch of this machine. Leave out when id is a watch of another machine.")}
        },
        "required": ["id"]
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
            "name": READ_CHANGES,
            "description": "Read a watch's changes as JSON: what is compared, the changed files with their added and removed line counts, and the change map: a box for each folder with changed code and each folder it calls, and an arrow for each folder that calls another. Waits for the changes of the folder as it is now.",
            "inputSchema": {
                "type": "object",
                "properties": {"id": {"type": "string", "description": "The id start_watching returned."}},
                "required": ["id"]
            }
        },
        {
            "name": LIST_WATCHES,
            "description": "List the tabs that Obelus shows on this machine: its own watches and the tabs it streams from other machines. viewers names the machines that a watch streams to. With machine, list the watches of that connected machine.",
            "inputSchema": {
                "type": "object",
                "properties": {"machine": {"type": "string", "description": "A connected machine from list_machines. Leave out for this machine."}}
            }
        },
        {
            "name": LIST_MACHINES,
            "description": "List the machines whose Obelus this one is linked to, and whether each is connected now.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": SUBSCRIBE,
            "description": "Open a watch as a tab in the Obelus of another machine, or open another machine's watch as a tab here. The watch streams while at least one machine shows it.",
            "inputSchema": subscription_schema("shows")
        },
        {
            "name": UNSUBSCRIBE,
            "description": "Close a tab that subscribe opened. The watch itself continues on its own machine.",
            "inputSchema": subscription_schema("stops showing")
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
