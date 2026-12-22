use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use hutch_push_crypto::content::{collapse_topic, decode_payload, keyed_id, matches_keyed_id};
use hutch_push_crypto::web_push::{decrypt, generate_device_keypair};

use crate::json::{self, Json};
use crate::provider::BinaryHttpRequest;
use crate::push::{RelayRegisterError, hex};

use super::relay_support::{FakeRelay, link_active_account, paired_device, service, wait_for};
use super::support::{Dir, approval};

fn assert_register_request(relay: &FakeRelay) {
    let register = relay.sent.lock().expect("lock")[0].clone();
    assert_eq!(register.url, "http://relay.test/v1/register");
    assert!(
        register
            .headers
            .iter()
            .any(|(name, value)| { name == "Authorization" && value == "Bearer register-secret" })
    );
    let register_body = json::parse(register.body.as_deref().expect("body")).expect("json");
    assert_eq!(
        register_body.get("provider").and_then(Json::as_str),
        Some("fcm")
    );
    assert_eq!(
        register_body.get("device_token").and_then(Json::as_str),
        Some("device-token-1234")
    );
}

fn push_header<'a>(pushed: &'a BinaryHttpRequest, name: &str) -> Option<&'a str> {
    pushed
        .headers
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn assert_encrypted_push(
    pushed: &BinaryHttpRequest,
    endpoint: &str,
    secret: &[u8; 16],
    private: &[u8; 32],
    approval: &crate::policy::Approval,
) {
    assert_eq!(pushed.url, endpoint);
    assert_eq!(push_header(pushed, "Content-Encoding"), Some("aes128gcm"));
    assert_eq!(
        push_header(pushed, "Topic"),
        Some(collapse_topic(secret, &approval.id).as_str())
    );
    assert_eq!(pushed.body.len(), 86 + 512 + 16);
    let plaintext = decrypt(private, secret, &pushed.body).expect("decrypt");
    let payload = decode_payload(&plaintext).expect("payload");
    assert_eq!(payload.state, "needs_you");
    assert_eq!(payload.counts.pending, 1);
    let approval_ref = payload.ids.approval.as_deref().expect("approval ref");
    assert!(matches_keyed_id(
        secret,
        "approval",
        approval_ref,
        &approval.id
    ));
    assert_eq!(
        payload.ids.run.as_deref(),
        Some(keyed_id(secret, "run", &approval.run_id).as_str())
    );
    let text = String::from_utf8_lossy(&plaintext);
    for forbidden in [
        "SECRET-TARGET-VALUE",
        "SECRET-COMMAND-TEXT",
        "hutch-approval-1",
        "run-1",
    ] {
        assert!(!text.contains(forbidden), "plaintext leaked {forbidden}");
    }
}

#[test]
fn relay_push_is_content_free_encrypted_and_needs_no_fcm_credential() {
    let dir = Dir::new("relay-service");
    let relay = FakeRelay::new();
    let credential_calls = Arc::new(AtomicUsize::new(0));
    let (service, _store) = service(&dir, Arc::clone(&relay), Arc::clone(&credential_calls));
    let _accounts = link_active_account(&service, &dir);
    let device_id = paired_device(&service);
    let (private, public) = generate_device_keypair().expect("keypair");
    let secret = [7u8; 16];
    let subscription = service
        .register_relay_subscription(&device_id, &hex::encode(&public), &hex::encode(&secret))
        .expect("register subscription");
    assert!(!subscription.verified());
    assert!(
        !subscription
            .to_json()
            .to_string()
            .contains(&hex::encode(&secret))
    );
    assert_register_request(&relay);
    let approval = approval();
    service.notify_parked(&approval);
    wait_for(|| !relay.pushed().is_empty());
    assert_eq!(
        credential_calls.load(Ordering::SeqCst),
        0,
        "relay path resolved an FCM credential"
    );
    assert_encrypted_push(
        &relay.pushed()[0],
        &subscription.endpoint,
        &secret,
        &private,
        &approval,
    );
    let verified = service
        .verify_relay_subscription(&subscription.id)
        .expect("verify")
        .expect("found");
    assert!(verified.verified());
}

#[test]
fn gone_answer_prunes_subscription_and_unpaired_is_refused() {
    let dir = Dir::new("relay-gone");
    let relay = FakeRelay::new();
    let credential_calls = Arc::new(AtomicUsize::new(0));
    let (service, _store) = service(&dir, Arc::clone(&relay), Arc::clone(&credential_calls));
    let _accounts = link_active_account(&service, &dir);
    let device_id = paired_device(&service);
    let (_, public) = generate_device_keypair().expect("keypair");
    let secret = [8u8; 16];
    let subscription = service
        .register_relay_subscription(&device_id, &hex::encode(&public), &hex::encode(&secret))
        .expect("register subscription");
    relay.push_status.store(410, Ordering::SeqCst);
    service.notify_parked(&approval());
    wait_for(|| !relay.pushed().is_empty());
    wait_for(|| {
        service
            .relay_subscription(&device_id)
            .expect("lookup")
            .is_none()
    });
    assert!(subscription.id.starts_with("sub-"));
    let unpaired = service
        .register_device("android", "device-token-unpaired")
        .expect("register");
    let error = service
        .register_relay_subscription(&unpaired.id, &hex::encode(&public), &hex::encode(&secret))
        .expect_err("unpaired");
    assert!(matches!(error, RelayRegisterError::DeviceNotPaired(_)));
    let bad_key = service
        .register_relay_subscription(&device_id, "00", &hex::encode(&secret))
        .expect_err("bad key");
    assert!(matches!(bad_key, RelayRegisterError::InvalidPublicKey(_)));
    let bad_secret = service
        .register_relay_subscription(&device_id, &hex::encode(&public), "zz")
        .expect_err("bad secret");
    assert!(matches!(bad_secret, RelayRegisterError::InvalidSecret(_)));
}
