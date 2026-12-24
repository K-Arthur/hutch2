//! Sandboxed inline HTML previews for the Desktop Files panel.
//!
//! Security model: a token-gated loopback HTTP origin serves only read-only,
//! canonicalized files inside the configured workspace. The UI embeds that
//! origin in a sandboxed iframe (`allow-scripts allow-same-origin`) whose
//! origin is distinct from the Tauri app origin. Paths reject traversal,
//! encoded separators, backslashes, NUL/control characters, Windows drive/UNC
//! forms, dotfiles/dotdirs, reserved names, symlink escapes and the app-data
//! directory. Responses are capped at 32 MiB, carry strict security headers
//! and a self-only CSP, and only GET/HEAD are accepted. Tokens are random
//! 128-bit values, expire on inactivity, and are revoked on close or shutdown.
//! The watcher only stats the entry file and paths already served for that
//! token, and emits debounced change notifications.

mod entry;
mod http;
mod inject;
mod manager;
mod mime;
mod paths;
mod server;
mod watch;

#[cfg(test)]
mod tests;

use std::sync::Arc;

pub use manager::{PreviewManager, validate_external_url};

/// Callback used by the preview watcher to announce file changes. The slices
/// hold workspace-relative paths that changed and paths that are now missing.
pub type ChangeSink = Arc<dyn Fn(&str, &[String], &[String]) + Send + Sync + 'static>;

/// User-facing preview failure with a stable code and plain-language message.
/// Messages never include preview tokens, bearer tokens or absolute paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewError {
    pub code: &'static str,
    pub message: String,
}

impl PreviewError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}
