use std::fmt;

use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};

#[derive(Debug)]
pub enum AppError {
    NotFound(String),
    Invalid(String),
    Git(String),
    NoRepo,
    Stale(String),
    NotBuilt { command: &'static str, lane: &'static str },
}

impl AppError {
    pub fn kind(&self) -> &'static str {
        match self {
            AppError::NotFound(_) => "not_found",
            AppError::Invalid(_) => "invalid",
            AppError::Git(_) => "git",
            AppError::NoRepo => "no_repo",
            AppError::Stale(_) => "stale",
            AppError::NotBuilt { .. } => "not_built",
        }
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppError::NotFound(message) => write!(formatter, "not found: {message}"),
            AppError::Invalid(message) => write!(formatter, "{message}"),
            AppError::Git(message) => write!(formatter, "git: {message}"),
            AppError::NoRepo => write!(formatter, "no repository is open"),
            AppError::Stale(message) => write!(formatter, "stale: {message}"),
            AppError::NotBuilt { command, lane } => write!(formatter, "{command} is not built yet (lane {lane})"),
        }
    }
}

impl std::error::Error for AppError {}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut fields = serializer.serialize_struct("AppError", 2)?;
        fields.serialize_field("kind", self.kind())?;
        fields.serialize_field("message", &self.to_string())?;
        fields.end()
    }
}
