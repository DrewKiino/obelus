use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

use percent_encoding::percent_decode_str;
use uml::{Comparison, PortError};

use crate::api::events::Events;
use crate::domain::settings;
use crate::infra::settings::SqliteSettings;
use crate::service::watch_service::Watching;

const INDEX: &str = include_str!("../../page/index.html");
const STYLE: &str = include_str!("../../page/obelus.css");
const SCRIPT: &str = include_str!("../../page/obelus.js");
const HISTORY_SCRIPT: &str = include_str!("../../page/history.js");
const PANES_SCRIPT: &str = include_str!("../../page/panes.js");
const ALLOWED_HOSTS: [&str; 2] = ["127.0.0.1", "localhost"];
const HISTORY_PAGE: usize = 200;

struct Request {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    host: String,
}

impl Request {
    fn parameter(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

struct Page {
    key: String,
    port: u16,
    watching: Watching,
    settings: Arc<SqliteSettings>,
    events: Arc<Events>,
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
        ("GET", "/api/watches") => match serde_json::to_vec(&page.watching.shown()) {
            Ok(body) => respond(stream, "200 OK", "application/json", &body),
            Err(error) => refuse(stream, "500 Internal Server Error", &error.to_string()),
        },
        ("GET", "/api/diff") => {
            let (Some(id), Some(file)) = (request.parameter("id"), request.parameter("file"))
            else {
                return refuse(stream, "400 Bad Request", "id and file are required");
            };
            match page.watching.diff(id, file) {
                Ok(json) => respond(stream, "200 OK", "application/json", json.as_bytes()),
                Err(error) => refuse(stream, "409 Conflict", &error.0),
            }
        }
        ("GET", "/api/places") => {
            let (Some(id), Some(file), Some(line), Some(column)) = (
                request.parameter("id"),
                request.parameter("file"),
                request.parameter("line").and_then(|line| line.parse().ok()),
                request
                    .parameter("column")
                    .and_then(|column| column.parse().ok()),
            ) else {
                return refuse(
                    stream,
                    "400 Bad Request",
                    "id, file, line and column are required",
                );
            };
            match page.watching.places(id, file, line, column) {
                Ok(json) => respond(stream, "200 OK", "application/json", json.as_bytes()),
                Err(error) => refuse(stream, "409 Conflict", &error.0),
            }
        }
        ("GET", "/api/file") => {
            let (Some(id), Some(file)) = (request.parameter("id"), request.parameter("file"))
            else {
                return refuse(stream, "400 Bad Request", "id and file are required");
            };
            match page.watching.file(id, file) {
                Ok(json) => respond(stream, "200 OK", "application/json", json.as_bytes()),
                Err(error) => refuse(stream, "409 Conflict", &error.0),
            }
        }
        ("GET", "/api/drawing") => {
            let (Some(id), Some(sequence)) =
                (request.parameter("id"), request.parameter("sequence"))
            else {
                return refuse(stream, "400 Bad Request", "id and sequence are required");
            };
            match page.watching.drawing(id, sequence) {
                Ok(svg) => respond(stream, "200 OK", "image/svg+xml", svg.as_bytes()),
                Err(error) => refuse(stream, "409 Conflict", &error.0),
            }
        }
        ("GET", "/api/components") => {
            let Some(id) = request.parameter("id") else {
                return refuse(stream, "400 Bad Request", "id is required");
            };
            match page.watching.components(id) {
                Ok(svg) => respond(stream, "200 OK", "image/svg+xml", svg.as_bytes()),
                Err(error) => refuse(stream, "409 Conflict", &error.0),
            }
        }
        ("GET", "/api/history") => {
            let Some(id) = request.parameter("id") else {
                return refuse(stream, "400 Bad Request", "id is required");
            };
            let from = request
                .parameter("from")
                .and_then(|from| from.parse().ok())
                .unwrap_or(0);
            let count = request
                .parameter("count")
                .and_then(|count| count.parse().ok())
                .unwrap_or(HISTORY_PAGE);
            match page.watching.history(id, from, count) {
                Ok(json) => respond(stream, "200 OK", "application/json", json.as_bytes()),
                Err(error) => refuse(stream, "409 Conflict", &error.0),
            }
        }
        ("GET", "/api/marks") => {
            let Some(id) = request.parameter("id") else {
                return refuse(stream, "400 Bad Request", "id is required");
            };
            match page.watching.marks(id) {
                Ok(json) => respond(stream, "200 OK", "application/json", json.as_bytes()),
                Err(error) => refuse(stream, "409 Conflict", &error.0),
            }
        }
        ("POST", "/api/set_diff") => {
            let (Some(id), Some(comparison)) = (
                request.parameter("id"),
                request
                    .parameter("comparison")
                    .and_then(|comparison| serde_json::from_str::<Comparison>(comparison).ok()),
            ) else {
                return refuse(
                    stream,
                    "400 Bad Request",
                    "id and a comparison in JSON are required",
                );
            };
            match page.watching.set_diff(id, &comparison).and_then(|started| {
                serde_json::to_vec(&started).map_err(|error| PortError(error.to_string()))
            }) {
                Ok(body) => respond(stream, "200 OK", "application/json", &body),
                Err(error) => refuse(stream, "409 Conflict", &error.0),
            }
        }
        ("POST", "/api/stop") => {
            let Some(id) = request.parameter("id") else {
                return refuse(stream, "400 Bad Request", "id is required");
            };
            match page.watching.stop(id) {
                Ok(()) => respond(stream, "204 No Content", "text/plain", b""),
                Err(error) => refuse(stream, "404 Not Found", &error.0),
            }
        }
        ("GET", "/api/settings") => {
            match page.settings.all().and_then(|all| {
                serde_json::to_vec(&all).map_err(|error| PortError(error.to_string()))
            }) {
                Ok(body) => respond(stream, "200 OK", "application/json", &body),
                Err(error) => refuse(stream, "500 Internal Server Error", &error.0),
            }
        }
        ("POST", "/api/settings") => {
            let (Some(key), Some(value)) = (request.parameter("key"), request.parameter("value"))
            else {
                return refuse(stream, "400 Bad Request", "key and value are required");
            };
            if !settings::accepts(key, value) {
                return refuse(stream, "400 Bad Request", "obelus has no such setting");
            }
            match page.settings.set(key, value) {
                Ok(()) => respond(stream, "204 No Content", "text/plain", b""),
                Err(error) => refuse(stream, "500 Internal Server Error", &error.0),
            }
        }
        ("GET", "/api/events") => subscribe(stream, &page.events),
        _ => refuse(stream, "404 Not Found", "not found"),
    }
}

pub fn listen(
    listener: TcpListener,
    key: String,
    watching: Watching,
    settings: Arc<SqliteSettings>,
    events: Arc<Events>,
) {
    let port = listener
        .local_addr()
        .map(|address| address.port())
        .unwrap_or(0);
    let page = Arc::new(Page {
        key,
        port,
        watching,
        settings,
        events,
    });
    std::thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let page = page.clone();
            std::thread::spawn(move || handle(&page, stream));
        }
    });
}
