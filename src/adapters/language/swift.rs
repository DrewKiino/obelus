use std::path::{Path, PathBuf};

use diff_core::{Call, Function, Language, PortError};
use serde_json::json;

use super::lsp::{LspServer, Readiness, ServerSpec};

const PACKAGE_MANIFEST: &str = "Package.swift";
const XCODE_SUFFIXES: [&str; 2] = [".xcodeproj", ".xcworkspace"];
const ACCESSOR_PREFIXES: [&str; 2] = ["getter:", "setter:"];

pub struct Swift {
    folder: PathBuf,
    server: Option<LspServer>,
}

fn holder_name(symbol: &str) -> String {
    symbol.to_string()
}

fn holds_xcode_project(folder: &Path) -> bool {
    std::fs::read_dir(folder).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            XCODE_SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
        })
    })
}

impl Swift {
    pub fn new(folder: &Path) -> Swift {
        Swift {
            folder: folder.to_path_buf(),
            server: None,
        }
    }

    fn check_project(&self, path: &str) -> Result<(), PortError> {
        let mut at = self.folder.join(path);
        while at.pop() && at.starts_with(&self.folder) {
            if at.join(PACKAGE_MANIFEST).is_file() {
                return Ok(());
            }
            if holds_xcode_project(&at) {
                return Err(PortError(format!(
                    "{path} is in an Xcode project, and Obelisk reads Swift calls only in a Swift package for now"
                )));
            }
        }
        Err(PortError(format!("{path} is in no Swift package")))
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
        self.check_project(path)?;
        if self.server.is_none() {
            self.server = Some(LspServer::start(
                &self.folder,
                ServerSpec {
                    language_id: |_| "swift",
                    command: vec!["sourcekit-lsp".into()],
                    initialization_options: json!({}),
                    ready: Readiness::Synchronized,
                },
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

    fn functions(&mut self, path: &str) -> Result<Vec<Function>, PortError> {
        self.server_for(path)?.functions(path, &holder_name)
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
