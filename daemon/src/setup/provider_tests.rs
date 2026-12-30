use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::provider::credentials::{CredentialStore, SecretAction, SecretReply, SecretRequest};
use crate::provider::http::{HttpRequest, HttpResponse, HttpTransport};
use crate::store::Store;
use crate::supervisor::paths;

use super::super::{catalog, state};
use super::*;

struct FakeCredentials {
    values: Mutex<BTreeMap<String, String>>,
    removed: Mutex<Vec<String>>,
}

impl FakeCredentials {
    fn new() -> Self {
        Self {
            values: Mutex::new(BTreeMap::new()),
            removed: Mutex::new(Vec::new()),
        }
    }
}

impl CredentialStore for FakeCredentials {
    fn execute(&self, request: SecretRequest) -> Result<SecretReply, String> {
        match request.action() {
            SecretAction::Resolve => self
                .values
                .lock()
                .expect("values")
                .get(request.reference())
                .cloned()
                .map(SecretReply::Value)
                .ok_or_else(|| format!("credential {} is not in memory", request.reference())),
            SecretAction::Store => {
                let secret = request
                    .secret()
                    .ok_or_else(|| "store request has no secret".to_string())?;
                self.values
                    .lock()
                    .expect("values")
                    .insert(request.reference().to_string(), secret.to_string());
                Ok(SecretReply::Stored)
            }
            SecretAction::Remove => {
                self.removed
                    .lock()
                    .expect("removed")
                    .push(request.reference().to_string());
                Ok(SecretReply::Removed(
                    self.values
                        .lock()
                        .expect("values")
                        .remove(request.reference())
                        .is_some(),
                ))
            }
            SecretAction::Present => Ok(SecretReply::Present(
                self.values
                    .lock()
                    .expect("values")
                    .contains_key(request.reference()),
            )),
        }
    }
}

struct FakeHttp {
    models_status: u16,
    models_body: String,
}

impl HttpTransport for FakeHttp {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        if request.url.contains("/endpoints") {
            return Ok(HttpResponse {
                status: 404,
                body: "{}".to_string(),
            });
        }
        if request.url.ends_with("/models") {
            return Ok(HttpResponse {
                status: self.models_status,
                body: self.models_body.clone(),
            });
        }
        if request.url.ends_with("/chat/completions") {
            return Ok(HttpResponse {
                status: 200,
                body: r#"{"id":"gen-1","model":"deepseek/test","provider":"Test","choices":[{"message":{"role":"assistant","content":"OK"}}],"usage":{"prompt_tokens":12,"completion_tokens":1}}"#
                    .to_string(),
            });
        }
        Ok(HttpResponse {
            status: 404,
            body: "{}".to_string(),
        })
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        // The clock alone is not unique across parallel tests.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "hutch-setup-provider-{name}-{}-{nanos}-{sequence}",
            std::process::id()
        ));
        std::fs::create_dir_all(path.join("transcript")).expect("temp dir");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn models_body() -> String {
    r#"{"data":[{"id":"deepseek/test","name":"DeepSeek Test","context_length":128000,"top_provider":{"max_completion_tokens":8192},"pricing":{"prompt":"0.0000001","completion":"0.0000002"},"supported_parameters":["tools"],"architecture":{"input_modalities":["text"]}}]}"#
        .to_string()
}

#[test]
fn hosted_connect_stores_only_the_reference_and_never_leaks_the_key() {
    let dir = TempDir::new("hosted-ok");
    let store = Arc::new(Store::open(paths::transcript_path(&dir.0)).expect("open store"));
    let credentials = Arc::new(FakeCredentials::new());
    let transport = Arc::new(FakeHttp {
        models_status: 200,
        models_body: models_body(),
    });
    let profile = catalog::hosted("openrouter").expect("profile");
    let key = "sk-setup-secret-123";
    let outcome = connect_hosted(
        &dir.0,
        store,
        profile,
        key,
        Some("deepseek/test"),
        transport,
        Arc::clone(&credentials) as Arc<dyn CredentialStore>,
    )
    .expect("connected");
    assert!(outcome.test_run.is_some());
    assert!(!outcome.to_json().to_string().contains(key));
    assert_eq!(
        credentials
            .provider_key_resolve("keychain:hutch/openrouter")
            .expect("stored"),
        key
    );
    let provider_text =
        std::fs::read_to_string(dir.0.join("providers/openrouter.json")).expect("provider");
    assert!(!provider_text.contains(key));
    assert!(provider_text.contains("keychain:hutch/openrouter"));
    let router_text = std::fs::read_to_string(dir.0.join("router.json")).expect("router");
    assert!(!router_text.contains(key));
    let marker_text =
        std::fs::read_to_string(dir.0.join("desktop/onboarding.json")).expect("marker");
    assert!(!marker_text.contains(key));
    assert!(marker_text.contains("test_run_id"));
    let transcript = std::fs::read_to_string(paths::transcript_path(&dir.0)).unwrap_or_default();
    assert!(!transcript.contains(key));
}

#[test]
fn a_bad_key_surfaces_the_provider_rejection_and_removes_the_stored_key() {
    let dir = TempDir::new("hosted-bad");
    let store = Arc::new(Store::open(paths::transcript_path(&dir.0)).expect("open store"));
    let credentials = Arc::new(FakeCredentials::new());
    let key = "sk-setup-secret-456";
    let transport = Arc::new(FakeHttp {
        models_status: 401,
        models_body: format!(r#"{{"error":{{"message":"invalid api key {key}"}}}}"#),
    });
    let profile = catalog::hosted("openrouter").expect("profile");
    let error = connect_hosted(
        &dir.0,
        store,
        profile,
        key,
        Some("deepseek/test"),
        transport,
        Arc::clone(&credentials) as Arc<dyn CredentialStore>,
    )
    .err()
    .expect("rejected");
    assert_eq!(error.code, "provider_rejected");
    assert!(error.message.contains("HTTP 401"));
    assert!(error.message.contains("invalid api key"));
    assert!(!error.message.contains(key));
    assert!(error.message.contains("[redacted]"));
    assert!(
        credentials
            .provider_key_resolve("keychain:hutch/openrouter")
            .is_err()
    );
    assert!(
        credentials
            .removed
            .lock()
            .expect("removed")
            .contains(&"keychain:hutch/openrouter".to_string())
    );
    assert!(!dir.0.join("providers/openrouter.json").exists());
    assert!(state::load_marker(&dir.0).get("test_run_id").is_none());
}

#[test]
fn a_failed_reconnect_restores_the_previous_key() {
    let dir = TempDir::new("hosted-restore");
    let store = Arc::new(Store::open(paths::transcript_path(&dir.0)).expect("open store"));
    let credentials = Arc::new(FakeCredentials::new());
    credentials
        .provider_key_store("keychain:hutch/openrouter", "sk-previous")
        .expect("previous");
    let key = "sk-bad-replacement";
    let transport = Arc::new(FakeHttp {
        models_status: 401,
        models_body: format!(r#"{{"error":{{"message":"invalid api key {key}"}}}}"#),
    });
    let profile = catalog::hosted("openrouter").expect("profile");
    let error = connect_hosted(
        &dir.0,
        store,
        profile,
        key,
        Some("deepseek/test"),
        transport,
        Arc::clone(&credentials) as Arc<dyn CredentialStore>,
    )
    .err()
    .expect("rejected");
    assert_eq!(error.code, "provider_rejected");
    assert_eq!(
        credentials
            .provider_key_resolve("keychain:hutch/openrouter")
            .expect("restored"),
        "sk-previous"
    );
    assert!(credentials.removed.lock().expect("removed").is_empty());
}

#[test]
fn hosted_slots_name_the_provider_without_a_bot_segment() {
    let profile = catalog::hosted("openrouter").expect("profile");
    assert_eq!(
        catalog::credential_ref(&profile),
        "keychain:hutch/openrouter"
    );
}

#[test]
fn key_validation_rejects_empty_whitespace_and_control_characters() {
    assert!(validate_key("  ").is_err());
    assert!(validate_key("sk-test\nsecond").is_err());
    assert!(validate_key("sk-test key").is_err());
    assert_eq!(validate_key(" sk-test ").expect("key"), "sk-test");
}

#[test]
fn provider_failure_redacts_the_key_and_keeps_the_provider_message() {
    let error = provider_failure(
        "provider returned HTTP 401: invalid api key sk-secret".to_string(),
        "sk-secret",
    );
    assert_eq!(error.code, "provider_rejected");
    assert!(error.message.contains("invalid api key"));
    assert!(!error.message.contains("sk-secret"));
    assert!(error.message.contains("[redacted]"));
}

#[test]
fn local_failure_names_the_not_running_state() {
    let profile = catalog::local("ollama").expect("profile");
    let error = local_failure(
        &profile,
        "http://127.0.0.1:11434/v1",
        "cannot connect to 127.0.0.1:11434: Connection refused".to_string(),
    );
    assert_eq!(error.code, "local_not_running");
    assert!(error.message.contains("No Ollama server answered"));
}

#[test]
fn account_scoped_connect_stores_the_slot_and_records_metadata_only() {
    let dir = TempDir::new("hosted-account");
    let store = Arc::new(Store::open(paths::transcript_path(&dir.0)).expect("open store"));
    let credentials = Arc::new(FakeCredentials::new());
    let transport = Arc::new(FakeHttp {
        models_status: 200,
        models_body: models_body(),
    });
    let profile = catalog::hosted("openrouter").expect("profile");
    let key = "sk-account-secret-789";
    let outcome = connect_hosted_account(
        &dir.0,
        store,
        profile,
        key,
        Some("deepseek/test"),
        transport,
        Arc::clone(&credentials) as Arc<dyn CredentialStore>,
        Some("work"),
        Some("Work account"),
    )
    .expect("connected");
    assert_eq!(
        outcome.key_ref.as_deref(),
        Some("keychain:hutch/openrouter/work")
    );
    assert_eq!(
        credentials
            .provider_key_resolve("keychain:hutch/openrouter/work")
            .expect("stored"),
        key
    );
    let accounts = std::fs::read_to_string(crate::provider::auth::accounts_path(&dir.0))
        .expect("accounts metadata");
    assert!(!accounts.contains(key));
    assert!(accounts.contains("Work account"));
    assert!(accounts.contains("\"selected\":true"));
    assert_eq!(
        crate::provider::auth::select_account(&dir.0, "openrouter", "work")
            .expect("select")
            .selected_for("openrouter")
            .expect("selected")
            .map(|profile| profile.id.as_str()),
        Some("work")
    );
}
