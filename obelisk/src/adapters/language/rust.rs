use std::path::{Path, PathBuf};

use diff_core::{Call, Function, Language, PortError};
use serde_json::json;

use super::lsp::{LspServer, Readiness, ServerSpec};

pub struct Rust {
    folder: PathBuf,
    server: Option<LspServer>,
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
    pub fn new(folder: &Path) -> Rust {
        Rust {
            folder: folder.to_path_buf(),
            server: None,
        }
    }

    fn server(&mut self) -> Result<&mut LspServer, PortError> {
        if self.server.is_none() {
            self.server = Some(LspServer::start(
                &self.folder,
                ServerSpec {
                    language_id: "rust",
                    command: vec!["rust-analyzer".into()],
                    initialization_options: json!({
                        "files": {"watcher": "server"},
                        "cargo": {"buildScripts": {"enable": true}},
                        "procMacro": {"enable": true},
                        "checkOnSave": false
                    }),
                    ready: Readiness::Quiescent,
                },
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

    fn functions(&mut self, path: &str) -> Result<Vec<Function>, PortError> {
        self.server()?.functions(path, &holder_name)
    }

    fn calls(&mut self, function: &Function) -> Result<Vec<Call>, PortError> {
        self.server()?.calls(function, &holder_name)
    }
}
