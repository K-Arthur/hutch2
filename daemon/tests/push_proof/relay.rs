use std::time::{Duration, Instant};

use hutch_daemon::json::{self, Json};
use hutch_push_crypto::content::{collapse_topic, decode_payload, keyed_id, matches_keyed_id};
use hutch_push_crypto::web_push::{decrypt, generate_device_keypair};

use crate::harness::{APPROVAL_SCRIPT, Harness};

const DEVICE_TOKEN: &str = "relay-device-token-0001";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn register_subscription(
    harness: &Harness,
    device_id: &str,
    public: &str,
    secret: &str,
) -> (u16, Json) {
    let body = Json::object(vec![
        ("device_id", Json::string(device_id)),
        ("device_public_key", Json::string(public)),
        ("auth_secret", Json::string(secret)),
    ])
    .to_string();
    harness.post("/v1/push/relay/subscriptions", None, &body)
}

fn wait_until(mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if predicate() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(predicate(), "condition did not become true");
}

fn assert_content_free(plaintext: &[u8], secret: &[u8; 16], approval_id: &str, run_id: &str) {
    let payload = decode_payload(plaintext).expect("payload");
    assert_eq!(payload.state, "needs_you");
    assert_eq!(payload.counts.pending, 1);
    let approval_ref = payload.ids.approval.as_deref().expect("approval ref");
    assert!(matches_keyed_id(
        secret,
        "approval",
        approval_ref,
        approval_id
    ));
    assert_eq!(
        payload.ids.run.as_deref(),
        Some(keyed_id(secret, "run", run_id).as_str())
    );
    let text = String::from_utf8_lossy(plaintext);
    for forbidden in [
        approval_id,
        run_id,
        "SECRET-PROMPT",
        "rm -f disposable.txt",
        "test",
        "delete",
    ] {
        assert!(
            !text.contains(forbidden),
            "plaintext leaked {forbidden}: {text}"
        );
    }
}

fn assert_registered(harness: &Harness, subscription: &Json, secret: &[u8; 16]) -> String {
    let subscription_id = subscription
        .get("subscription_id")
        .and_then(Json::as_str)
        .expect("subscription id")
        .to_string();
    assert_eq!(
        subscription.get("verified").and_then(Json::as_bool),
        Some(false)
    );
    let response_text = subscription.to_string();
    assert!(
        !response_text.contains(&hex(secret)),
        "auth secret leaked in response"
    );
    assert!(!response_text.contains(DEVICE_TOKEN));
    let path = harness.app_data().join("push/relay_subscriptions.json");
    let store = std::fs::read_to_string(&path).expect("store file");
    assert!(store.contains(&hex(secret)));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    let register_requests = harness.transport.relay_register_requests();
    assert_eq!(register_requests.len(), 1);
    assert!(register_requests[0].headers.iter().any(|(name, value)| {
        name == "Authorization" && value == "Bearer relay-register-token"
    }));
    subscription_id
}

fn assert_relay_push(
    harness: &Harness,
    secret: &[u8; 16],
    private: &[u8; 32],
    approval_id: &str,
    run_id: &str,
) {
    wait_until(|| !harness.transport.relay_pushes().is_empty());
    assert_eq!(
        harness.transport.fcm_count(),
        0,
        "relay path sent a direct FCM push"
    );
    let push = &harness.transport.relay_pushes()[0];
    let header = |name: &str| {
        push.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    assert_eq!(header("Content-Encoding"), Some("aes128gcm"));
    assert_eq!(
        header("Topic"),
        Some(collapse_topic(secret, approval_id).as_str())
    );
    assert_eq!(push.body.len(), 86 + 512 + 16);
    let plaintext = decrypt(private, secret, &push.body).expect("decrypt");
    assert_content_free(&plaintext, secret, approval_id, run_id);
}

fn assert_pruned(harness: &Harness, subscription_id: &str) {
    wait_until(|| harness.transport.relay_pushes().len() >= 2);
    wait_until(|| {
        let text =
            std::fs::read_to_string(harness.app_data().join("push/relay_subscriptions.json"))
                .unwrap_or_default();
        let Ok(value) = json::parse(&text) else {
            return false;
        };
        value
            .get("subscriptions")
            .and_then(Json::as_array)
            .is_some_and(|items| items.is_empty())
    });
    let (status, missing) = harness.post(
        &format!("/v1/push/relay/subscriptions/{subscription_id}/verified"),
        None,
        "",
    );
    assert_eq!(status, 404, "{missing}");
}

#[test]
fn paired_phone_registers_encrypted_push_and_gone_answer_prunes() {
    let harness = Harness::new_with_relay("push-relay", APPROVAL_SCRIPT);
    harness.register(DEVICE_TOKEN);
    let phone = harness.pair_phone(DEVICE_TOKEN);
    let (private, public) = generate_device_keypair().expect("keypair");
    let secret = [7u8; 16];
    let (status, subscription) =
        register_subscription(&harness, &phone.device_id, &hex(&public), &hex(&secret));
    assert_eq!(status, 201, "{subscription}");
    let subscription_id = assert_registered(&harness, &subscription, &secret);

    let (status, proof) = harness.post(
        "/v1/push/test",
        Some("relay-proof-key-0001"),
        r#"{"summary":"Relay proof SECRET-PROMPT"}"#,
    );
    assert_eq!(status, 201, "{proof}");
    let approval_id = proof.get("id").and_then(Json::as_str).expect("approval id");
    let run_id = proof.get("run_id").and_then(Json::as_str).expect("run id");
    assert_relay_push(&harness, &secret, &private, approval_id, run_id);

    let (status, verified) = harness.post(
        &format!("/v1/push/relay/subscriptions/{subscription_id}/verified"),
        None,
        "",
    );
    assert_eq!(status, 200, "{verified}");
    assert_eq!(verified.get("verified").and_then(Json::as_bool), Some(true));

    harness.transport.set_relay_push_status(410);
    let (status, second) = harness.post(
        "/v1/push/test",
        Some("relay-proof-key-0002"),
        r#"{"summary":"Relay proof two"}"#,
    );
    assert_eq!(status, 201, "{second}");
    assert_pruned(&harness, &subscription_id);
}

#[test]
fn unpaired_device_cannot_register_a_relay_subscription() {
    let harness = Harness::new_with_relay("push-relay-unpaired", APPROVAL_SCRIPT);
    let device = harness.register("relay-unpaired-token-0001");
    let device_id = device.get("id").and_then(Json::as_str).expect("device id");
    let (_, public) = generate_device_keypair().expect("keypair");
    let (status, refused) =
        register_subscription(&harness, device_id, &hex(&public), &hex(&[9u8; 16]));
    assert_eq!(status, 403, "{refused}");
    assert_eq!(
        refused.get("code").and_then(Json::as_str),
        Some("device_not_paired")
    );
    assert!(harness.transport.relay_register_requests().is_empty());
}
