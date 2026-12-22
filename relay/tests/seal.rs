use hutch_relay::seal::{RoutingClaims, SealKey, Sealer};

fn claims(provider: &str) -> RoutingClaims {
    RoutingClaims {
        provider: provider.to_string(),
        app: "com.hutch.pushproof".to_string(),
        environment: "prod".to_string(),
        subscription_id: "sub-1".to_string(),
        device_token: "device-token-1234".to_string(),
        issued_at: 1_767_225_600,
    }
}

fn key(id: &str, byte: u8) -> SealKey {
    SealKey {
        id: id.to_string(),
        key: [byte; 32],
    }
}

#[test]
fn seals_opens_and_rotates_keys_without_changing_old_bytes() {
    let first = Sealer::new(vec![key("k1", 1)], "k1").expect("sealer");
    let old_endpoint = first.seal(&claims("fcm")).expect("seal");
    assert!(old_endpoint.starts_with("v1.k1."));
    assert_eq!(first.open(&old_endpoint).expect("open"), claims("fcm"));

    let rotated = Sealer::new(vec![key("k1", 1), key("k2", 2)], "k2").expect("rotated");
    assert_eq!(
        rotated.open(&old_endpoint).expect("old still opens"),
        claims("fcm")
    );
    let new_endpoint = rotated.seal(&claims("apns")).expect("new seal");
    assert!(new_endpoint.starts_with("v1.k2."));
    assert_eq!(
        rotated.open(&new_endpoint).expect("new open"),
        claims("apns")
    );

    let retired = Sealer::new(vec![key("k2", 2)], "k2").expect("retired");
    assert!(retired.open(&old_endpoint).is_err());
}

#[test]
fn rejects_tampering_unknown_keys_and_duplicate_ids() {
    let sealer = Sealer::new(vec![key("k1", 1)], "k1").expect("sealer");
    let token = sealer.seal(&claims("fcm")).expect("seal");
    let mut tampered = token.clone().into_bytes();
    let last = tampered.len() - 1;
    tampered[last] = if tampered[last] == b'A' { b'B' } else { b'A' };
    assert!(
        sealer
            .open(std::str::from_utf8(&tampered).expect("utf8"))
            .is_err()
    );
    assert!(sealer.open("v1.k9.AAAA").is_err());
    assert!(sealer.open("v2.k1.AAAA").is_err());
    assert!(sealer.open("bad").is_err());
    assert!(Sealer::new(vec![key("k1", 1), key("k1", 2)], "k1").is_err());
    assert!(Sealer::new(vec![key("k1", 1)], "k2").is_err());
}

#[test]
fn validates_claims_and_key_material() {
    let sealer = Sealer::new(vec![key("k1", 1)], "k1").expect("sealer");
    let mut bad = claims("fcm");
    bad.provider = "sms".to_string();
    assert!(sealer.seal(&bad).is_err());
    let mut bad_token = claims("apns");
    bad_token.device_token = "has space".to_string();
    assert!(sealer.seal(&bad_token).is_err());
    let mut slash = claims("apns");
    slash.device_token = "a/b".to_string();
    assert!(sealer.seal(&slash).is_err());
    assert!(SealKey::parse("bad.id", &"A".repeat(43)).is_err());
    assert!(SealKey::parse("k1", "short").is_err());
}
