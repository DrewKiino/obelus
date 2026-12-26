use std::io::{Read, Write};
use std::os::unix::net::UnixStream;

use serde_json::json;

use crate::api::client;
use crate::api::dto::frame::OPEN_LINK;
use crate::api::dto::protocol::{ToolCall, encode};
use crate::common::paths::Paths;

const CHUNK: usize = 64 * 1024;

fn copied(mut from: impl Read, mut to: impl Write) {
    let mut chunk = vec![0; CHUNK];
    while let Ok(count @ 1..) = from.read(&mut chunk) {
        if to
            .write_all(&chunk[..count])
            .and_then(|()| to.flush())
            .is_err()
        {
            return;
        }
    }
}

pub fn run(paths: &Paths) -> Result<(), String> {
    client::ensure_serving(paths)?;
    let unreachable = |error: std::io::Error| format!("couldn't reach the Obelus helper: {error}");
    let mut helper = UnixStream::connect(paths.socket()).map_err(unreachable)?;
    let opening = ToolCall {
        tool: OPEN_LINK.to_string(),
        arguments: json!({}),
    };
    helper
        .write_all(encode(&opening)?.as_bytes())
        .map_err(unreachable)?;
    let to_helper = helper.try_clone().map_err(unreachable)?;
    std::thread::spawn(move || {
        copied(std::io::stdin(), &to_helper);
        let _ = to_helper.shutdown(std::net::Shutdown::Both);
    });
    copied(helper, std::io::stdout());
    Ok(())
}
