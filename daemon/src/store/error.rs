use std::fmt;
use std::io;

use crate::json::JsonError;

#[derive(Debug)]
pub enum StoreError {
    Io { context: String, source: io::Error },
    Json { context: String, source: JsonError },
    Invalid(String),
    DuplicateRunStart(String),
    AlreadyEnded(String),
    UnknownRun(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { context, source } => write!(formatter, "{context}: {source}"),
            Self::Json { context, source } => write!(formatter, "{context}: {source}"),
            Self::Invalid(message) => write!(formatter, "invalid transcript record: {message}"),
            Self::DuplicateRunStart(run_id) => {
                write!(formatter, "run {run_id} has already started")
            }
            Self::AlreadyEnded(run_id) => write!(formatter, "run {run_id} has already ended"),
            Self::UnknownRun(run_id) => write!(formatter, "run {run_id} has not started"),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Json { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<JsonError> for StoreError {
    fn from(error: JsonError) -> Self {
        Self::Json {
            context: "parse transcript record".to_string(),
            source: error,
        }
    }
}
