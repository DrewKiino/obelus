use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::shown::Shown;

pub const PROTOCOL: u32 = 1;
pub const OPEN_LINK: &str = "open_link";
pub const JOIN_TAB: &str = "join_tab";
pub const LEAVE_TAB: &str = "leave_tab";
pub const OPEN_TAB_HERE: &str = "open_tab_here";
pub const CLOSE_TAB_HERE: &str = "close_tab_here";

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Frame {
    Hello {
        protocol: u32,
        machine: String,
    },
    Call {
        id: u64,
        command: String,
        arguments: Value,
    },
    Reply {
        id: u64,
        ok: bool,
        text: String,
    },
    Tab {
        tab: Box<Shown>,
    },
    Ended {
        id: String,
    },
    Beat,
}
