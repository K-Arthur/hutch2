mod vault_support;

use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::vault::{ExpiryUpdate, Principal, SecretKind, UpdateInput};
use vault_support::{KEY_A, audit_path, grants, input, open, scratch, store_path};

const SECRET_MARKER: &str = "sk-live-marker-9f3a7c";

#[test]
fn concurrent_creates_keep_every_record_and_a_valid_store() {
    let dir = scratch("concurrent");
    let vault = Arc::new(open(&dir));
    let handles: Vec<_> = (0..8)
        .map(|index| {
            let vault = Arc::clone(&vault);
            std::thread::spawn(move || {
                let id = format!("record-{index}");
                vault
                    .create(
                        &Principal::User,
                        input(&id, SecretKind::ApiKey, &format!("value-{index}")),
                    )
                    .expect("create");
            })
        })
        .collect();
    for handle in handles {
        handle.join().expect("thread");
    }
    let records = vault.list(&Principal::User).expect("list");
    assert_eq!(records.len(), 8);
    for index in 0..8 {
        let reference = format!("vault:user/record-{index}");
        assert_eq!(
            vault
                .resolve_value(&Principal::User, &reference, None, "test")
                .expect("resolve"),
            format!("value-{index}")
        );
    }
    let _ = vault.verify(&Principal::User).expect("verify");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn vault_files_are_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("modes");
    let vault = open(&dir);
    vault
        .create(&Principal::User, input("one", SecretKind::ApiKey, "value"))
        .expect("create");
    let folder = dir.join("vault");
    assert_eq!(
        std::fs::metadata(&folder)
            .expect("folder")
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    assert_eq!(
        std::fs::metadata(store_path(&dir))
            .expect("store")
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(
        std::fs::metadata(audit_path(&dir))
            .expect("audit")
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn key_file_inside_app_data_is_refused_and_external_key_file_is_private() {
    let dir = scratch("keyfile");
    let vault = open(&dir);
    let inside = dir.join("vault-master.json");
    let error = vault.init_key_file(&inside).expect_err("inside app-data");
    assert_eq!(error.code(), "vault_key_unavailable");
    assert!(!inside.exists());
    let keys_dir = scratch("keyfile-keys");
    let outside = keys_dir.join("master.json");
    let report = vault.init_key_file(&outside).expect("init key file");
    assert!(report.get("initialized_key_file").and_then(Json::as_bool) == Some(true));
    assert!(outside.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&outside)
            .expect("key")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&keys_dir);
}

#[test]
fn status_reports_key_and_store_state_without_revealing_material() {
    let dir = scratch("status");
    let vault = open(&dir);
    vault
        .create(
            &Principal::User,
            input("one", SecretKind::ApiKey, SECRET_MARKER),
        )
        .expect("create");
    let status = vault.status().expect("status");
    assert_eq!(
        status.get("initialized").and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(
        status.get("key_present").and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(status.get("record_count").and_then(Json::as_u64), Some(1));
    let text = status.to_string();
    assert!(!text.contains(SECRET_MARKER));
    assert!(!text.contains(KEY_A));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn update_input_helpers_are_stable() {
    let dir = scratch("grants");
    let vault = open(&dir);
    vault
        .create(
            &Principal::User,
            input("shared", SecretKind::ApiKey, "value"),
        )
        .expect("create");
    let updated = vault
        .update(
            &Principal::User,
            "shared",
            grants(vec![hutch_daemon::vault::Grant::Bot("alpha".to_string())]),
        )
        .expect("grants");
    assert_eq!(updated.get("revision").and_then(Json::as_u64), Some(1));
    let expiry = UpdateInput {
        label: Some("Renamed".to_string()),
        value: None,
        grants: None,
        expires_at: ExpiryUpdate::Set(4_000_000_000),
    };
    let updated = vault
        .update(&Principal::User, "shared", expiry)
        .expect("expiry");
    assert_eq!(
        updated.get("expires_at").and_then(Json::as_u64),
        Some(4_000_000_000)
    );
    let clear = UpdateInput {
        label: None,
        value: None,
        grants: None,
        expires_at: ExpiryUpdate::Clear,
    };
    let updated = vault
        .update(&Principal::User, "shared", clear)
        .expect("clear");
    assert!(matches!(updated.get("expires_at"), Some(Json::Null)));
    assert_eq!(updated.get("label").and_then(Json::as_str), Some("Renamed"));
    let _ = std::fs::remove_dir_all(&dir);
}
