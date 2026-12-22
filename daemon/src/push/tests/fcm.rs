use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};

use crate::json;
use crate::provider::credentials::{CredentialStore, SecretAction, SecretReply, SecretRequest};
use crate::provider::{HttpRequest, HttpResponse, HttpTransport};

use super::super::fcm::{FcmClient, SendFailure, ServiceAccount};
use super::super::notice::ApprovalNotice;
use super::support::{approval, service_account_text};

struct FakeSigner;

impl super::super::signer::JwtSigner for FakeSigner {
    fn sign_rs256(&self, private_key_pem: &str, message: &[u8]) -> Result<Vec<u8>, String> {
        assert!(private_key_pem.contains("PRIVATE KEY"));
        Ok(message.to_vec())
    }
}

struct FakeCredentials;

impl CredentialStore for FakeCredentials {
    fn execute(&self, request: SecretRequest) -> Result<SecretReply, String> {
        assert_eq!(request.operation(), "fcm_credential.resolve");
        assert_eq!(request.action(), SecretAction::Resolve);
        assert_eq!(request.reference(), "env:TEST_FCM_KEY");
        Ok(SecretReply::Value(service_account_text(
            "-----BEGIN PRIVATE KEY-----\nfake\n-----END PRIVATE KEY-----",
        )))
    }
}

struct FakeTransport {
    requests: Mutex<Vec<HttpRequest>>,
    fcm_status: AtomicU16,
}

impl HttpTransport for FakeTransport {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        self.requests.lock().expect("lock").push(request.clone());
        if request.url == "https://oauth2.googleapis.com/token" {
            return Ok(HttpResponse {
                status: 200,
                body: r#"{"access_token":"access-token-value","expires_in":3600}"#.to_string(),
            });
        }
        Ok(HttpResponse {
            status: self.fcm_status.load(Ordering::SeqCst),
            body: r#"{"error":"SECRET-RESPONSE-BODY"}"#.to_string(),
        })
    }
}

fn client() -> (FcmClient, Arc<FakeTransport>) {
    let transport = Arc::new(FakeTransport {
        requests: Mutex::new(Vec::new()),
        fcm_status: AtomicU16::new(200),
    });
    let client = FcmClient::new(
        transport.clone(),
        Arc::new(FakeSigner),
        Arc::new(FakeCredentials),
        "env:TEST_FCM_KEY".to_string(),
    );
    (client, transport)
}

fn assert_error_is_clean(error: &str, marker: &str) {
    assert!(!error.contains(marker), "{error}");
}

#[test]
fn service_account_parsing_rejects_bad_fields_without_echoing_the_key() {
    let marker = "-----BEGIN PRIVATE KEY-----\nSECRET-KEY-MARKER\n-----END PRIVATE KEY-----";
    let account = ServiceAccount::parse(&service_account_text(marker)).expect("account");
    assert_eq!(account.project_id, "hutch-test");
    let bad_project = service_account_text(marker).replace("hutch-test", "../evil");
    let error = ServiceAccount::parse(&bad_project).expect_err("bad project");
    assert_error_is_clean(&error, "SECRET-KEY-MARKER");
    let bad_key = service_account_text("not a pem SECRET-KEY-MARKER");
    let error = ServiceAccount::parse(&bad_key).expect_err("bad key");
    assert_error_is_clean(&error, "SECRET-KEY-MARKER");
    let missing = json::parse(r#"{"project_id":"x"}"#).expect("json");
    let error = ServiceAccount::parse(&missing.to_string()).expect_err("missing");
    assert!(error.contains("client_email"), "{error}");
    let bad_uri = service_account_text(marker).replace(
        "https://oauth2.googleapis.com/token",
        "https://evil.example/token",
    );
    let error = ServiceAccount::parse(&bad_uri).expect_err("bad uri");
    assert!(error.contains("token_uri"), "{error}");
}

fn assert_assertion_and_headers(requests: &[HttpRequest]) {
    assert_eq!(requests.len(), 3, "one token request plus two sends");
    let body = requests[0].body.as_deref().expect("assertion body");
    assert!(body.contains("grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer"));
    let assertion = body.split("assertion=").nth(1).expect("assertion");
    assert_eq!(assertion.split('.').count(), 3);
    let send = &requests[1];
    assert_eq!(
        send.url,
        "https://fcm.googleapis.com/v1/projects/hutch-test/messages:send"
    );
    assert!(
        send.headers
            .iter()
            .any(|(name, value)| name == "Authorization" && value == "Bearer access-token-value")
    );
    assert!(
        send.headers
            .iter()
            .all(|(_, value)| !value.contains("device-token-1234"))
    );
}

#[test]
fn fcm_caches_the_access_token_and_never_puts_secrets_in_errors() {
    let (client, transport) = client();
    let account = client.account().expect("account");
    let notice = ApprovalNotice::new(&approval(), "test-bot");
    client
        .send(&account, "device-token-1234", &notice)
        .expect("first send");
    client
        .send(&account, "device-token-1234", &notice)
        .expect("second send");
    let requests = transport.requests.lock().expect("lock");
    assert_assertion_and_headers(&requests);
}

#[test]
fn fcm_maps_404_to_unregistered_and_hides_response_bodies() {
    let (client, transport) = client();
    let account = client.account().expect("account");
    let notice = ApprovalNotice::new(&approval(), "test-bot");
    transport.fcm_status.store(404, Ordering::SeqCst);
    let error = client
        .send(&account, "device-token-1234", &notice)
        .expect_err("404");
    assert!(matches!(error, SendFailure::Unregistered));
    transport.fcm_status.store(500, Ordering::SeqCst);
    let error = client
        .send(&account, "device-token-1234", &notice)
        .expect_err("500");
    let message = match error {
        SendFailure::Other(message) => message,
        SendFailure::Unregistered => panic!("500 was mapped to unregistered"),
    };
    assert!(message.contains("HTTP 500"), "{message}");
    assert_error_is_clean(&message, "SECRET-RESPONSE-BODY");
    assert_error_is_clean(&message, "device-token-1234");
    assert_error_is_clean(&message, "access-token-value");
}
