use hutch_push_crypto::web_push::generate_device_keypair;

use crate::push::hex;

use super::super::relay_store::{RelayStoreError, RelaySubscriptionStore};
use super::super::relay_support::{SubscriptionDraft, build_subscription};
use super::support::Dir;

#[test]
fn store_expires_unseen_subscriptions_and_fails_closed_on_corruption() {
    let dir = Dir::new("relay-store");
    let (_, public) = generate_device_keypair().expect("keypair");
    let mut old = build_subscription(SubscriptionDraft {
        id: format!("sub-{}", "ab".repeat(16)),
        device_id: "dev-1".to_string(),
        provider: "fcm".to_string(),
        app: "com.hutch.pushproof".to_string(),
        environment: "prod".to_string(),
        endpoint: "http://relay.test/v1/push/v1.k1.token".to_string(),
        public_key: hex::encode(&public),
        secret: hex::encode(&[9u8; 16]),
    });
    old.created_at = "2020-01-01T00:00:00Z".to_string();
    old.last_seen = "2020-01-01T00:00:00Z".to_string();
    let path = dir.0.join("push/relay_subscriptions.json");
    let store = RelaySubscriptionStore::open(&dir.0);
    let stored = store.upsert(old.clone()).expect("upsert");
    assert_eq!(stored.id, old.id);
    let reopened = RelaySubscriptionStore::open(&dir.0);
    assert!(
        reopened.by_device("dev-1").expect("lookup").is_none(),
        "expired subscription survived"
    );
    let text = std::fs::read_to_string(&path).expect("store file");
    assert!(!text.contains("dev-1"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    assert_corrupt_fails_closed(&dir, &path);
}

fn assert_corrupt_fails_closed(dir: &Dir, path: &std::path::Path) {
    std::fs::write(path, "{broken").expect("corrupt");
    let broken = RelaySubscriptionStore::open(&dir.0);
    assert!(matches!(
        broken.by_device("dev-1"),
        Err(RelayStoreError::Unavailable(_))
    ));
    assert_eq!(std::fs::read_to_string(path).expect("kept"), "{broken");
}
