use std::path::{Path, PathBuf};

use indexmap::IndexSet;
use serde_json::json;
use uml::{Call, Function, Halt, Language, LanguageServer, Places, PortError};

use super::lsp::{LspServer, Readiness, ServerSpec};

const MANIFEST: &str = "Cargo.toml";

pub struct Rust {
    folder: PathBuf,
    halt: Halt,
    server: Option<LspServer>,
    projects: IndexSet<String>,
}

fn holder_name(symbol: &str) -> String {
    let Some(rest) = symbol.strip_prefix("impl") else {
        return symbol.to_string();
    };
    let rest = rest.trim_start();
    let rest = if rest.starts_with('<') {
        let mut depth = 0;
        let mut end = 0;
        for (at, ch) in rest.char_indices() {
            match ch {
                '<' => depth += 1,
                '>' => {
                    depth -= 1;
                    if depth == 0 {
                        end = at + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        rest[end..].trim_start()
    } else {
        rest
    };
    let implemented = rest.rsplit(" for ").next().unwrap_or(rest);
    implemented
        .split(['<', ' '])
        .next()
        .unwrap_or(implemented)
        .to_string()
}

impl Rust {
    pub fn new(folder: &Path, halt: &Halt) -> Rust {
        Rust {
            folder: folder.to_path_buf(),
            halt: halt.clone(),
            server: None,
            projects: IndexSet::new(),
        }
    }

    fn manifest_of(&self, path: &str) -> Result<String, PortError> {
        let mut at = self.folder.join(path);
        while at.pop() && at.starts_with(&self.folder) {
            let manifest = at.join(MANIFEST);
            if manifest.is_file() {
                return Ok(manifest.to_string_lossy().to_string());
            }
        }
        Err(PortError(format!("{path} is in no Cargo project")))
    }

    fn server_for(&mut self, path: &str) -> Result<&mut LspServer, PortError> {
        let manifest = self.manifest_of(path)?;
        if self.projects.insert(manifest) {
            self.server = None;
        }
        if self.server.is_none() {
            let linked: Vec<&String> = self.projects.iter().collect();
            self.server = Some(LspServer::start(
                &self.folder,
                ServerSpec {
                    language_id: |_| "rust",
                    command: vec!["rust-analyzer".into()],
                    environment: Vec::new(),
                    initialization_options: json!({
                        "linkedProjects": linked,
                        "files": {"watcher": "server"},
                        "cargo": {"buildScripts": {"enable": true}},
                        "procMacro": {"enable": true},
                        "checkOnSave": false
                    }),
                    ready: Readiness::Quiescent,
                },
                &self.halt,
            )?);
        }
        self.server
            .as_mut()
            .ok_or_else(|| PortError("rust-analyzer is not running".into()))
    }
}

impl Language for Rust {
    fn name(&self) -> &'static str {
        "rust"
    }

    fn owns(&self, path: &str) -> bool {
        path.ends_with(".rs")
    }

    fn is_test(&mut self, path: &str) -> bool {
        path.split('/').any(|folder| folder == "tests")
    }

    fn functions(&mut self, path: &str) -> Result<Vec<Function>, PortError> {
        self.server_for(path)?.functions(path, &holder_name)
    }

    fn calls(&mut self, function: &Function) -> Result<Vec<Call>, PortError> {
        self.server_for(&function.path)?
            .calls(function, &holder_name)
    }
}

impl LanguageServer for Rust {
    fn places(&mut self, path: &str, line: u32, column: u32) -> Result<Places, PortError> {
        self.server_for(path)?.places(path, line, column)
    }
}
