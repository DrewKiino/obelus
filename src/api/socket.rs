use std::io::{BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};

use serde_json::Value;

use crate::api::dto::frame::OPEN_LINK;
use crate::api::dto::protocol::{ToolCall, ToolReply, decode, encode};
use crate::domain::link::Wire;

fn wire(reader: BufReader<UnixStream>, stream: UnixStream) -> std::io::Result<Wire> {
    let writer = stream.try_clone()?;
    Ok(Wire {
        reader: Box::new(reader),
        writer: Box::new(writer),
        close: Box::new(move || {
            let _ = stream.shutdown(Shutdown::Both);
        }),
        problem: Box::new(|| None),
    })
}

fn serve_one<A, L>(answer: &A, link: &L, stream: UnixStream)
where
    A: Fn(&str, &Value) -> Result<String, String>,
    L: Fn(Wire),
{
    let mut line = String::new();
    let Ok(reader) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reader);
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let reply = match decode::<ToolCall>(&line) {
        Ok(call) if call.tool == OPEN_LINK => {
            if let Ok(wire) = wire(reader, stream) {
                link(wire);
            }
            return;
        }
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

pub fn listen<A, L>(listener: UnixListener, answer: A, link: L)
where
    A: Fn(&str, &Value) -> Result<String, String> + Send + Sync + 'static,
    L: Fn(Wire) + Send + Sync + 'static,
{
    let answer = std::sync::Arc::new(answer);
    let link = std::sync::Arc::new(link);
    std::thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let answer = answer.clone();
            let link = link.clone();
            std::thread::spawn(move || serve_one(answer.as_ref(), link.as_ref(), stream));
        }
    });
}
