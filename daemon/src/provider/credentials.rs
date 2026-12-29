//! The daemon's credential seam.
//!
//! `CredentialStore` exposes only the named operations on the secret
//! allowlist. Each call builds a validated `SecretRequest`; a backend cannot be
//! asked for an arbitrary reference or an unlisted operation. `SystemCredentials`
//! is the production backend (OS keychain through `secret-tool`, plus `env:`
//! references); tests inject their own backend through the same trait.

mod allowlist;
mod backend;
mod file_store;
mod keychain_tool;
#[cfg(windows)]
mod keychain_windows;

use std::path::{Path, PathBuf};

pub use allowlist::{SecretAction, SecretReply, SecretRequest, allowlist_operations};

/// The credential seam every daemon path uses. Implementations execute only
/// validated requests; callers use the named operations below.
pub trait CredentialStore: Send + Sync {
    /// Execute one already-validated request against the backing store.
    fn execute(&self, request: SecretRequest) -> Result<SecretReply, String>;

    /// Invoke an operation by its allowlisted name. An unknown operation, an
    /// action mismatch or a reference outside the operation's slot family is
    /// refused before `execute` runs.
    fn invoke(
        &self,
        operation: &str,
        reference: &str,
        secret: Option<&str>,
    ) -> Result<SecretReply, String> {
        let request = SecretRequest::new(operation, reference, secret)?;
        self.execute(request)
    }

    /// Read a hosted or per-bot provider key.
    fn provider_key_resolve(&self, reference: &str) -> Result<String, String> {
        resolve_reply(
            self.invoke("provider_key.resolve", reference, None)?,
            "provider_key.resolve",
        )
    }

    /// Store a hosted or per-bot provider key.
    fn provider_key_store(&self, reference: &str, secret: &str) -> Result<(), String> {
        store_reply(
            self.invoke("provider_key.store", reference, Some(secret))?,
            "provider_key.store",
        )
    }

    /// Remove a provider key slot and report whether it existed.
    fn provider_key_remove(&self, reference: &str) -> Result<bool, String> {
        remove_reply(
            self.invoke("provider_key.remove", reference, None)?,
            "provider_key.remove",
        )
    }

    /// Report whether a provider key slot exists without reading its value.
    fn provider_key_present(&self, reference: &str) -> Result<bool, String> {
        present_reply(
            self.invoke("provider_key.present", reference, None)?,
            "provider_key.present",
        )
    }

    /// Read an OpenCode Go or Command Code plan key.
    fn plan_key_resolve(&self, reference: &str) -> Result<String, String> {
        resolve_reply(
            self.invoke("plan_key.resolve", reference, None)?,
            "plan_key.resolve",
        )
    }

    /// Store an OpenCode Go or Command Code plan key.
    fn plan_key_store(&self, reference: &str, secret: &str) -> Result<(), String> {
        store_reply(
            self.invoke("plan_key.store", reference, Some(secret))?,
            "plan_key.store",
        )
    }

    /// Remove a plan key slot and report whether it existed.
    fn plan_key_remove(&self, reference: &str) -> Result<bool, String> {
        remove_reply(
            self.invoke("plan_key.remove", reference, None)?,
            "plan_key.remove",
        )
    }

    /// Read the stored ChatGPT sign-in token set.
    fn chatgpt_tokens_resolve(&self, reference: &str) -> Result<String, String> {
        resolve_reply(
            self.invoke("chatgpt_tokens.resolve", reference, None)?,
            "chatgpt_tokens.resolve",
        )
    }

    /// Store the ChatGPT sign-in token set.
    fn chatgpt_tokens_store(&self, reference: &str, secret: &str) -> Result<(), String> {
        store_reply(
            self.invoke("chatgpt_tokens.store", reference, Some(secret))?,
            "chatgpt_tokens.store",
        )
    }

    /// Remove the ChatGPT sign-in token set and report whether it existed.
    fn chatgpt_tokens_remove(&self, reference: &str) -> Result<bool, String> {
        remove_reply(
            self.invoke("chatgpt_tokens.remove", reference, None)?,
            "chatgpt_tokens.remove",
        )
    }

    /// Read the Firebase service-account credential.
    fn fcm_credential_resolve(&self, reference: &str) -> Result<String, String> {
        resolve_reply(
            self.invoke("fcm_credential.resolve", reference, None)?,
            "fcm_credential.resolve",
        )
    }

    /// Read a configured Telegram or email channel credential.
    fn channel_credential_resolve(&self, reference: &str) -> Result<String, String> {
        resolve_reply(
            self.invoke("channel_credential.resolve", reference, None)?,
            "channel_credential.resolve",
        )
    }

    /// Remove a configured Telegram or email channel credential.
    fn channel_credential_remove(&self, reference: &str) -> Result<bool, String> {
        remove_reply(
            self.invoke("channel_credential.remove", reference, None)?,
            "channel_credential.remove",
        )
    }

    /// Read one social platform token bundle by its keychain reference.
    fn platform_tokens_resolve(&self, reference: &str) -> Result<String, String> {
        resolve_reply(
            self.invoke("platform_tokens.resolve", reference, None)?,
            "platform_tokens.resolve",
        )
    }

    /// Store one social platform token bundle (JSON text, never logged).
    fn platform_tokens_store(&self, reference: &str, secret: &str) -> Result<(), String> {
        store_reply(
            self.invoke("platform_tokens.store", reference, Some(secret))?,
            "platform_tokens.store",
        )
    }

    /// Remove one social platform token bundle slot.
    fn platform_tokens_remove(&self, reference: &str) -> Result<bool, String> {
        remove_reply(
            self.invoke("platform_tokens.remove", reference, None)?,
            "platform_tokens.remove",
        )
    }

    /// Report whether a platform token slot exists without reading it.
    fn platform_tokens_present(&self, reference: &str) -> Result<bool, String> {
        present_reply(
            self.invoke("platform_tokens.present", reference, None)?,
            "platform_tokens.present",
        )
    }

    /// Read one generative video provider API key.
    fn videogen_key_resolve(&self, reference: &str) -> Result<String, String> {
        resolve_reply(
            self.invoke("videogen_key.resolve", reference, None)?,
            "videogen_key.resolve",
        )
    }

    /// Store one generative video provider API key.
    fn videogen_key_store(&self, reference: &str, secret: &str) -> Result<(), String> {
        store_reply(
            self.invoke("videogen_key.store", reference, Some(secret))?,
            "videogen_key.store",
        )
    }

    /// Remove one generative video provider API key slot.
    fn videogen_key_remove(&self, reference: &str) -> Result<bool, String> {
        remove_reply(
            self.invoke("videogen_key.remove", reference, None)?,
            "videogen_key.remove",
        )
    }

    /// Report whether a generative video provider key slot exists without reading it.
    fn videogen_key_present(&self, reference: &str) -> Result<bool, String> {
        present_reply(
            self.invoke("videogen_key.present", reference, None)?,
            "videogen_key.present",
        )
    }

    /// Read one MCP server credential (API key or OAuth token) by reference.
    fn mcp_credential_resolve(&self, reference: &str) -> Result<String, String> {
        resolve_reply(
            self.invoke("mcp_credential.resolve", reference, None)?,
            "mcp_credential.resolve",
        )
    }

    /// Store one MCP server credential; the value never enters config or logs.
    fn mcp_credential_store(&self, reference: &str, secret: &str) -> Result<(), String> {
        store_reply(
            self.invoke("mcp_credential.store", reference, Some(secret))?,
            "mcp_credential.store",
        )
    }

    /// Remove one MCP server credential slot.
    fn mcp_credential_remove(&self, reference: &str) -> Result<bool, String> {
        remove_reply(
            self.invoke("mcp_credential.remove", reference, None)?,
            "mcp_credential.remove",
        )
    }

    /// Report whether an MCP credential slot exists without reading it.
    fn mcp_credential_present(&self, reference: &str) -> Result<bool, String> {
        present_reply(
            self.invoke("mcp_credential.present", reference, None)?,
            "mcp_credential.present",
        )
    }

    /// Read the Ed25519 key that signs this user's bot packages.
    fn publisher_key_resolve(&self, reference: &str) -> Result<String, String> {
        resolve_reply(
            self.invoke("publisher_key.resolve", reference, None)?,
            "publisher_key.resolve",
        )
    }

    /// Store the bot package publisher key, made once on first export.
    fn publisher_key_store(&self, reference: &str, secret: &str) -> Result<(), String> {
        store_reply(
            self.invoke("publisher_key.store", reference, Some(secret))?,
            "publisher_key.store",
        )
    }

    /// Report whether the publisher key exists without reading it.
    fn publisher_key_present(&self, reference: &str) -> Result<bool, String> {
        present_reply(
            self.invoke("publisher_key.present", reference, None)?,
            "publisher_key.present",
        )
    }
}

fn reply_kind(reply: &SecretReply) -> &'static str {
    match reply {
        SecretReply::Value(_) => "value",
        SecretReply::Stored => "stored",
        SecretReply::Removed(_) => "removed",
        SecretReply::Present(_) => "present",
    }
}

fn resolve_reply(reply: SecretReply, operation: &str) -> Result<String, String> {
    match reply {
        SecretReply::Value(value) => Ok(value),
        other => Err(format!(
            "secret operation {operation} expected a value, got {}",
            reply_kind(&other)
        )),
    }
}

fn store_reply(reply: SecretReply, operation: &str) -> Result<(), String> {
    match reply {
        SecretReply::Stored => Ok(()),
        other => Err(format!(
            "secret operation {operation} expected stored, got {}",
            reply_kind(&other)
        )),
    }
}

fn remove_reply(reply: SecretReply, operation: &str) -> Result<bool, String> {
    match reply {
        SecretReply::Removed(removed) => Ok(removed),
        other => Err(format!(
            "secret operation {operation} expected removed, got {}",
            reply_kind(&other)
        )),
    }
}

fn present_reply(reply: SecretReply, operation: &str) -> Result<bool, String> {
    match reply {
        SecretReply::Present(present) => Ok(present),
        other => Err(format!(
            "secret operation {operation} expected present, got {}",
            reply_kind(&other)
        )),
    }
}

/// The production credential store: the OS keychain, the permissioned secret
/// file fallback, and process environment references.
#[derive(Clone, Debug, Default)]
pub struct SystemCredentials {
    app_data: Option<PathBuf>,
    file_only: bool,
}

impl SystemCredentials {
    pub fn new() -> Self {
        Self::default()
    }

    /// Scope the secret-file fallback to a specific app-data directory.
    pub fn for_app_data(app_data: &Path) -> Self {
        Self {
            app_data: Some(app_data.to_path_buf()),
            file_only: false,
        }
    }

    /// Use only the permissioned secret file (no OS keychain).
    pub fn file_store(app_data: &Path) -> Self {
        Self {
            app_data: Some(app_data.to_path_buf()),
            file_only: true,
        }
    }
}

impl CredentialStore for SystemCredentials {
    fn execute(&self, request: SecretRequest) -> Result<SecretReply, String> {
        let force_file = self.file_only
            || std::env::var("HUTCH_CREDENTIAL_STORE")
                .is_ok_and(|value| value.trim().eq_ignore_ascii_case("file"));
        backend::execute(&request, self.app_data.as_deref(), force_file)
    }
}

/// Compatibility wrapper used by setup status; routed through the allowlisted
/// `provider_key.present` operation, never a direct keychain lookup.
pub fn keychain_present(reference: &str) -> bool {
    SystemCredentials::new()
        .provider_key_present(reference)
        .unwrap_or(false)
}

#[cfg(test)]
mod tests;
