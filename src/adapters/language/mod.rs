pub mod kotlin;
pub mod lsp;
pub mod rust;
pub mod swift;
pub mod typescript;
mod xcode;

use std::path::{Path, PathBuf};

use diff_core::{Language, Languages};

pub struct LanguageServers {
    pub swift_cache: PathBuf,
}

impl Languages for LanguageServers {
    fn for_folder(&self, folder: &Path) -> Vec<Box<dyn Language>> {
        vec![
            Box::new(kotlin::Kotlin::new(folder)),
            Box::new(rust::Rust::new(folder)),
            Box::new(swift::Swift::new(folder, &self.swift_cache)),
            Box::new(typescript::TypeScript::new(folder)),
        ]
    }
}
