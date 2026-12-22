use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

use crate::lock::{locked, waited};
use indexmap::{IndexMap, IndexSet};
use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};
use serde_json::{Value, json};
use uml::{Call, Function, Halt, Place, PlaceKind, Places, PortError};

const PLACE_TEXT_LIMIT: usize = 200;
const PATH_KEEPS: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'[')
    .add(b']')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');
const FILE_SCHEME: &str = "file://";
const SYMBOL_FUNCTION_KINDS: [u64; 3] = [6, 9, 12];
const SYMBOL_PROPERTY_KIND: u64 = 7;
const SYMBOL_HOLDER_KINDS: [u64; 7] = [2, 3, 5, 10, 11, 19, 23];

pub struct ServerSpec {
    pub language_id: fn(&str) -> &'static str,
    pub command: Vec<String>,
    pub environment: Vec<(String, String)>,
    pub initialization_options: Value,
    pub ready: Readiness,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Readiness {
    Quiescent,
    Initialized,
    Synchronized,
    Imported,
}

#[derive(Default)]
struct ServerState {
    dead: Option<String>,
    quiescent: bool,
    imported: Option<Result<(), String>>,
    active_progress: IndexSet<String>,
    progress_seen: bool,
}

type Waiting = Arc<Mutex<IndexMap<u64, Sender<Result<Value, String>>>>>;

pub struct LspServer {
    child: Arc<Mutex<Child>>,
    writer: Arc<Mutex<Option<ChildStdin>>>,
    waiting: Waiting,
    state: Arc<(Mutex<ServerState>, Condvar)>,
    next_id: u64,
    root: PathBuf,
    language_id: fn(&str) -> &'static str,
    opened: IndexMap<String, (i64, String)>,
    symbols: IndexMap<String, (String, FileSymbols)>,
}

fn send(writer: &Mutex<Option<ChildStdin>>, message: &Value) -> Result<(), String> {
    let body = message.to_string();
    let mut writer = locked(writer);
    let Some(writer) = writer.as_mut() else {
        return Err("the language server's input is closed".to_string());
    };
    write!(writer, "Content-Length: {}\r\n\r\n{body}", body.len())
        .and_then(|()| writer.flush())
        .map_err(|error| error.to_string())
}

fn read_message(reader: &mut impl BufRead) -> Option<Value> {
    let mut length = None;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).ok()? == 0 {
            return None;
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some(value) = header.strip_prefix("Content-Length:") {
            length = value.trim().parse::<usize>().ok();
        }
    }
    let mut body = vec![0; length?];
    reader.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

fn answer_server_request(
    writer: &Mutex<Option<ChildStdin>>,
    id: &Value,
    method: &str,
    params: &Value,
) {
    let result = match method {
        "workspace/configuration" => {
            let count = params["items"].as_array().map_or(0, Vec::len);
            Value::Array(vec![Value::Null; count])
        }
        "workspace/workspaceFolders" => Value::Array(Vec::new()),
        _ => Value::Null,
    };
    let _ = send(
        writer,
        &json!({"jsonrpc": "2.0", "id": id, "result": result}),
    );
}

fn note_notification(state: &(Mutex<ServerState>, Condvar), method: &str, params: &Value) {
    let (lock, changed) = state;
    let mut state = locked(lock);
    match method {
        "experimental/serverStatus" => {
            state.quiescent = params["quiescent"].as_bool().unwrap_or(false);
        }
        "intellij/workspaceImportState" if params["phase"] == "FINISHED" => {
            let failed: Vec<String> = params["folders"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|folder| folder["status"] != "SUCCESS")
                .map(|folder| {
                    format!(
                        "{} ({})",
                        folder["folderUri"].as_str().unwrap_or_default(),
                        folder["status"].as_str().unwrap_or_default()
                    )
                })
                .collect();
            state.imported = Some(if failed.is_empty() {
                Ok(())
            } else {
                Err(format!(
                    "the language server could not import {}",
                    failed.join(", ")
                ))
            });
        }
        "$/progress" => {
            let token = params["token"].to_string();
            match params["value"]["kind"].as_str() {
                Some("begin") => {
                    state.progress_seen = true;
                    state.active_progress.insert(token);
                }
                Some("end") => {
                    state.active_progress.shift_remove(&token);
                }
                _ => {}
            }
        }
        _ => return,
    }
    changed.notify_all();
}

fn read_loop(
    stdout: impl Read,
    writer: Arc<Mutex<Option<ChildStdin>>>,
    waiting: Waiting,
    state: Arc<(Mutex<ServerState>, Condvar)>,
) {
    let mut reader = BufReader::new(stdout);
    while let Some(message) = read_message(&mut reader) {
        let method = message["method"].as_str();
        match (message.get("id"), method) {
            (Some(id), Some(method)) => {
                answer_server_request(&writer, id, method, &message["params"]);
            }
            (Some(id), None) => {
                let Some(id) = id.as_u64() else { continue };
                if let Some(sender) = locked(&waiting).shift_remove(&id) {
                    let answer = match message.get("error") {
                        Some(error) => {
                            Err(error["message"].as_str().unwrap_or("error").to_string())
                        }
                        None => Ok(message["result"].clone()),
                    };
                    let _ = sender.send(answer);
                }
            }
            (None, Some(method)) => note_notification(&state, method, &message["params"]),
            (None, None) => {}
        }
    }
    let (lock, changed) = &*state;
    locked(lock).dead = Some("the language server stopped".to_string());
    changed.notify_all();
    locked(&waiting).clear();
}

pub fn uri_of(path: &Path) -> String {
    format!(
        "{FILE_SCHEME}{}",
        utf8_percent_encode(&path.to_string_lossy(), PATH_KEEPS)
    )
}

fn path_of_uri(uri: &str) -> PathBuf {
    let raw = uri.strip_prefix(FILE_SCHEME).unwrap_or(uri);
    PathBuf::from(percent_decode_str(raw).decode_utf8_lossy().to_string())
}

fn line_of(position: &Value) -> u32 {
    position["line"].as_u64().unwrap_or(0) as u32 + 1
}

fn column_of(position: &Value) -> u32 {
    position["character"].as_u64().unwrap_or(0) as u32
}

impl LspServer {
    pub fn start(root: &Path, spec: ServerSpec, halt: &Halt) -> Result<LspServer, PortError> {
        if halt.halted() {
            return Err(PortError("the watch stopped".into()));
        }
        let (program, arguments) = spec
            .command
            .split_first()
            .ok_or_else(|| PortError("no language server command".into()))?;
        let mut child = Command::new(program)
            .args(arguments)
            .envs(spec.environment.iter().cloned())
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| PortError(format!("{program} could not start: {error}")))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| PortError(format!("{program} has no input")))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| PortError(format!("{program} has no output")))?;
        let writer = Arc::new(Mutex::new(Some(stdin)));
        let waiting: Waiting = Arc::new(Mutex::new(IndexMap::new()));
        let state = Arc::new((Mutex::new(ServerState::default()), Condvar::new()));
        {
            let (writer, waiting, state) = (writer.clone(), waiting.clone(), state.clone());
            std::thread::spawn(move || read_loop(stdout, writer, waiting, state));
        }
        let child = Arc::new(Mutex::new(child));
        {
            let child = Arc::downgrade(&child);
            halt.on_halt(Box::new(move || {
                if let Some(child) = child.upgrade() {
                    let _ = locked(&child).kill();
                }
            }));
        }
        let mut server = LspServer {
            child,
            writer,
            waiting,
            state,
            next_id: 1,
            root: root.to_path_buf(),
            language_id: spec.language_id,
            opened: IndexMap::new(),
            symbols: IndexMap::new(),
        };
        server.initialize(&spec)?;
        server.wait_ready(spec.ready)?;
        if spec.ready == Readiness::Synchronized {
            server.synchronize()?;
        }
        Ok(server)
    }

    fn initialize(&mut self, spec: &ServerSpec) -> Result<(), PortError> {
        let root_uri = uri_of(&self.root);
        let name = self
            .root
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        self.request(
            "initialize",
            json!({
                "processId": std::process::id(),
                "rootUri": root_uri,
                "workspaceFolders": [{"uri": root_uri, "name": name}],
                "initializationOptions": spec.initialization_options,
                "capabilities": {
                    "textDocument": {
                        "documentSymbol": {"hierarchicalDocumentSymbolSupport": true},
                        "callHierarchy": {"dynamicRegistration": false},
                        "definition": {"linkSupport": true},
                        "synchronization": {"didSave": true}
                    },
                    "window": {"workDoneProgress": true},
                    "workspace": {"workspaceFolders": true, "configuration": true},
                    "experimental": {"serverStatusNotification": true}
                }
            }),
        )?;
        self.notify("initialized", json!({}))
    }

    fn wait_ready(&self, readiness: Readiness) -> Result<(), PortError> {
        let (lock, changed) = &*self.state;
        let mut state = locked(lock);
        loop {
            if let Some(reason) = &state.dead {
                return Err(PortError(reason.clone()));
            }
            let ready = match readiness {
                Readiness::Quiescent => state.quiescent,
                Readiness::Initialized | Readiness::Synchronized => true,
                Readiness::Imported => match &state.imported {
                    Some(Ok(())) => true,
                    Some(Err(reason)) => return Err(PortError(reason.clone())),
                    None => false,
                },
            };
            if ready {
                return Ok(());
            }
            state = waited(changed, state);
        }
    }

    fn notify(&self, method: &str, params: Value) -> Result<(), PortError> {
        send(
            &self.writer,
            &json!({"jsonrpc": "2.0", "method": method, "params": params}),
        )
        .map_err(PortError)
    }

    pub fn synchronize(&mut self) -> Result<(), PortError> {
        self.request("workspace/synchronize", json!({"index": true}))
            .map(|_| ())
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value, PortError> {
        let id = self.next_id;
        self.next_id += 1;
        let (sender, answer): (Sender<_>, Receiver<_>) = channel();
        locked(&self.waiting).insert(id, sender);
        if let Some(reason) = locked(&self.state.0).dead.clone() {
            locked(&self.waiting).shift_remove(&id);
            return Err(PortError(format!("{method}: {reason}")));
        }
        send(
            &self.writer,
            &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
        )
        .map_err(PortError)?;
        match answer.recv() {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(message)) => Err(PortError(format!("{method}: {message}"))),
            Err(_) => Err(PortError(format!(
                "{method}: the language server stopped before it answered"
            ))),
        }
    }

    fn relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.root).map_or_else(
            |_| path.to_string_lossy().to_string(),
            |inside| inside.to_string_lossy().to_string(),
        )
    }

    fn sync(&mut self, path: &str) -> Result<(String, String), PortError> {
        let absolute = self.root.join(path);
        let uri = uri_of(&absolute);
        let text = std::fs::read_to_string(&absolute)
            .map_err(|error| PortError(format!("{path}: {error}")))?;
        match self.opened.get(&uri).cloned() {
            None => {
                self.notify(
                    "textDocument/didOpen",
                    json!({"textDocument": {"uri": uri, "languageId": (self.language_id)(path), "version": 1, "text": text}}),
                )?;
                self.opened.insert(uri.clone(), (1, text.clone()));
            }
            Some((version, known)) if known != text => {
                let version = version + 1;
                self.notify(
                    "textDocument/didChange",
                    json!({"textDocument": {"uri": uri, "version": version}, "contentChanges": [{"text": text}]}),
                )?;
                self.opened.insert(uri.clone(), (version, text.clone()));
            }
            Some(_) => {}
        }
        Ok((uri, text))
    }

    pub fn functions(
        &mut self,
        path: &str,
        holder_name: &dyn Fn(&str) -> String,
    ) -> Result<Vec<Function>, PortError> {
        Ok(self.file_symbols(path, holder_name)?.functions)
    }

    pub fn functions_and_properties(
        &mut self,
        path: &str,
        holder_name: &dyn Fn(&str) -> String,
    ) -> Result<Vec<Function>, PortError> {
        let symbols = self.file_symbols(path, holder_name)?;
        Ok([symbols.functions, symbols.properties].concat())
    }

    fn file_symbols(
        &mut self,
        path: &str,
        holder_name: &dyn Fn(&str) -> String,
    ) -> Result<FileSymbols, PortError> {
        let (uri, text) = self.sync(path)?;
        if let Some((known, symbols)) = self.symbols.get(path)
            && *known == text
        {
            return Ok(symbols.clone());
        }
        let found = self.request(
            "textDocument/documentSymbol",
            json!({"textDocument": {"uri": uri}}),
        )?;
        let mut symbols = FileSymbols::default();
        for symbol in found.as_array().into_iter().flatten() {
            collect_symbols(symbol, None, path, holder_name, &mut symbols);
        }
        self.symbols
            .insert(path.to_string(), (text, symbols.clone()));
        Ok(symbols)
    }

    pub fn calls(
        &mut self,
        function: &Function,
        holder_name: &dyn Fn(&str) -> String,
    ) -> Result<Vec<Call>, PortError> {
        let (uri, _) = self.sync(&function.path)?;
        let items = self.request(
            "textDocument/prepareCallHierarchy",
            json!({
                "textDocument": {"uri": uri},
                "position": {"line": function.name_line - 1, "character": function.name_column}
            }),
        )?;
        let Some(item) = items.as_array().and_then(|items| items.first()).cloned() else {
            return Ok(Vec::new());
        };
        let outgoing = self.request("callHierarchy/outgoingCalls", json!({"item": item}))?;
        let mut calls = Vec::new();
        for call in outgoing.as_array().into_iter().flatten() {
            let target = self.target_of(&call["to"], holder_name)?;
            for range in call["fromRanges"].as_array().into_iter().flatten() {
                calls.push(Call {
                    line: line_of(&range["start"]),
                    column: column_of(&range["start"]),
                    target: target.clone(),
                });
            }
        }
        Ok(calls)
    }

    pub fn places(&mut self, path: &str, line: u32, column: u32) -> Result<Places, PortError> {
        let (uri, _) = self.sync(path)?;
        let at = json!({
            "textDocument": {"uri": uri},
            "position": {"line": line.saturating_sub(1), "character": column}
        });
        let found = self.request("textDocument/definition", at.clone())?;
        let definitions = locations_of(&found);
        let clicked = self.root.join(path);
        let on_definition = definitions.iter().any(|(target, range)| {
            *target == clicked && holds(range, line.saturating_sub(1), column)
        });
        if !on_definition {
            return Ok(Places {
                kind: PlaceKind::Definition,
                places: definitions
                    .iter()
                    .map(|(target, range)| self.place(target, &range["start"]))
                    .collect(),
            });
        }
        let items = self.request("textDocument/prepareCallHierarchy", at)?;
        let mut places = Vec::new();
        if let Some(item) = items.as_array().and_then(|items| items.first()).cloned() {
            let incoming = self.request("callHierarchy/incomingCalls", json!({"item": item}))?;
            for call in incoming.as_array().into_iter().flatten() {
                let caller = path_of_uri(call["from"]["uri"].as_str().unwrap_or_default());
                for range in call["fromRanges"].as_array().into_iter().flatten() {
                    places.push(self.place(&caller, &range["start"]));
                }
            }
        }
        Ok(Places {
            kind: PlaceKind::Callers,
            places,
        })
    }

    fn place(&self, absolute: &Path, start: &Value) -> Place {
        let line = line_of(start);
        let text = std::fs::read_to_string(absolute)
            .ok()
            .and_then(|text| {
                text.lines()
                    .nth(line as usize - 1)
                    .map(|line| line.trim().to_string())
            })
            .unwrap_or_default();
        Place {
            path: self.relative(absolute),
            line,
            column: column_of(start),
            inside: absolute.starts_with(&self.root),
            text: text.chars().take(PLACE_TEXT_LIMIT).collect(),
        }
    }

    fn target_of(
        &mut self,
        item: &Value,
        holder_name: &dyn Fn(&str) -> String,
    ) -> Result<Function, PortError> {
        let absolute = path_of_uri(item["uri"].as_str().unwrap_or_default());
        let path = self.relative(&absolute);
        let name_line = line_of(&item["selectionRange"]["start"]);
        let name = item["name"].as_str().unwrap_or_default();
        let names_a_type = SYMBOL_HOLDER_KINDS.contains(&item["kind"].as_u64().unwrap_or(0));
        let mut target = Function {
            name: name.to_string(),
            container: names_a_type.then(|| holder_name(name)),
            path: if absolute.starts_with(&self.root) {
                path.clone()
            } else {
                absolute.to_string_lossy().to_string()
            },
            first_line: line_of(&item["range"]["start"]),
            last_line: line_of(&item["range"]["end"]),
            name_line,
            name_column: column_of(&item["selectionRange"]["start"]),
        };
        if !absolute.starts_with(&self.root) {
            return Ok(target);
        }
        let symbols = self.file_symbols(&path, holder_name)?;
        if let Some(known) = symbols
            .functions
            .into_iter()
            .find(|function| function.name_line == name_line)
        {
            return Ok(known);
        }
        if target.container.is_none() {
            target.container = symbols
                .holders
                .into_iter()
                .filter(|holder| (holder.first_line..=holder.last_line).contains(&name_line))
                .min_by_key(|holder| holder.last_line - holder.first_line)
                .map(|holder| holder.name);
        }
        Ok(target)
    }
}

fn locations_of(found: &Value) -> Vec<(PathBuf, Value)> {
    let listed = match found {
        Value::Array(items) => items.clone(),
        Value::Null => Vec::new(),
        single => vec![single.clone()],
    };
    listed
        .iter()
        .filter_map(|location| {
            let uri = location["targetUri"]
                .as_str()
                .or_else(|| location["uri"].as_str())?;
            let range = if location["targetSelectionRange"].is_object() {
                location["targetSelectionRange"].clone()
            } else {
                location["range"].clone()
            };
            Some((path_of_uri(uri), range))
        })
        .collect()
}

fn holds(range: &Value, line: u32, column: u32) -> bool {
    let point = |position: &Value| {
        (
            position["line"].as_u64().unwrap_or(0),
            position["character"].as_u64().unwrap_or(0),
        )
    };
    let at = (u64::from(line), u64::from(column));
    point(&range["start"]) <= at && at <= point(&range["end"])
}

#[derive(Clone, Default)]
struct Holder {
    name: String,
    first_line: u32,
    last_line: u32,
}

#[derive(Clone, Default)]
struct FileSymbols {
    functions: Vec<Function>,
    properties: Vec<Function>,
    holders: Vec<Holder>,
}

fn collect_symbols(
    symbol: &Value,
    holder: Option<&str>,
    path: &str,
    holder_name: &dyn Fn(&str) -> String,
    out: &mut FileSymbols,
) {
    let kind = symbol["kind"].as_u64().unwrap_or(0);
    let name = symbol["name"].as_str().unwrap_or_default();
    let callers = if SYMBOL_FUNCTION_KINDS.contains(&kind) {
        Some(&mut out.functions)
    } else if kind == SYMBOL_PROPERTY_KIND {
        Some(&mut out.properties)
    } else {
        None
    };
    if let Some(callers) = callers {
        callers.push(Function {
            name: name.to_string(),
            container: holder.map(str::to_string),
            path: path.to_string(),
            first_line: line_of(&symbol["range"]["start"]),
            last_line: line_of(&symbol["range"]["end"]),
            name_line: line_of(&symbol["selectionRange"]["start"]),
            name_column: column_of(&symbol["selectionRange"]["start"]),
        });
    }
    let next_holder = if SYMBOL_HOLDER_KINDS.contains(&kind) {
        out.holders.push(Holder {
            name: holder_name(name),
            first_line: line_of(&symbol["range"]["start"]),
            last_line: line_of(&symbol["range"]["end"]),
        });
        Some(holder_name(name))
    } else {
        holder.map(str::to_string)
    };
    for child in symbol["children"].as_array().into_iter().flatten() {
        collect_symbols(child, next_holder.as_deref(), path, holder_name, out);
    }
}

impl Drop for LspServer {
    fn drop(&mut self) {
        let _ = self.request("shutdown", Value::Null);
        let _ = self.notify("exit", Value::Null);
        locked(&self.writer).take();
        let _ = locked(&self.child).wait();
    }
}
