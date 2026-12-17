use std::io::{self, BufRead, Stdout, Write};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::api::client;
use crate::api::dto::protocol::{SERVER_NAME, ToolReply, instructions, tools};
use crate::common::lock::locked;
use crate::common::paths::Paths;

const SUPPORTED_REVISIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
const METHOD_NOT_FOUND: i64 = -32601;

struct Rpc {
    stdout: Mutex<Stdout>,
}

impl Rpc {
    fn write(&self, message: &Value) {
        let mut stdout = locked(&self.stdout);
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

pub fn run(paths: Paths) -> Result<(), String> {
    let rpc = Arc::new(Rpc {
        stdout: Mutex::new(io::stdout()),
    });
    let paths = Arc::new(paths);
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
                let paths = paths.clone();
                std::thread::spawn(move || {
                    let tool = params["name"].as_str().unwrap_or_default();
                    let reply = client::call(&paths, tool, params["arguments"].clone())
                        .unwrap_or_else(ToolReply::refused);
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
    Ok(())
}
