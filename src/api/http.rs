use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

use percent_encoding::percent_decode_str;
use serde_json::Value;

use crate::api::calls::{DRAW_CHANGE_MAP, Engine, SET_SETTING};
use crate::api::dto::protocol::{LIST_WATCHES, STOP_WATCHING};
use crate::api::events::Events;

const INDEX: &str = include_str!("../../page/index.html");
const STYLE: &str = include_str!("../../page/obelus.css");
const SCRIPT: &str = include_str!("../../page/obelus.js");
const HISTORY_SCRIPT: &str = include_str!("../../page/history.js");
const PANES_SCRIPT: &str = include_str!("../../page/panes.js");
const ALLOWED_HOSTS: [&str; 2] = ["127.0.0.1", "localhost"];

struct Request {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    host: String,
}

struct Page {
    key: String,
    port: u16,
    engine: Engine,
    events: Arc<Events>,
}

fn answer(page: &Page, stream: TcpStream, command: &str, request: &Request) {
    let arguments: serde_json::Map<String, Value> = request
        .query
        .iter()
        .map(|(key, value)| (key.clone(), Value::String(value.clone())))
        .collect();
    let content_type = if command == DRAW_CHANGE_MAP {
        "image/svg+xml"
    } else {
        "application/json"
    };
    match page.engine.answer(command, &Value::Object(arguments)) {
        Ok(text) => respond(stream, "200 OK", content_type, text.as_bytes()),
        Err(message) => refuse(stream, "409 Conflict", &message),
    }
}

fn decoded(text: &str) -> String {
    percent_decode_str(text).decode_utf8_lossy().to_string()
}

fn read_request(stream: &TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut first = String::new();
    reader.read_line(&mut first).ok()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let mut host = String::new();
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).ok()? == 0 {
            break;
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("host")
        {
            host = value.trim().to_string();
        }
    }
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let query = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decoded(key), decoded(value))
        })
        .collect();
    Some(Request {
        method,
        path: decoded(path),
        query,
        host,
    })
}

fn respond(mut stream: TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(body))
        .and_then(|()| stream.flush());
}

fn refuse(stream: TcpStream, status: &str, message: &str) {
    respond(
        stream,
        status,
        "text/plain; charset=utf-8",
        message.as_bytes(),
    );
}

fn redirect(mut stream: TcpStream, location: &str) {
    let head = format!(
        "HTTP/1.1 308 Permanent Redirect\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    let _ = stream.write_all(head.as_bytes());
}

fn subscribe(mut stream: TcpStream, events: &Events) {
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: keep-alive\r\n\r\n";
    if stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.flush())
        .is_ok()
    {
        events.add(stream);
    }
}

fn host_allowed(host: &str, port: u16) -> bool {
    ALLOWED_HOSTS
        .iter()
        .any(|allowed| host == format!("{allowed}:{port}"))
}

fn handle(page: &Page, stream: TcpStream) {
    let Some(request) = read_request(&stream) else {
        return;
    };
    if !host_allowed(&request.host, page.port) {
        return refuse(stream, "403 Forbidden", "obelus serves only 127.0.0.1");
    }
    let root = format!("/{}", page.key);
    let Some(rest) = request.path.strip_prefix(&root) else {
        return refuse(stream, "404 Not Found", "not found");
    };
    match (request.method.as_str(), rest) {
        ("GET", "") => redirect(stream, &format!("{root}/")),
        ("GET", "/") => respond(
            stream,
            "200 OK",
            "text/html; charset=utf-8",
            INDEX.as_bytes(),
        ),
        ("GET", "/obelus.css") => respond(
            stream,
            "200 OK",
            "text/css; charset=utf-8",
            STYLE.as_bytes(),
        ),
        ("GET", "/obelus.js") => respond(
            stream,
            "200 OK",
            "text/javascript; charset=utf-8",
            SCRIPT.as_bytes(),
        ),
        ("GET", "/history.js") => respond(
            stream,
            "200 OK",
            "text/javascript; charset=utf-8",
            HISTORY_SCRIPT.as_bytes(),
        ),
        ("GET", "/panes.js") => respond(
            stream,
            "200 OK",
            "text/javascript; charset=utf-8",
            PANES_SCRIPT.as_bytes(),
        ),
        ("GET", "/fonts.css") => respond(
            stream,
            "200 OK",
            "text/css; charset=utf-8",
            draw::font_faces_css().as_bytes(),
        ),
        ("GET", "/palette.css") => respond(
            stream,
            "200 OK",
            "text/css; charset=utf-8",
            draw::palette_css().as_bytes(),
        ),
        ("GET", "/api/watches") => answer(page, stream, LIST_WATCHES, &request),
        ("POST", "/api/stop") => answer(page, stream, STOP_WATCHING, &request),
        ("POST", "/api/settings") => answer(page, stream, SET_SETTING, &request),
        (_, command) if command.starts_with("/api/") && command != "/api/events" => {
            answer(page, stream, &command["/api/".len()..], &request)
        }
        ("GET", "/api/events") => subscribe(stream, &page.events),
        _ => refuse(stream, "404 Not Found", "not found"),
    }
}

pub fn listen(listener: TcpListener, key: String, engine: Engine, events: Arc<Events>) {
    let port = listener
        .local_addr()
        .map(|address| address.port())
        .unwrap_or(0);
    let page = Arc::new(Page {
        key,
        port,
        engine,
        events,
    });
    std::thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let page = page.clone();
            std::thread::spawn(move || handle(&page, stream));
        }
    });
}
