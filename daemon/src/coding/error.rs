//! Structured errors for the coding workspace domain.
//!
//! Every failure carries a stable problem code, a human message and an HTTP
//! status so the channel route layer never invents its own mapping. Codes are
//! closed strings; policy, engine and workspace failures keep their own code.

use std::fmt;

#[derive(Clone, Debug)]
pub struct CodingError {
    pub code: &'static str,
    pub message: String,
    pub status: u16,
}

impl CodingError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            status: default_status(code),
        }
    }

    pub fn with_status(code: &'static str, status: u16, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            status,
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid_request", message)
    }

    pub fn unavailable(message: impl Into<String>) -> Self {
        Self::new("engine_unavailable", message)
    }

    pub fn backend(message: impl Into<String>) -> Self {
        Self::new("backend_error", message)
    }
}

impl fmt::Display for CodingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CodingError {}

fn default_status(code: &str) -> u16 {
    match code {
        "invalid_request"
        | "invalid_body"
        | "workspace_missing"
        | "workspace_not_directory"
        | "workspace_not_absolute"
        | "workspace_not_readable"
        | "workspace_not_writable"
        | "invalid_engine"
        | "invalid_mode"
        | "invalid_worktree" => 400,
        "workspace_not_found"
        | "session_not_found"
        | "engine_not_found"
        | "run_not_found"
        | "worktree_not_found" => 404,
        "workspace_exists"
        | "run_active"
        | "session_busy"
        | "session_pool_full"
        | "workspace_untrusted"
        | "engine_auth_required"
        | "engine_not_ready"
        | "git_not_repository" => 409,
        "unsupported_capability" | "policy_denied" => 422,
        "engine_unavailable" | "backend_error" | "engine_auth_failed" | "git_failed" => 502,
        _ => 502,
    }
}
