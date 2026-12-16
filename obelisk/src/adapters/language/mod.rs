pub mod kotlin;
pub mod lsp;
pub mod rust;
pub mod swift;
pub mod typescript;

use std::path::Path;

use diff_core::{Language, PortError};

pub fn for_folder(folder: &Path) -> Result<Vec<Box<dyn Language>>, PortError> {
    Ok(vec![
        Box::new(kotlin::Kotlin::new(folder)),
        Box::new(rust::Rust::new(folder)),
        Box::new(swift::Swift::new(folder)),
        Box::new(typescript::TypeScript::new(folder)),
    ])
}
