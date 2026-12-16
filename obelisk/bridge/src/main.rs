use std::io::{self, BufRead, BufReader, ErrorKind, Stdout, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use obelisk_protocol::{
    OBELISK_CLOSED, SERVER_NAME, ToolCall, ToolReply, decode, encode, instructions, socket_path,
    tools,
};
use serde_json::{Value, json};

const SUPPORTED_REVISIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
const METHOD_NOT_FOUND: i64 = -32601;

struct Rpc {
    stdout: Mutex<Stdout>,
}

impl Rpc {
    fn write(&self, message: &Value) {
        let mut stdout = self.stdout.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = writeln!(stdout, "{message}");
        let _ = stdout.flush();
    }

    fn respond(&self, id: Value, result: Value) {
        self.write(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }
}

fn initialize_result(params: &Value) -> Value {
    let requested = params["protocolVersion"].as_str().unwrap_or_default();
    let revision = if SUPPORTED_REVISIONS.contains(&requested) {
        requested
    } else {
        SUPPORTED_REVISIONS[0]
    };
    json!({
        "protocolVersion": revision,
        "capabilities": {"tools": {}},
        "serverInfo": {"name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION")},
        "instructions": instructions()
    })
}

fn asked(socket: &Path, call: &ToolCall) -> io::Result<ToolReply> {
    let mut stream = UnixStream::connect(socket)?;
    stream.write_all(encode(call).map_err(io::Error::other)?.as_bytes())?;
    stream.flush()?;
    let mut line = String::new();
    if BufReader::new(stream).read_line(&mut line)? == 0 {
        return Err(io::Error::new(
            ErrorKind::UnexpectedEof,
            "Obelisk closed the call without answering",
        ));
    }
    decode(&line).map_err(io::Error::other)
}

fn forward(socket: &Path, call: &ToolCall) -> ToolReply {
    match asked(socket, call) {
        Ok(reply) => reply,
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::NotFound | ErrorKind::ConnectionRefused
            ) =>
        {
            ToolReply::refused(OBELISK_CLOSED.to_string())
        }
        Err(error) => ToolReply::refused(format!("couldn't reach Obelisk: {error}")),
    }
}

fn serve(socket: PathBuf) {
    let rpc = Arc::new(Rpc {
        stdout: Mutex::new(io::stdout()),
    });
    let socket = Arc::new(socket);
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(id) = message.get("id").cloned() else {
            continue;
        };
        let method = message["method"].as_str().unwrap_or_default().to_string();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        match method.as_str() {
            "initialize" => rpc.respond(id, initialize_result(&params)),
            "ping" => rpc.respond(id, json!({})),
            "tools/list" => rpc.respond(id, json!({"tools": tools()})),
            "tools/call" => {
                let rpc = rpc.clone();
                let socket = socket.clone();
                std::thread::spawn(move || {
                    let call = ToolCall {
                        tool: params["name"].as_str().unwrap_or_default().to_string(),
                        arguments: params["arguments"].clone(),
                    };
                    let reply = forward(&socket, &call);
                    rpc.respond(
                        id,
                        json!({
                            "content": [{"type": "text", "text": reply.text}],
                            "isError": !reply.ok
                        }),
                    );
                });
            }
            _ => rpc.write(&json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {"code": METHOD_NOT_FOUND, "message": format!("method not found: {method}")}
            })),
        }
    }
}

fn main() {
    let Some(home) = std::env::var_os("HOME") else {
        eprintln!("obelisk-bridge: HOME is not set, so Obelisk's socket can't be found");
        std::process::exit(1);
    };
    serve(socket_path(Path::new(&home)));
}
