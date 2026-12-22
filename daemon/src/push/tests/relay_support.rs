use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::provider::credentials::{CredentialStore, SecretReply, SecretRequest};
use crate::provider::{BinaryHttpRequest, HttpRequest, HttpResponse, HttpTransport};
use crate::push::{PushService, RelaySettings, hex, signer::JwtSigner};
use crate::store::Store;

use super::support::Dir;

pub(super) struct FakeSigner;

impl JwtSigner for FakeSigner {
    fn sign_rs256(&self, _pem: &str, message: &[u8]) -> Result<Vec<u8>, String> {
        Ok(message.to_vec())
    }
}

pub(super) struct NoFcmCredentials {
    pub(super) calls: Arc<AtomicUsize>,
}

impl CredentialStore for NoFcmCredentials {
    fn execute(&self, _request: SecretRequest) -> Result<SecretReply, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Err("no FCM credential on the relay path".to_string())
    }
}

pub(super) struct FakeRelay {
    pub(super) sent: Mutex<Vec<HttpRequest>>,
    pub(super) pushed: Mutex<Vec<BinaryHttpRequest>>,
    pub(super) push_status: AtomicU16,
}

impl FakeRelay {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self {
            sent: Mutex::new(Vec::new()),
            pushed: Mutex::new(Vec::new()),
            push_status: AtomicU16::new(201),
        })
    }

    pub(super) fn pushed(&self) -> Vec<BinaryHttpRequest> {
        self.pushed.lock().expect("lock").clone()
    }
}

impl HttpTransport for FakeRelay {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        self.sent.lock().expect("lock").push(request.clone());
        if request.url == "http://relay.test/v1/register" {
            return Ok(HttpResponse {
                status: 201,
                body: r#"{"endpoint":"http://relay.test/v1/push/v1.k1.sealed","key_id":"k1","issued_at":1767225600}"#.to_string(),
            });
        }
        Err("unexpected relay request".to_string())
    }

    fn send_bytes(&self, request: &BinaryHttpRequest) -> Result<HttpResponse, String> {
        self.pushed.lock().expect("lock").push(request.clone());
        Ok(HttpResponse {
            status: self.push_status.load(Ordering::SeqCst),
            body: String::new(),
        })
    }
}

pub(super) fn wait_for(predicate: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        if predicate() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(predicate(), "condition did not become true");
}

pub(super) fn service(
    dir: &Dir,
    relay: Arc<FakeRelay>,
    credential_calls: Arc<AtomicUsize>,
) -> (PushService, Arc<Store>) {
    let store =
        Arc::new(Store::open(dir.0.join("transcript").join("events.jsonl")).expect("store"));
    let service = PushService::with_relay_settings(
        &dir.0,
        Arc::clone(&store),
        relay,
        Arc::new(NoFcmCredentials {
            calls: credential_calls,
        }),
        "env:TEST_FCM".to_string(),
        Arc::new(FakeSigner),
        Some(RelaySettings {
            base_url: "http://relay.test".to_string(),
            registration_token: Some("register-secret".to_string()),
            app: "com.hutch.pushproof".to_string(),
            environment: "prod".to_string(),
        }),
    );
    (service, store)
}

pub(super) fn paired_device(service: &PushService) -> String {
    let view = service
        .register_device("android", "device-token-1234")
        .expect("register");
    let paired = service
        .pair_device(
            "android",
            "device-token-1234",
            &hex::encode(&[3u8; 32]),
            "Test Phone",
        )
        .expect("pair");
    assert_eq!(view.id, paired.id);
    paired.id
}
