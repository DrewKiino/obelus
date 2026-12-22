use std::fmt;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub line: u32,
    pub column: u32,
    pub target: Function,
}

pub trait Language: Send {
    fn name(&self) -> &'static str;
    fn owns(&self, path: &str) -> bool;
    fn is_test(&mut self, path: &str) -> bool;
    fn functions(&mut self, path: &str) -> Result<Vec<Function>, PortError>;
    fn calls(&mut self, function: &Function) -> Result<Vec<Call>, PortError>;
}

pub trait Repo: Send + Sync {
    fn compared(&self) -> Result<String, PortError>;
    fn changes(&self) -> Result<Vec<FileChange>, PortError>;
    fn older_lines(&self, path: &str) -> Result<Option<Vec<String>>, PortError>;
    fn newer_lines(&self, path: &str) -> Result<Option<Vec<String>>, PortError>;
}
