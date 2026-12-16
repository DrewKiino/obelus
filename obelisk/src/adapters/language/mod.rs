pub mod kotlin;
pub mod lsp;
pub mod rust;
pub mod swift;
pub mod typescript;

use std::path::Path;

use diff_core::{Language, Languages};

pub struct LanguageServers;

impl Languages for LanguageServers {
    fn for_folder(&self, folder: &Path) -> Vec<Box<dyn Language>> {
        vec![
            Box::new(kotlin::Kotlin::new(folder)),
            Box::new(rust::Rust::new(folder)),
            Box::new(swift::Swift::new(folder)),
            Box::new(typescript::TypeScript::new(folder)),
        ]
    }
}
