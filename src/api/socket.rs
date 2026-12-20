use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};

use crate::api::calls::Engine;
use crate::api::dto::protocol::{ToolCall, ToolReply, decode, encode};

fn serve_one(engine: &Engine, stream: UnixStream) {
    let mut line = String::new();
    let Ok(reader) = stream.try_clone() else {
        return;
    };
    if BufReader::new(reader).read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let reply = match decode::<ToolCall>(&line) {
        Ok(call) => match engine.answer(&call.tool, &call.arguments) {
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

pub fn listen(listener: UnixListener, engine: Engine) {
    std::thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let engine = engine.clone();
            std::thread::spawn(move || serve_one(&engine, stream));
        }
    });
}
