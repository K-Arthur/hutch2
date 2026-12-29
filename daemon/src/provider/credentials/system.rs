//! Production credential backend wiring: the OS keychain, the encrypted
//! Vault fallback and process environment references.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use crate::vault::{Vault, VaultError};

use super::backend;
use super::{CredentialStore, SecretReply, SecretRequest};

/// The production credential store: the OS keychain, the encrypted Vault
/// fallback and process environment references. `vault:` references resolve
/// through Vault; keychain slots fall back to the encrypted store when no OS
/// keychain is available or `HUTCH_CREDENTIAL_STORE=file` is set. The master
/// key is never generated implicitly.
#[derive(Clone)]
pub struct SystemCredentials {
    app_data: Option<PathBuf>,
    file_only: bool,
    vault: Arc<OnceLock<Result<Arc<Vault>, String>>>,
}

impl fmt::Debug for SystemCredentials {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SystemCredentials")
            .field("app_data", &self.app_data)
            .field("file_only", &self.file_only)
            .finish_non_exhaustive()
    }
}

impl Default for SystemCredentials {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemCredentials {
    pub fn new() -> Self {
        Self {
            app_data: None,
            file_only: false,
            vault: Arc::new(OnceLock::new()),
        }
    }

    /// Scope the encrypted fallback to a specific app-data directory.
    pub fn for_app_data(app_data: &Path) -> Self {
        Self {
            app_data: Some(app_data.to_path_buf()),
            file_only: false,
            vault: Arc::new(OnceLock::new()),
        }
    }

    /// Use only the permissioned encrypted Vault fallback (no OS keychain).
    pub fn file_store(app_data: &Path) -> Self {
        Self {
            app_data: Some(app_data.to_path_buf()),
            file_only: true,
            vault: Arc::new(OnceLock::new()),
        }
    }

    /// Use the encrypted fallback with an explicit master key. Callers that
    /// already hold the key material (embedding or tests) use this; production
    /// paths load the key from `HUTCH_VAULT_MASTER_KEY`, `HUTCH_VAULT_KEY_FILE`,
    /// or the OS keychain.
    pub fn file_store_with_master(app_data: &Path, master_key_hex: &str) -> Result<Self, String> {
        let vault = Vault::open_with_master(app_data, master_key_hex)
            .map_err(|error| format!("vault {}: {error}", error.code()))?;
        let cell = OnceLock::new();
        let _ = cell.set(Ok(Arc::new(vault)));
        Ok(Self {
            app_data: Some(app_data.to_path_buf()),
            file_only: true,
            vault: Arc::new(cell),
        })
    }

    fn opened_vault(&self) -> Result<Arc<Vault>, String> {
        if let Some(existing) = self.vault.get() {
            return existing.clone();
        }
        let opened = match &self.app_data {
            Some(app_data) => Vault::open(app_data).map(Arc::new),
            None => crate::supervisor::paths::app_data_dir()
                .map_err(|error| {
                    VaultError::Io(format!("cannot resolve the app-data folder: {error}"))
                })
                .and_then(|app_data| Vault::open(&app_data).map(Arc::new)),
        }
        .map_err(|error| format!("vault {}: {error}", error.code()));
        let _ = self.vault.set(opened);
        self.vault
            .get()
            .cloned()
            .unwrap_or_else(|| Err("the vault is unavailable".to_string()))
    }
}

impl CredentialStore for SystemCredentials {
    fn execute(&self, request: SecretRequest) -> Result<SecretReply, String> {
        let force_file = self.file_only
            || std::env::var("HUTCH_CREDENTIAL_STORE")
                .is_ok_and(|value| value.trim().eq_ignore_ascii_case("file"));
        let vault = || self.opened_vault();
        backend::execute(&request, force_file, &vault)
    }
}
