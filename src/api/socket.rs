use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};

use serde_json::Value;

use crate::api::dto::protocol::{ToolCall, ToolReply, decode, encode};

fn serve_one<A: Fn(&str, &Value) -> Result<String, String>>(answer: &A, stream: UnixStream) {
    let mut line = String::new();
    let Ok(reader) = stream.try_clone() else {
        return;
    };
    if BufReader::new(reader).read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let reply = match decode::<ToolCall>(&line) {
        Ok(call) => match answer(&call.tool, &call.arguments) {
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

pub fn listen<A>(listener: UnixListener, answer: A)
where
    A: Fn(&str, &Value) -> Result<String, String> + Send + Sync + 'static,
{
    let answer = std::sync::Arc::new(answer);
    std::thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let answer = answer.clone();
            std::thread::spawn(move || serve_one(answer.as_ref(), stream));
        }
    });
}
