use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};

use draw::Fonts;
use serde_json::Value;

use crate::api::dto::protocol::{
    DRAW, LIST_WATCHES, READ_GRAPH, SET_COMPARISON, START_WATCHING, STOP_WATCHING, ToolCall,
    ToolReply, decode, encode,
};
use crate::service::watch_service::Watching;
use uml::Comparison;

const EMBEDDED_FONTS: &str = "embedded";

fn text_argument<'a>(arguments: &'a Value, name: &str) -> Result<&'a str, String> {
    arguments[name]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("{name} is required"))
}

fn optional_argument<'a>(arguments: &'a Value, name: &str) -> Option<&'a str> {
    arguments[name].as_str().filter(|value| !value.is_empty())
}

fn comparison_argument(arguments: &Value) -> Result<Comparison, String> {
    serde_json::from_value(arguments["comparison"].clone())
        .map_err(|error| format!("comparison: {error}"))
}

fn file_argument(arguments: &Value) -> Option<&str> {
    optional_argument(arguments, "file")
}

fn answer(watching: &Watching, call: &ToolCall) -> Result<String, String> {
    let arguments = &call.arguments;
    match call.tool.as_str() {
        START_WATCHING => {
            let comparison = match arguments.get("comparison") {
                None | Some(Value::Null) => Comparison::default(),
                Some(_) => comparison_argument(arguments)?,
            };
            let started = watching
                .start(text_argument(arguments, "folder")?, &comparison)
                .map_err(|error| error.0)?;
            serde_json::to_string_pretty(&started).map_err(|error| error.to_string())
        }
        SET_COMPARISON => {
            let started = watching
                .set_comparison(
                    text_argument(arguments, "id")?,
                    &comparison_argument(arguments)?,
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
            .read_graph(text_argument(arguments, "id")?, file_argument(arguments))
            .map_err(|error| error.0),
        LIST_WATCHES => {
            serde_json::to_string_pretty(&watching.shown()).map_err(|error| error.to_string())
        }
        DRAW => {
            let fonts = if arguments["fonts"] == EMBEDDED_FONTS {
                Fonts::Embedded
            } else {
                Fonts::Named
            };
            watching
                .draw(
                    text_argument(arguments, "id")?,
                    file_argument(arguments),
                    fonts,
                )
                .map_err(|error| error.0)
        }
        other => Err(format!("obelus has no tool named {other}")),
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
        Err(error) => ToolReply::refused(format!("obelus could not read the call: {error}")),
    };
    if let Ok(encoded) = encode(&reply) {
        let mut stream = stream;
        let _ = stream.write_all(encoded.as_bytes());
    }
}

pub fn listen(listener: UnixListener, watching: Watching) {
    std::thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let watching = watching.clone();
            std::thread::spawn(move || serve_one(&watching, stream));
        }
    });
}
