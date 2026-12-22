use std::path::{Path, PathBuf};

use serde_json::json;
use uml::{Call, Function, Halt, Language, LanguageServer, Places, PortError};

use super::lsp::{LspServer, Readiness, ServerSpec};
use super::xcode::{Xcode, holds_xcode_project};

const PACKAGE_MANIFEST: &str = "Package.swift";
const PACKAGE_TESTS_FOLDER: &str = "Tests";
const ACCESSOR_PREFIXES: [&str; 2] = ["getter:", "setter:"];

#[derive(Clone, Debug)]
pub struct SwiftFolders {
    pub packages: PathBuf,
    pub indexes: PathBuf,
}

pub struct Swift {
    folder: PathBuf,
    halt: Halt,
    server: Option<LspServer>,
    xcode: Xcode,
}

enum Home {
    Package,
    Xcode(PathBuf),
}

fn holder_name(symbol: &str) -> String {
    symbol.to_string()
}

impl Swift {
    pub fn new(folder: &Path, folders: &SwiftFolders, halt: &Halt) -> Swift {
        Swift {
            folder: folder.to_path_buf(),
            halt: halt.clone(),
            server: None,
            xcode: Xcode::new(folder, folders, halt),
        }
    }

    fn home_of(&self, path: &str) -> Result<Home, PortError> {
        let mut at = self.folder.join(path);
        while at.pop() && at.starts_with(&self.folder) {
            if at.join(PACKAGE_MANIFEST).is_file() {
                return Ok(Home::Package);
            }
            if holds_xcode_project(&at) {
                return Ok(Home::Xcode(at));
            }
        }
        Err(PortError(
            "the file is in no Swift package and no Xcode project".into(),
        ))
    }

    fn reads_stored_property(&self, target: &Function) -> bool {
        let names_accessor = ACCESSOR_PREFIXES
            .iter()
            .any(|prefix| target.name.split('.').any(|part| part.starts_with(prefix)));
        if !names_accessor || target.first_line != target.last_line {
            return false;
        }
        std::fs::read_to_string(self.folder.join(&target.path))
            .ok()
            .and_then(|text| {
                text.lines()
                    .nth(target.first_line as usize - 1)
                    .map(|line| !line.contains('{'))
            })
            .unwrap_or(false)
    }

    fn server_for(&mut self, path: &str) -> Result<&mut LspServer, PortError> {
        if let Home::Xcode(holder) = self.home_of(path)? {
            return self.xcode.server_for(&holder, path);
        }
        if self.server.is_none() {
            self.server = Some(LspServer::start(
                &self.folder,
                ServerSpec {
                    language_id: |_| "swift",
                    command: vec!["sourcekit-lsp".into()],
                    environment: Vec::new(),
                    initialization_options: json!({}),
                    ready: Readiness::Synchronized,
                },
                &self.halt,
            )?);
        }
        let server = self
            .server
            .as_mut()
            .ok_or_else(|| PortError("sourcekit-lsp is not running".into()))?;
        server.synchronize()?;
        Ok(server)
    }
}

impl Language for Swift {
    fn name(&self) -> &'static str {
        "swift"
    }

    fn owns(&self, path: &str) -> bool {
        path.ends_with(".swift")
    }

    fn is_test(&mut self, path: &str) -> bool {
        match self.home_of(path) {
            Ok(Home::Xcode(holder)) => self.xcode.in_test_target(&holder, path),
            Ok(Home::Package) => path.split('/').any(|folder| folder == PACKAGE_TESTS_FOLDER),
            Err(_) => false,
        }
    }

    fn functions(&mut self, path: &str) -> Result<Vec<Function>, PortError> {
        self.server_for(path)?
            .functions_and_properties(path, &holder_name)
    }

    fn calls(&mut self, function: &Function) -> Result<Vec<Call>, PortError> {
        let calls = self
            .server_for(&function.path)?
            .calls(function, &holder_name)?;
        Ok(calls
            .into_iter()
            .filter(|call| !self.reads_stored_property(&call.target))
            .collect())
    }
}

impl LanguageServer for Swift {
    fn places(&mut self, path: &str, line: u32, column: u32) -> Result<Places, PortError> {
        self.server_for(path)?.places(path, line, column)
    }
}
