use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use crate::provider::credentials::{CredentialStore, SecretAction, SecretReply, SecretRequest};
use crate::provider::types::{AuthMethod, ProviderAuth, ProviderInfo};

use super::*;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("hutch-auth-{name}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&path).expect("temp dir");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
struct MemoryCredentials {
    values: Mutex<BTreeMap<String, String>>,
}

impl MemoryCredentials {
    fn with(self, reference: &str, secret: &str) -> Self {
        self.values
            .lock()
            .expect("values")
            .insert(reference.to_string(), secret.to_string());
        self
    }

    fn has(&self, reference: &str) -> bool {
        self.values.lock().expect("values").contains_key(reference)
    }
}

impl CredentialStore for MemoryCredentials {
    fn execute(&self, request: SecretRequest) -> Result<SecretReply, String> {
        let mut values = self.values.lock().expect("values");
        let reference = request.reference();
        match request.action() {
            SecretAction::Resolve => values
                .get(reference)
                .cloned()
                .map(SecretReply::Value)
                .ok_or_else(|| format!("missing {reference}")),
            SecretAction::Store => {
                let secret = request.secret().ok_or_else(|| "no secret".to_string())?;
                values.insert(reference.to_string(), secret.to_string());
                Ok(SecretReply::Stored)
            }
            SecretAction::Remove => Ok(SecretReply::Removed(values.remove(reference).is_some())),
            SecretAction::Present => Ok(SecretReply::Present(values.contains_key(reference))),
        }
    }
}

fn legacy_provider() -> ProviderInfo {
    ProviderInfo {
        id: "openai".to_string(),
        kind: crate::provider::types::ProviderKind::OpenAi,
        display_name: "OpenAI".to_string(),
        api_base: "https://api.openai.com/v1".to_string(),
        auth: ProviderAuth {
            method: AuthMethod::ApiKey,
            credential_ref: "env:OPENAI_KEY".to_string(),
        },
        ..Default::default()
    }
}

#[test]
fn legacy_provider_records_migrate_to_a_default_account_without_copying_secrets() {
    let dir = TempDir::new("migrate");
    let provider = legacy_provider();
    let stored = load_or_migrate(&dir.0, std::slice::from_ref(&provider)).expect("migrate");
    assert_eq!(stored.accounts.len(), 1);
    let profile = &stored.accounts[0];
    assert_eq!(profile.id, "default");
    assert_eq!(profile.provider_id, "openai");
    assert_eq!(profile.auth_kind, AuthKind::ApiKey);
    assert_eq!(profile.credential_ref, "env:OPENAI_KEY");
    assert!(profile.selected);
    assert!(accounts_path(&dir.0).exists());
    let text = std::fs::read_to_string(accounts_path(&dir.0)).expect("accounts file");
    assert!(!text.contains("sk-secret-value"));
    let credentials = MemoryCredentials::default().with("env:OPENAI_KEY", "sk-secret-value");
    let view = account_view(profile).to_string();
    assert!(!view.contains("sk-secret-value"));
    assert_eq!(
        resolve_provider_secret(&dir.0, &provider, &credentials).expect("resolve"),
        Some("sk-secret-value".to_string())
    );
}

#[test]
fn multiple_accounts_select_independently_and_never_leak_values() {
    let dir = TempDir::new("accounts");
    let credentials = MemoryCredentials::default();
    seed_key_account(&dir.0, &credentials, "work", "Work", "sk-work");
    seed_key_account(&dir.0, &credentials, "personal", "Personal", "sk-personal");
    let provider = ProviderInfo {
        id: "openrouter".to_string(),
        kind: crate::provider::types::ProviderKind::OpenRouter,
        auth: ProviderAuth {
            method: AuthMethod::ApiKey,
            credential_ref: "keychain:hutch/openrouter/work".to_string(),
        },
        ..Default::default()
    };
    assert_eq!(
        resolve_provider_secret(&dir.0, &provider, &credentials).expect("selected"),
        Some("sk-personal".to_string())
    );
    let stored = select_account(&dir.0, "openrouter", "work").expect("select work");
    assert_eq!(
        stored
            .selected_for("openrouter")
            .expect("one")
            .map(|a| a.id.as_str()),
        Some("work")
    );
    assert_eq!(
        resolve_provider_secret(&dir.0, &provider, &credentials).expect("work selected"),
        Some("sk-work".to_string())
    );
    let text = std::fs::read_to_string(accounts_path(&dir.0)).expect("file");
    assert!(!text.contains("sk-work"));
    assert!(!text.contains("sk-personal"));
    let view = accounts_view(&stored, "openrouter").to_string();
    assert!(!view.contains("sk-work") && !view.contains("sk-personal"));
}

fn seed_key_account(
    app_data: &std::path::Path,
    credentials: &MemoryCredentials,
    id: &str,
    label: &str,
    secret: &str,
) {
    let reference = format!("keychain:hutch/openrouter/{id}");
    record_connected_account(
        app_data,
        "openrouter",
        Some(id),
        Some(label),
        AuthKind::ApiKey,
        &reference,
        None,
        None,
    )
    .expect("account");
    credentials
        .provider_key_store(&reference, secret)
        .expect("store key");
}

#[test]
fn removal_deletes_only_unshared_slots_and_keeps_metadata_on_keychain_error() {
    let dir = TempDir::new("remove");
    let credentials =
        MemoryCredentials::default().with("keychain:hutch/openrouter/work", "sk-work");
    record_connected_account(
        &dir.0,
        "openrouter",
        Some("work"),
        None,
        AuthKind::ApiKey,
        "keychain:hutch/openrouter/work",
        None,
        None,
    )
    .expect("work");
    record_connected_account(
        &dir.0,
        "openrouter",
        Some("shared"),
        None,
        AuthKind::ApiKey,
        "keychain:hutch/openrouter/work",
        None,
        None,
    )
    .expect("shared");
    let removed = remove_account(&dir.0, "openrouter", "shared", &credentials).expect("remove");
    assert!(!removed.credential_removed);
    assert!(removed.credential_shared);
    assert!(credentials.has("keychain:hutch/openrouter/work"));
    let removed = remove_account(&dir.0, "openrouter", "work", &credentials).expect("remove");
    assert!(removed.credential_removed);
    assert!(!credentials.has("keychain:hutch/openrouter/work"));
}

#[test]
fn expired_and_non_api_auth_profiles_fail_closed_without_fallback() {
    let dir = TempDir::new("auth-kinds");
    let provider = legacy_provider();
    let credentials = MemoryCredentials::default().with("env:OPENAI_KEY", "sk-legacy");
    upsert_profile(
        &dir.0,
        AccountProfile {
            id: "expired".to_string(),
            provider_id: "openai".to_string(),
            label: "Expired".to_string(),
            auth_kind: AuthKind::ApiKey,
            credential_ref: "env:OPENAI_KEY".to_string(),
            account_identifier: None,
            scopes: Vec::new(),
            expires_at: Some(1),
            created_at: 0,
            updated_at: 0,
            selected: true,
        },
    )
    .expect("expired profile");
    let error = resolve_provider_secret(&dir.0, &provider, &credentials)
        .expect_err("expired must not fall back to legacy");
    assert!(error.contains("expired"), "{error}");

    let dir_cli = TempDir::new("cli");
    let cli_provider = ProviderInfo {
        id: "codex".to_string(),
        kind: crate::provider::types::ProviderKind::Other,
        auth: ProviderAuth {
            method: AuthMethod::None,
            credential_ref: "env:CODEX_CLI".to_string(),
        },
        ..Default::default()
    };
    upsert_profile(
        &dir_cli.0,
        AccountProfile {
            id: "login".to_string(),
            provider_id: "codex".to_string(),
            label: "CLI".to_string(),
            auth_kind: AuthKind::CliSession,
            credential_ref: "keychain:hutch/codex/login".to_string(),
            account_identifier: None,
            scopes: Vec::new(),
            expires_at: None,
            created_at: 0,
            updated_at: 0,
            selected: true,
        },
    )
    .expect("cli profile");
    let error = resolve_provider_secret(&dir_cli.0, &cli_provider, &credentials)
        .expect_err("CLI auth is not API-key auth");
    assert!(error.contains("CLI"), "{error}");
}

#[test]
fn profile_validation_refuses_raw_secrets_and_bad_names() {
    let dir = TempDir::new("validation");
    let mut profile = AccountProfile {
        id: "work".to_string(),
        provider_id: "openrouter".to_string(),
        label: "Work".to_string(),
        auth_kind: AuthKind::ApiKey,
        credential_ref: "sk-raw-secret".to_string(),
        account_identifier: None,
        scopes: Vec::new(),
        expires_at: None,
        created_at: 0,
        updated_at: 0,
        selected: true,
    };
    assert!(profile.validate().is_err());
    profile.credential_ref = "keychain:hutch/openrouter/work".to_string();
    profile.id = "../escape".to_string();
    assert!(profile.validate().is_err());
    profile.id = "work".to_string();
    assert!(upsert_profile(&dir.0, profile).is_ok());
    let stored = load_accounts(&dir.0).expect("load");
    assert_eq!(stored.accounts.len(), 1);
    let parsed = StoredAccounts {
        contract_version: "0.0.1".to_string(),
        accounts: stored.accounts,
    };
    assert!(save_accounts(&dir.0, &parsed).is_err());
}
