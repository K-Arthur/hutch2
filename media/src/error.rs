//! Typed engine error model shared by the host protocol and render worker.

use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineError {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub retryable: bool,
}

impl EngineError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            retryable: false,
        }
    }

    pub fn retryable(mut self, retryable: bool) -> Self {
        self.retryable = retryable;
        self
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for EngineError {}

pub type EngineResult<T> = Result<T, EngineError>;

pub fn invalid(code: &str, message: impl Into<String>) -> EngineError {
    EngineError::new(code, message)
}

/// True when an I/O failure or tool diagnostic means the scratch/output
/// filesystem is out of space or over quota. ENOSPC (28) and EDQUOT (122) are
/// the Linux values; the text check covers other platforms and FFmpeg stderr.
pub fn is_disk_full(error: &std::io::Error) -> bool {
    #[cfg(unix)]
    if matches!(error.raw_os_error(), Some(28) | Some(122)) {
        return true;
    }
    is_disk_full_text(&error.to_string())
}

pub fn is_disk_full_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("no space left")
        || lower.contains("disk quota")
        || lower.contains("insufficient storage")
        || lower.contains("enospc")
}

pub fn io_error(code: &str, message: String, error: &std::io::Error) -> EngineError {
    if is_disk_full(error) {
        EngineError::new("disk_full", format!("{message}: {error}"))
    } else {
        EngineError::new(code, format!("{message}: {error}"))
    }
}
