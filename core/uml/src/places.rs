use serde::Serialize;

use crate::ports::{Language, PortError};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Place {
    pub path: String,
    pub line: u32,
    pub column: u32,
    pub inside: bool,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaceKind {
    Definition,
    Callers,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Places {
    pub kind: PlaceKind,
    pub places: Vec<Place>,
}

pub trait LanguageServer: Language {
    fn places(&mut self, path: &str, line: u32, column: u32) -> Result<Places, PortError>;
}
