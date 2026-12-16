use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;

use obelisk_protocol::{
    READ_GRAPH, START_WATCHING, STOP_WATCHING, ToolCall, ToolReply, decode, encode,
};
use serde_json::Value;

use crate::watching::Watching;

fn text_argument<'a>(arguments: &'a Value, name: &str) -> Result<&'a str, String> {
    arguments[name]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("{name} is required"))
}

fn answer(watching: &Watching, call: &ToolCall) -> Result<String, String> {
    let arguments = &call.arguments;
    match call.tool.as_str() {
        START_WATCHING => {
            let started = watching
                .start(
                    text_argument(arguments, "folder")?,
                    text_argument(arguments, "baseline")?,
                )
                .map_err(|error| error.0)?;
            serde_json::to_string_pretty(&started).map_err(|error| error.to_string())
        }
        STOP_WATCHING => {
            let id = text_argument(arguments, "id")?;
            watching.stop(id).map_err(|error| error.0)?;
            Ok(format!("watch {id} stopped"))
        }
        READ_GRAPH => watching
            .read_graph(text_argument(arguments, "id")?)
            .map_err(|error| error.0),
        other => Err(format!("Obelisk has no tool named {other}")),
    }
}

fn serve_one(watching: &Watching, stream: UnixStream) {
    let mut line = String::new();
    let Ok(reader) = stream.try_clone() else {
        return;
    };
    if BufReader::new(reader).read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let reply = match decode::<ToolCall>(&line) {
        Ok(call) => match answer(watching, &call) {
            Ok(text) => ToolReply::answered(text),
            Err(text) => ToolReply::refused(text),
        },
        Err(error) => ToolReply::refused(format!("Obelisk could not read the call: {error}")),
    };
    if let Ok(encoded) = encode(&reply) {
        let mut stream = stream;
        let _ = stream.write_all(encoded.as_bytes());
    }
}

pub fn listen(path: &Path, watching: Watching) -> Result<(), String> {
    if UnixStream::connect(path).is_ok() {
        return Err("another Obelisk is already open".to_string());
    }
    let _ = std::fs::remove_file(path);
    let listener =
        UnixListener::bind(path).map_err(|error| format!("{}: {error}", path.display()))?;
    std::thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let watching = watching.clone();
            std::thread::spawn(move || serve_one(&watching, stream));
        }
    });
    Ok(())
}
