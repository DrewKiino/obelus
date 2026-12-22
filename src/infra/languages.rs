use std::path::{Path, PathBuf};

use language_servers::{Kotlin, KotlinServer, Rust, Swift, SwiftFolders, TypeScript};
use uml::{Halt, LanguageServer};

use crate::domain::ports::Languages;

pub struct LanguageServers {
    pub swift_cache: PathBuf,
}

impl Languages for LanguageServers {
    fn for_folder(&self, folder: &Path, halt: &Halt) -> Vec<Box<dyn LanguageServer>> {
        let swift_folders = SwiftFolders {
            packages: self.swift_cache.join("packages"),
            indexes: self.swift_cache.join("projects"),
        };
        vec![
            Box::new(Kotlin::new(folder, KotlinServer::default(), halt)),
            Box::new(Rust::new(folder, halt)),
            Box::new(Swift::new(folder, &swift_folders, halt)),
            Box::new(TypeScript::new(folder, halt)),
        ]
    }
}
