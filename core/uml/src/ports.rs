use std::fmt;

use serde::Serialize;

use diff::FileChange;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortError(pub String);

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PortError {}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Function {
    pub name: String,
    pub container: Option<String>,
    pub path: String,
    pub first_line: u32,
    pub last_line: u32,
    pub name_line: u32,
    pub name_column: u32,
}

impl Function {
    pub fn id(&self) -> String {
        format!("{}:{}:{}", self.path, self.first_line, self.name)
    }

    pub fn holder(&self) -> String {
        self.container.clone().unwrap_or_else(|| {
            self.path
                .rsplit('/')
                .next()
                .unwrap_or(&self.path)
                .to_string()
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub line: u32,
    pub column: u32,
    pub target: Function,
}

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

pub trait Language: Send {
    fn name(&self) -> &'static str;
    fn owns(&self, path: &str) -> bool;
    fn functions(&mut self, path: &str) -> Result<Vec<Function>, PortError>;
    fn calls(&mut self, function: &Function) -> Result<Vec<Call>, PortError>;
    fn places(&mut self, path: &str, line: u32, column: u32) -> Result<Places, PortError>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Liveness {
    Live { branch: String },
    Gone { reason: String },
}

pub trait Repo: Send + Sync {
    fn liveness(&self) -> Liveness;
    fn floor(&self) -> Result<String, PortError>;
    fn reading_folder(&self) -> Result<std::path::PathBuf, PortError>;
    fn changes(&self) -> Result<Vec<FileChange>, PortError>;
    fn baseline_lines(&self, path: &str) -> Result<Option<Vec<String>>, PortError>;
    fn folder_lines(&self, path: &str) -> Result<Option<Vec<String>>, PortError>;
    fn patch(&self, path: &str, context: u32) -> Result<String, PortError>;
}

pub trait Highlighter: Send + Sync {
    fn tokens(&self, path: &str, text: &str) -> diff::review::LineTokens;
}

pub trait Changes: Send + Sync {
    fn watch(
        &self,
        folder: &std::path::Path,
        changed: Box<dyn Fn() + Send + 'static>,
    ) -> Result<Box<dyn Send>, PortError>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Range {
    pub floor: Option<String>,
    pub ceiling: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchRecord {
    pub id: String,
    pub folder: String,
    pub range: Range,
}

pub trait Store: Send + Sync {
    fn watches(&self) -> Result<Vec<WatchRecord>, PortError>;
    fn add(&self, folder: &str, range: &Range) -> Result<WatchRecord, PortError>;
    fn set_range(&self, id: &str, range: &Range) -> Result<(), PortError>;
    fn remove(&self, id: &str) -> Result<(), PortError>;
}

pub trait Repos: Send + Sync {
    fn resolve(&self, folder: &std::path::Path, revision: &str) -> Result<String, PortError>;
    fn open(&self, folder: &std::path::Path, range: &Range) -> Box<dyn Repo>;
}

pub trait Languages: Send + Sync {
    fn for_folder(&self, folder: &std::path::Path) -> Vec<Box<dyn Language>>;
}
