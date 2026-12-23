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
mod tests {
    use super::*;

    #[test]
    fn allowlist_is_the_named_inventory_only() {
        assert_eq!(
            allowlist_operations(),
            vec![
                "provider_key.resolve",
                "provider_key.store",
                "provider_key.remove",
                "provider_key.present",
                "plan_key.resolve",
                "plan_key.store",
                "plan_key.remove",
                "chatgpt_tokens.resolve",
                "chatgpt_tokens.store",
                "chatgpt_tokens.remove",
                "fcm_credential.resolve",
                "channel_credential.resolve",
                "channel_credential.remove",
            ]
        );
    }

    #[test]
    fn unknown_operations_and_bad_references_are_refused() {
        let error = SecretRequest::new("keychain.export", "keychain:hutch/openrouter", None)
            .expect_err("not listed");
        assert!(error.contains("not on the allowlist"), "{error}");
        assert!(
            SecretRequest::new("provider_key.resolve", "keychain:other/openrouter", None).is_err()
        );
        assert!(
            SecretRequest::new("provider_key.resolve", "keychain:hutch/chatgpt", None).is_err()
        );
        assert!(
            SecretRequest::new("plan_key.store", "keychain:hutch/openrouter", Some("x")).is_err()
        );
        assert!(
            SecretRequest::new(
                "channel_credential.resolve",
                "keychain:hutch/email/password",
                None
            )
            .is_ok()
        );
    }

    #[test]
    fn keychain_present_reads_env_without_touching_the_keychain() {
        assert!(keychain_present("env:HOME"));
        assert!(!keychain_present("env:HUTCH_MISSING_SETUP_CREDENTIAL"));
    }

    #[test]
    fn file_store_round_trips_through_the_allowlisted_seam() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "hutch-system-credentials-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("scratch");
        let credentials = SystemCredentials::file_store(&dir);
        let reference = format!("keychain:{}/file-test", allowlist_service());
        assert!(
            !credentials
                .provider_key_present(&reference)
                .expect("present")
        );
        credentials
            .provider_key_store(&reference, "file-secret")
            .expect("store");
        assert!(
            credentials
                .provider_key_present(&reference)
                .expect("present")
        );
        assert_eq!(
            credentials
                .provider_key_resolve(&reference)
                .expect("resolve"),
            "file-secret"
        );
        assert!(credentials.provider_key_remove(&reference).expect("remove"));
        assert!(
            !credentials
                .provider_key_present(&reference)
                .expect("present")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_store_present_surfaces_corruption_instead_of_absent() {
        let nanosecond_dir = std::env::temp_dir().join(format!(
            "hutch-system-credentials-corrupt-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(nanosecond_dir.join("secrets")).expect("dir");
        std::fs::write(
            nanosecond_dir.join("secrets/credentials.json"),
            "{not-json secret-value",
        )
        .expect("write");
        let credentials = SystemCredentials::file_store(&nanosecond_dir);
        let reference = format!("keychain:{}/file-present", allowlist_service());
        let error = credentials
            .provider_key_present(&reference)
            .expect_err("corrupt file must not look absent");
        assert!(!error.contains("secret-value"), "{error}");
        let _ = std::fs::remove_dir_all(&nanosecond_dir);
    }

    fn allowlist_service() -> String {
        "hutch".to_string()
    }
}
