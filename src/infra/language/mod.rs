pub mod kotlin;
pub mod lsp;
pub mod rust;
pub mod swift;
pub mod typescript;
mod xcode;

use std::path::{Path, PathBuf};

use crate::domain::ports::{Halt, LanguageServer, Languages};

pub struct LanguageServers {
    pub swift_cache: PathBuf,
}

impl Languages for LanguageServers {
    fn for_folder(&self, folder: &Path, halt: &Halt) -> Vec<Box<dyn LanguageServer>> {
        vec![
            Box::new(kotlin::Kotlin::new(folder, halt)),
            Box::new(rust::Rust::new(folder, halt)),
            Box::new(swift::Swift::new(folder, &self.swift_cache, halt)),
            Box::new(typescript::TypeScript::new(folder, halt)),
        ]
    }
}
