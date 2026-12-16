pub mod lsp;
pub mod rust;

use std::path::Path;

use diff_core::{Language, PortError};

pub fn for_folder(folder: &Path) -> Result<Vec<Box<dyn Language>>, PortError> {
    Ok(vec![Box::new(rust::Rust::new(folder))])
}
