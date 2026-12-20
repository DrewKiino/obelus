use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::api::app::{HELPER_FLAG, READY};
use crate::api::dto::protocol::{ToolCall, ToolReply, decode, encode};
use crate::common::paths::Paths;

pub fn ensure_serving(paths: &Paths) -> Result<(), String> {
    if UnixStream::connect(paths.socket()).is_ok() {
        return Ok(());
    }
    std::fs::create_dir_all(paths.folder())
        .map_err(|error| format!("{}: {error}", paths.folder().display()))?;
    let log = File::options()
        .create(true)
        .append(true)
        .open(paths.log())
        .map_err(|error| format!("{}: {error}", paths.log().display()))?;
    let program = std::env::current_exe()
        .and_then(|program| program.canonicalize())
        .map_err(|error| error.to_string())?;
    let mut child = Command::new(program)
        .arg(HELPER_FLAG)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(log)
        .process_group(0)
        .spawn()
        .map_err(|error| format!("the Obelus helper could not start: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or("the Obelus helper gave no output")?;
    let mut ready = String::new();
    let _ = BufReader::new(stdout).read_line(&mut ready);
    if ready.trim() != READY {
        let _ = child.wait();
        return Err(format!(
            "the Obelus helper stopped while starting; see {}",
            paths.log().display()
        ));
    }
    Ok(())
}

pub fn call(paths: &Paths, tool: &str, arguments: Value) -> Result<ToolReply, String> {
    ensure_serving(paths)?;
    let mut stream = UnixStream::connect(paths.socket())
        .map_err(|error| format!("couldn't reach the Obelus helper: {error}"))?;
    let call = ToolCall {
        tool: tool.to_string(),
        arguments,
    };
    stream
        .write_all(encode(&call)?.as_bytes())
        .and_then(|()| stream.flush())
        .map_err(|error| format!("couldn't reach the Obelus helper: {error}"))?;
    let mut line = String::new();
    BufReader::new(stream)
        .read_line(&mut line)
        .map_err(|error| format!("couldn't reach the Obelus helper: {error}"))?;
    if line.is_empty() {
        return Err("the Obelus helper closed the call without answering".to_string());
    }
    decode(&line)
}
