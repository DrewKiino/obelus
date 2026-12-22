use std::path::{Path, PathBuf};

use serde_json::json;
use uml::{Call, Function, Halt, Language, LanguageServer, Places, PortError};

use super::lsp::{LspServer, Readiness, ServerSpec};

const EXTENSIONS: [&str; 2] = [".kt", ".kts"];
const TEST_SOURCE_SETS: [&str; 2] = ["test", "androidTest"];

pub struct KotlinServer {
    pub command: Vec<String>,
    pub environment: Vec<(String, String)>,
}

impl Default for KotlinServer {
    fn default() -> KotlinServer {
        KotlinServer {
            command: vec!["kotlin-lsp".into(), "--stdio".into()],
            environment: Vec::new(),
        }
    }
}

pub struct Kotlin {
    folder: PathBuf,
    start: KotlinServer,
    halt: Halt,
    server: Option<LspServer>,
}

fn holder_name(symbol: &str) -> String {
    symbol.to_string()
}

fn language_id(_path: &str) -> &'static str {
    "kotlin"
}

impl Kotlin {
    pub fn new(folder: &Path, start: KotlinServer, halt: &Halt) -> Kotlin {
        Kotlin {
            folder: folder.to_path_buf(),
            start,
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
                    command: self.start.command.clone(),
                    environment: self.start.environment.clone(),
                    initialization_options: json!({}),
                    ready: Readiness::Imported,
                },
                &self.halt,
            )?);
        }
        self.server
            .as_mut()
            .ok_or_else(|| PortError("the Kotlin language server is not running".into()))
    }
}

impl Language for Kotlin {
    fn name(&self) -> &'static str {
        "kotlin"
    }

    fn owns(&self, path: &str) -> bool {
        EXTENSIONS.iter().any(|extension| path.ends_with(extension))
    }

    fn is_test(&mut self, path: &str) -> bool {
        let folders: Vec<&str> = path.split('/').collect();
        folders
            .windows(2)
            .any(|pair| pair[0] == "src" && TEST_SOURCE_SETS.contains(&pair[1]))
    }

    fn functions(&mut self, path: &str) -> Result<Vec<Function>, PortError> {
        self.server()?.functions(path, &holder_name)
    }

    fn calls(&mut self, function: &Function) -> Result<Vec<Call>, PortError> {
        self.server()?.calls(function, &holder_name)
    }
}

impl LanguageServer for Kotlin {
    fn places(&mut self, path: &str, line: u32, column: u32) -> Result<Places, PortError> {
        self.server()?.places(path, line, column)
    }
}
