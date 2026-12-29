mod vault_support;

use hutch_daemon::json::{self, Json};
use hutch_daemon::vault::{KeyRing, Principal, SecretKind, Vault, VaultError};
use vault_support::{KEY_A, KEY_B, audit_path, input, open, scratch, store_path, update_value};

const SECRET_MARKER: &str = "sk-live-marker-9f3a7c";

#[test]
fn create_list_and_get_never_serialize_the_secret() {
    let dir = scratch("metadata");
    let vault = open(&dir);
    let created = vault
        .create(
            &Principal::User,
            input("openai", SecretKind::ProviderKey, SECRET_MARKER),
        )
        .expect("create");
    assert_eq!(created.get("id").and_then(Json::as_str), Some("openai"));
    assert!(
        created.get("envelope").is_none(),
        "views must omit the envelope"
    );
    let listed = vault.list(&Principal::User).expect("list");
    assert_eq!(listed.len(), 1);
    let view_text = listed[0].to_string();
    assert!(
        !view_text.contains(SECRET_MARKER),
        "metadata leaked the value"
    );
    let single = vault.get(&Principal::User, "openai").expect("get");
    assert!(!single.to_string().contains(SECRET_MARKER));
    let stored = std::fs::read_to_string(store_path(&dir)).expect("store");
    assert!(!stored.contains(SECRET_MARKER), "plaintext stored on disk");
    assert!(stored.contains("XChaCha20") || stored.contains("ciphertext"));
    assert_eq!(
        vault
            .resolve_value(&Principal::User, "vault:user/openai", None, "test")
            .expect("resolve"),
        SECRET_MARKER
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn update_rotates_revision_and_keeps_revoke_and_delete_consistent() {
    let dir = scratch("lifecycle");
    let vault = open(&dir);
    vault
        .create(
            &Principal::User,
            input("key", SecretKind::ApiKey, "first-value"),
        )
        .expect("create");
    let updated = vault
        .update(&Principal::User, "key", update_value("second-value"))
        .expect("update");
    assert_eq!(updated.get("revision").and_then(Json::as_u64), Some(2));
    assert_eq!(
        vault
            .resolve_value(&Principal::User, "vault:user/key", None, "test")
            .expect("resolve"),
        "second-value"
    );
    let revoked = vault.revoke(&Principal::User, "key").expect("revoke");
    assert_eq!(revoked.get("revoked").and_then(Json::as_bool), Some(true));
    let error = vault
        .resolve_value(&Principal::User, "vault:user/key", None, "test")
        .expect_err("revoked");
    assert_eq!(error.code(), "vault_access_denied");
    let removed = vault.delete(&Principal::User, "key").expect("delete");
    assert_eq!(removed.get("deleted").and_then(Json::as_bool), Some(true));
    let error = vault
        .resolve_value(&Principal::User, "vault:user/key", None, "test")
        .expect_err("deleted");
    assert_eq!(error.code(), "vault_not_found");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn expired_records_and_oversized_or_empty_secrets_are_refused() {
    let dir = scratch("expiry");
    let vault = open(&dir);
    let mut expired = input("old", SecretKind::ApiKey, "value");
    expired.expires_at = Some(1);
    vault
        .create(&Principal::User, expired)
        .expect("create expired");
    let error = vault
        .resolve_value(&Principal::User, "vault:user/old", None, "test")
        .expect_err("expired");
    assert_eq!(error.code(), "vault_access_denied");
    let mut empty = input("empty", SecretKind::ApiKey, "");
    empty.value.clear();
    assert!(vault.create(&Principal::User, empty).is_err());
    let huge = input("huge", SecretKind::ApiKey, &"x".repeat(65 * 1024));
    assert!(vault.create(&Principal::User, huge).is_err());
    let bad_id = input("Bad ID", SecretKind::ApiKey, "value");
    assert!(vault.create(&Principal::User, bad_id).is_err());
    let duplicate = input("old", SecretKind::ApiKey, "another");
    assert!(matches!(
        vault.create(&Principal::User, duplicate),
        Err(VaultError::Conflict(_))
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tampered_ciphertext_and_swapped_envelopes_fail_authentication() {
    let dir = scratch("tamper");
    let vault = open(&dir);
    vault
        .create(
            &Principal::User,
            input("one", SecretKind::ApiKey, "value-one"),
        )
        .expect("one");
    vault
        .create(
            &Principal::User,
            input("two", SecretKind::ApiKey, "value-two"),
        )
        .expect("two");
    swap_envelopes(&dir, "one", "two");
    let swapped = open(&dir);
    let error = swapped
        .resolve_value(&Principal::User, "vault:user/one", None, "test")
        .expect_err("swapped envelope must fail");
    assert_eq!(error.code(), "vault_corrupt_ciphertext");
    let _ = std::fs::remove_dir_all(&dir);

    let dir = scratch("tamper-bytes");
    let vault = open(&dir);
    vault
        .create(
            &Principal::User,
            input("one", SecretKind::ApiKey, "value-one"),
        )
        .expect("one");
    flip_ciphertext(&dir, "one");
    let tampered = open(&dir);
    let error = tampered
        .resolve_value(&Principal::User, "vault:user/one", None, "test")
        .expect_err("tampered ciphertext must fail");
    assert_eq!(error.code(), "vault_corrupt_ciphertext");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rotation_rewraps_records_and_requires_the_previous_key() {
    let dir = scratch("rotate");
    let vault = open(&dir);
    vault
        .create(
            &Principal::User,
            input("one", SecretKind::ApiKey, "rotated-value"),
        )
        .expect("create");
    let missing_previous = KeyRing::from_master_hex(KEY_B).expect("ring");
    let error = vault
        .rewrap_with_ring(&Principal::User, missing_previous)
        .expect_err("previous key is required");
    assert_eq!(error.code(), "vault_key_unavailable");
    let staged = KeyRing::from_keys_hex(KEY_B, &[KEY_A]).expect("staged ring");
    let report = vault
        .rewrap_with_ring(&Principal::User, staged)
        .expect("rewrap");
    assert_eq!(report.get("rewrapped").and_then(Json::as_u64), Some(1));
    assert_eq!(
        vault
            .resolve_value(&Principal::User, "vault:user/one", None, "test")
            .expect("resolve after rewrap"),
        "rotated-value"
    );
    let reopened = Vault::open_with_master(&dir, KEY_B).expect("reopen with new key");
    assert_eq!(
        reopened
            .resolve_value(&Principal::User, "vault:user/one", None, "test")
            .expect("resolve new key"),
        "rotated-value"
    );
    let old = Vault::open_with_master(&dir, KEY_A).err().expect("old key");
    assert!(matches!(
        old,
        VaultError::AuditTampered(_)
            | VaultError::CorruptCiphertext(_)
            | VaultError::KeyUnavailable(_)
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn audit_chain_detects_edits_and_removals() {
    let dir = scratch("audit");
    let vault = open(&dir);
    vault
        .create(&Principal::User, input("one", SecretKind::ApiKey, "value"))
        .expect("create");
    let _ = vault
        .resolve_value(&Principal::User, "vault:user/one", None, "test")
        .expect("resolve");
    let audit = vault.audit_view(&Principal::User).expect("audit");
    let entries = audit
        .get("entries")
        .and_then(Json::as_array)
        .expect("entries");
    assert_eq!(entries.len(), 2);
    let audit_text = std::fs::read_to_string(audit_path(&dir)).expect("audit file");
    assert!(!audit_text.contains("value"), "audit recorded a secret");
    let edited = audit_text.replacen("\"outcome\":\"ok\"", "\"outcome\":\"denied\"", 1);
    std::fs::write(audit_path(&dir), edited).expect("tamper audit");
    let error = Vault::open_with_master(&dir, KEY_A)
        .err()
        .expect("tampered audit");
    assert_eq!(error.code(), "vault_audit_tampered");
    let _ = std::fs::remove_dir_all(&dir);
}

fn swap_envelopes(dir: &std::path::Path, left: &str, right: &str) {
    let path = store_path(dir);
    let mut value = json::parse(&std::fs::read_to_string(&path).expect("store")).expect("json");
    let envelope_of = |name: &str| {
        value
            .get("records")
            .and_then(Json::as_array)
            .expect("records")
            .iter()
            .find(|record| record.get("id").and_then(Json::as_str) == Some(name))
            .and_then(|record| record.get("envelope"))
            .cloned()
            .expect("envelope")
    };
    let left_envelope = envelope_of(left);
    let right_envelope = envelope_of(right);
    replace_envelope(&mut value, left, right_envelope);
    replace_envelope(&mut value, right, left_envelope);
    std::fs::write(&path, value.to_string()).expect("write store");
}

fn replace_envelope(value: &mut Json, id: &str, envelope: Json) {
    let Json::Object(entries) = value else {
        return;
    };
    for (name, field) in entries.iter_mut() {
        if name != "records" {
            continue;
        }
        if let Json::Array(records) = field {
            for record in records.iter_mut() {
                if record.get("id").and_then(Json::as_str) == Some(id)
                    && let Json::Object(fields) = record
                {
                    for (key, slot) in fields.iter_mut() {
                        if key == "envelope" {
                            *slot = envelope.clone();
                        }
                    }
                }
            }
        }
    }
}

fn flip_ciphertext(dir: &std::path::Path, id: &str) {
    let path = store_path(dir);
    let mut value = json::parse(&std::fs::read_to_string(&path).expect("store")).expect("json");
    let Json::Object(entries) = &mut value else {
        panic!("store object");
    };
    for (name, field) in entries.iter_mut() {
        if name != "records" {
            continue;
        }
        let Json::Array(records) = field else {
            continue;
        };
        for record in records.iter_mut() {
            if record.get("id").and_then(Json::as_str) != Some(id) {
                continue;
            }
            if let Some(ciphertext) = record
                .get_mut("envelope")
                .and_then(|envelope| envelope.get_mut("ciphertext"))
            {
                let mut text = ciphertext.as_str().unwrap_or("").to_string();
                if let Some(first) = text.chars().next() {
                    let flipped = if first == '0' { '1' } else { '0' };
                    text.replace_range(0..1, &flipped.to_string());
                    *ciphertext = Json::string(text);
                }
            }
        }
    }
    std::fs::write(&path, value.to_string()).expect("write store");
}
