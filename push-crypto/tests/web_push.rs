use hutch_push_crypto::content::{
    ContentFreePayload, FIXED_BODY_SIZES, collapse_topic, decode_payload, encode_payload, keyed_id,
    matches_keyed_id, pad_to_fixed_size, unpad_fixed_size,
};
use hutch_push_crypto::web_push::{HEADER_LEN, decrypt, encrypt, encrypt_with};

const UA_PRIVATE: [u8; 32] = [0x10; 32];
const AS_PRIVATE: [u8; 32] = [0x20; 32];
const SALT: [u8; 16] = [0x30; 16];
const AUTH: [u8; 16] = [0x40; 16];
const UA_PUBLIC: &str = "04e8c6606dc8ddddae0eba2341debe10455a32aefcfd5da9226f310d38ea49ae5152fbf6971e1541d1c656ef6694e36e4114415caecb91b8548b1445a625774e9f";
const AS_PUBLIC: &str = "040e539e011304a06ad552227a677a388cee251cfe15486e5ae02230a79d590ee0de772ab811a51fd5f1e3553be997dca08b58c65d259f943869544e03a9e95b62";
const EXPECTED_RECORD: &str = "303030303030303030303030303030300000100041040e539e011304a06ad552227a677a388cee251cfe15486e5ae02230a79d590ee0de772ab811a51fd5f1e3553be997dca08b58c65d259f943869544e03a9e95b62f7dcf2aca5dbf7d4ca73846ed17b5a7ccd43399cb0de03d7d7fa5f182ea5e84131ff7e04149967d71e066b83cd3ccbeae3ed704011edcb99d51a68104339520f8a94e8c034bad32d90aa798da5734d4bc1b8083011912d3e979091790efb997858bec9f7ece45c107fc9339e1fdec0ff5548719bc4b71a8a96e35b88f1d9d1341909479fc123cfe38c3960602706779fce6e21004aacf6ee27a793fc6d99846c01fdb9bb44e95c4ba6623a37bcc6dc6cb016ccc14154f24771d173f7efb28fd5ae98278812c9dbcba46224fa260674e0a1744173a9803936c6d8751c73864fb26dc2bc2ba4fd7d5d00ec91bb0a50f83468d30a22b90da622fb76863f4197b1917bb543799f67ae912a5e2a81b0d8e4e817909ff8f69582770ef7e58b662883a1e656558b88be94a1e63c318eb873bff5e69631d40b5726d59744553bc245123079cdbfe76741f2d79b951c5aaf4780c7e3641968f69e9d1cbc864bba60945dc274dc001c8948354db8bf6e1b47620ac5d3eb2fc2b89d06430c6d92a0b1f20e2a90e3e8af3e2bfcef410695ba5fd5444ea31d8e72cea5c13ca6711a521ca41058dbf7f01fc1a5897d7aad43b5e6eeafc0dd9b32f332a35385ab3d5e2347bbb23d9753bacf4a0fac2c9a23d5c7e36ae223b490c684c2c7c2cf6606ba8bfadfcf00a39ed090a8d425e68f39ab6a419db3030284368293d6eee32595eac0d2091a5ae64f68b51d57ad23e4d979f262bfb745";

fn hex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).expect("hex"), 16).expect("hex"))
        .collect()
}

#[test]
fn matches_independent_rfc8291_vector_and_round_trips() {
    let ua_public = hex(UA_PUBLIC);
    let plaintext = pad_to_fixed_size(b"{\"hello\":\"watermelon\"}").expect("pad");
    let record = encrypt_with(&ua_public, &AUTH, &plaintext, SALT, &AS_PRIVATE).expect("encrypt");
    assert_eq!(record.len(), HEADER_LEN + plaintext.len() + 16);
    assert_eq!(&record[..16], &SALT);
    assert_eq!(&record[21..21 + 65], &hex(AS_PUBLIC));
    assert_eq!(hex(EXPECTED_RECORD), record);
    let opened = decrypt(&UA_PRIVATE, &AUTH, &record).expect("decrypt");
    assert_eq!(opened, plaintext);
}

#[test]
fn rejects_tampering_wrong_keys_and_malformed_records() {
    let ua_public = hex(UA_PUBLIC);
    let plaintext = pad_to_fixed_size(b"payload").expect("pad");
    let record = encrypt_with(&ua_public, &AUTH, &plaintext, SALT, &AS_PRIVATE).expect("encrypt");
    let mut tampered = record.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;
    assert!(decrypt(&UA_PRIVATE, &AUTH, &tampered).is_err());
    let mut wrong = [0u8; 16];
    wrong[0] = 1;
    assert!(decrypt(&UA_PRIVATE, &wrong, &record).is_err());
    let mut other_key = [0x11u8; 32];
    other_key[0] = 0x11;
    assert!(decrypt(&other_key, &AUTH, &record).is_err());
    assert!(decrypt(&UA_PRIVATE, &AUTH, &record[..HEADER_LEN]).is_err());
    let mut bad_rs = record.clone();
    bad_rs[18] = 0;
    assert!(decrypt(&UA_PRIVATE, &AUTH, &bad_rs).is_err());
    let mut compressed = ua_public.clone();
    compressed.remove(0);
    assert!(encrypt(&compressed, &AUTH, &plaintext).is_err());
}

#[test]
fn random_encryption_round_trips_and_uses_fresh_ephemeral_keys() {
    let ua_public = hex(UA_PUBLIC);
    let plaintext = pad_to_fixed_size(b"{\"v\":1}").expect("pad");
    let first = encrypt(&ua_public, &AUTH, &plaintext).expect("encrypt");
    let second = encrypt(&ua_public, &AUTH, &plaintext).expect("encrypt");
    assert_ne!(first, second);
    assert_eq!(
        decrypt(&UA_PRIVATE, &AUTH, &first).expect("decrypt"),
        plaintext
    );
    assert_eq!(
        decrypt(&UA_PRIVATE, &AUTH, &second).expect("decrypt"),
        plaintext
    );
}

#[test]
fn content_free_payload_carries_only_counts_times_and_keyed_ids() {
    let secret = [7u8; 16];
    let payload = ContentFreePayload::approval(
        &secret,
        "hutch-approval-SECRET-RAW",
        "run-SECRET-RAW",
        "2026-12-22T00:00:00Z",
        Some("2026-12-22T00:30:00Z"),
    );
    let padded = encode_payload(&payload).expect("encode");
    assert!(FIXED_BODY_SIZES.contains(&padded.len()));
    let text = String::from_utf8_lossy(&unpad_fixed_size(&padded).expect("unpad")).to_string();
    assert!(!text.contains("SECRET-RAW"));
    assert!(!text.contains("hutch-approval"));
    assert!(text.contains("\"counts\""));
    assert!(text.contains("\"times\""));
    assert!(text.contains("\"ids\""));
    let decoded = decode_payload(&padded).expect("decode");
    assert_eq!(decoded, payload);
    let reference = decoded.ids.approval.as_deref().expect("approval ref");
    assert!(matches_keyed_id(
        &secret,
        "approval",
        reference,
        "hutch-approval-SECRET-RAW"
    ));
    assert_ne!(
        keyed_id(&secret, "approval", "a"),
        keyed_id(&secret, "run", "a")
    );
    let topic = collapse_topic(&secret, "hutch-approval-SECRET-RAW");
    assert_eq!(topic.len(), 22);
    assert!(!topic.contains("SECRET"));
    assert_ne!(
        topic,
        collapse_topic(&[8u8; 16], "hutch-approval-SECRET-RAW")
    );
}

#[test]
fn padding_and_payload_validation_reject_edges() {
    assert_eq!(pad_to_fixed_size(&[0u8; 511]).expect("pad").len(), 512);
    assert!(pad_to_fixed_size(&[0u8; 2048]).is_err());
    assert!(unpad_fixed_size(&[0u8; 512]).is_err());
    let mut bad = vec![0u8; 512];
    bad[0] = b'a';
    assert!(unpad_fixed_size(&bad).is_err());
    let mut short = vec![0u8; 100];
    short[0] = b'a';
    short[1] = 0x02;
    assert!(unpad_fixed_size(&short).is_err());
    let payload = ContentFreePayload::approval(&[1u8; 16], "a", "b", "t", None);
    let mut bad_version = payload.clone();
    bad_version.v = 2;
    assert!(bad_version.validate().is_err());
    let mut bad_state = payload.clone();
    bad_state.state = "content".to_string();
    assert!(bad_state.validate().is_err());
    let mut bad_ref = payload;
    bad_ref.ids.approval = Some("raw-id".to_string());
    assert!(bad_ref.validate().is_err());
    assert!(decode_payload(b"{\"v\":1,\"state\":\"needs_you\"}").is_err());
}
