use std::path::{Path, PathBuf};

use serde_json::json;
use uml::{Call, Function, Halt, Language, LanguageServer, Places, PortError};

use super::lsp::{LspServer, Readiness, ServerSpec};

const EXTENSIONS: [&str; 4] = [".ts", ".tsx", ".mts", ".cts"];
const TEST_NAME_PARTS: [&str; 2] = [".test.", ".spec."];

pub struct TypeScript {
    folder: PathBuf,
    halt: Halt,
    server: Option<LspServer>,
}

fn holder_name(symbol: &str) -> String {
    symbol.to_string()
}

fn language_id(path: &str) -> &'static str {
    if path.ends_with(".tsx") {
        "typescriptreact"
    } else {
        "typescript"
    }
}

impl TypeScript {
    pub fn new(folder: &Path, halt: &Halt) -> TypeScript {
        TypeScript {
            folder: folder.to_path_buf(),
            halt: halt.clone(),
            server: None,
        }
    }

    fn server(&mut self) -> Result<&mut LspServer, PortError> {
        if self.server.is_none() {
            self.server = Some(LspServer::start(
                &self.folder,
                ServerSpec {
                    language_id,
                    command: vec!["tsc".into(), "--lsp".into(), "--stdio".into()],
                    environment: Vec::new(),
                    initialization_options: json!({}),
                    ready: Readiness::Initialized,
                },
                &self.halt,
            )?);
        }
        self.server
            .as_mut()
            .ok_or_else(|| PortError("the TypeScript language server is not running".into()))
    }
}

impl Language for TypeScript {
    fn name(&self) -> &'static str {
        "typescript"
    }

    fn owns(&self, path: &str) -> bool {
        EXTENSIONS.iter().any(|extension| path.ends_with(extension))
    }

    fn is_test(&mut self, path: &str) -> bool {
        let file_name = path.rsplit('/').next().unwrap_or(path);
        path.split('/').any(|folder| folder == "__tests__")
            || TEST_NAME_PARTS.iter().any(|part| file_name.contains(part))
    }

    fn functions(&mut self, path: &str) -> Result<Vec<Function>, PortError> {
        self.server()?.functions(path, &holder_name)
    }

    fn calls(&mut self, function: &Function) -> Result<Vec<Call>, PortError> {
        self.server()?.calls(function, &holder_name)
    }
}

impl LanguageServer for TypeScript {
    fn places(&mut self, path: &str, line: u32, column: u32) -> Result<Places, PortError> {
        self.server()?.places(path, line, column)
    }
}
