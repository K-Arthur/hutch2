const TEST_VAULT_KEY: &str = "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";

use super::*;

#[test]
fn allowlist_is_the_named_inventory_only() {
    assert_eq!(
        allowlist_operations(),
        vec![
            "provider_key.resolve",
            "provider_key.store",
            "provider_key.remove",
            "provider_key.present",
            "plan_key.resolve",
            "plan_key.store",
            "plan_key.remove",
            "chatgpt_tokens.resolve",
            "chatgpt_tokens.store",
            "chatgpt_tokens.remove",
            "fcm_credential.resolve",
            "channel_credential.resolve",
            "channel_credential.remove",
            "platform_tokens.resolve",
            "platform_tokens.store",
            "platform_tokens.remove",
            "platform_tokens.present",
            "videogen_key.resolve",
            "videogen_key.store",
            "videogen_key.remove",
            "videogen_key.present",
            "mcp_credential.resolve",
            "mcp_credential.store",
            "mcp_credential.remove",
            "mcp_credential.present",
            "publisher_key.resolve",
            "publisher_key.store",
            "publisher_key.present",
            "mail_credential.resolve",
            "mail_credential.store",
            "mail_credential.remove",
            "mail_credential.present",
        ]
    );
}

#[test]
fn the_publisher_key_has_one_keychain_slot_and_no_env_form() {
    let service = crate::setup::catalog::keychain_service();
    let slot = format!("keychain:{service}/publisher");
    assert!(SecretRequest::new("publisher_key.resolve", &slot, None).is_ok());
    assert!(SecretRequest::new("publisher_key.store", &slot, Some("00")).is_ok());
    for refused in [
        "env:HUTCH_PUBLISHER".to_string(),
        format!("keychain:{service}/publisher/x"),
        format!("keychain:{service}/openrouter"),
    ] {
        assert!(
            SecretRequest::new("publisher_key.resolve", &refused, None).is_err(),
            "{refused}"
        );
    }
    assert!(
        SecretRequest::new("provider_key.resolve", &slot, None).is_err(),
        "publisher is reserved"
    );
}

#[test]
fn unknown_operations_and_bad_references_are_refused() {
    let error = SecretRequest::new("keychain.export", "keychain:hutch/openrouter", None)
        .expect_err("not listed");
    assert!(error.contains("not on the allowlist"), "{error}");
    assert!(SecretRequest::new("provider_key.resolve", "keychain:other/openrouter", None).is_err());
    assert!(SecretRequest::new("provider_key.resolve", "keychain:hutch/chatgpt", None).is_err());
    assert!(
        SecretRequest::new("provider_key.resolve", "keychain:hutch/videogen/xai", None).is_err()
    );
    assert!(SecretRequest::new("plan_key.store", "keychain:hutch/openrouter", Some("x")).is_err());
    assert!(
        SecretRequest::new(
            "channel_credential.resolve",
            "keychain:hutch/email/password",
            None
        )
        .is_ok()
    );
    assert!(
        SecretRequest::new("videogen_key.resolve", "keychain:hutch/videogen/xai", None).is_ok()
    );
    assert!(SecretRequest::new("videogen_key.resolve", "env:XAI_API_KEY", None).is_ok());
    assert!(
        SecretRequest::new(
            "videogen_key.resolve",
            "keychain:hutch/videogen/unknown",
            None
        )
        .is_err()
    );
}

#[test]
fn keychain_present_reads_env_without_touching_the_keychain() {
    assert!(keychain_present("env:HOME"));
    assert!(!keychain_present("env:HUTCH_MISSING_SETUP_CREDENTIAL"));
}

#[test]
fn file_store_round_trips_through_the_allowlisted_seam() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "hutch-system-credentials-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("scratch");
    let credentials =
        SystemCredentials::file_store_with_master(&dir, TEST_VAULT_KEY).expect("vault");
    let reference = format!("keychain:{}/file-test", allowlist_service());
    assert!(
        !credentials
            .provider_key_present(&reference)
            .expect("present")
    );
    credentials
        .provider_key_store(&reference, "file-secret")
        .expect("store");
    assert!(
        credentials
            .provider_key_present(&reference)
            .expect("present")
    );
    assert_eq!(
        credentials
            .provider_key_resolve(&reference)
            .expect("resolve"),
        "file-secret"
    );
    assert!(credentials.provider_key_remove(&reference).expect("remove"));
    assert!(
        !credentials
            .provider_key_present(&reference)
            .expect("present")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn file_store_present_surfaces_corruption_instead_of_absent() {
    let nanosecond_dir = std::env::temp_dir().join(format!(
        "hutch-system-credentials-corrupt-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(nanosecond_dir.join("vault")).expect("dir");
    std::fs::write(
        nanosecond_dir.join("vault/store.json"),
        "not-json secret-value",
    )
    .expect("write");
    let credentials = SystemCredentials::file_store(&nanosecond_dir);
    let reference = format!("keychain:{}/file-present", allowlist_service());
    let error = credentials
        .provider_key_present(&reference)
        .expect_err("corrupt file must not look absent");
    assert!(!error.contains("secret-value"), "{error}");
    let _ = std::fs::remove_dir_all(&nanosecond_dir);
}

fn allowlist_service() -> String {
    "hutch".to_string()
}

#[test]
fn vault_references_resolve_through_the_allowlisted_seam_and_stay_encrypted() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "hutch-vault-credentials-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("scratch");
    let credentials =
        SystemCredentials::file_store_with_master(&dir, TEST_VAULT_KEY).expect("vault");
    credentials
        .provider_key_store("vault:user/openai", "vault-secret-marker")
        .expect("store vault ref");
    assert_eq!(
        credentials
            .provider_key_resolve("vault:user/openai")
            .expect("resolve"),
        "vault-secret-marker"
    );
    assert!(
        credentials
            .provider_key_present("vault:user/openai")
            .expect("present")
    );
    let stored = std::fs::read_to_string(dir.join("vault/store.json")).expect("store");
    assert!(!stored.contains("vault-secret-marker"));
    let error = credentials
        .mcp_credential_resolve("vault:user/openai")
        .expect_err("kind mismatch");
    assert!(error.contains("vault_access_denied"), "{error}");
    assert!(
        credentials
            .provider_key_remove("vault:user/openai")
            .expect("remove")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn malformed_vault_references_are_refused_by_the_allowlist() {
    for bad in [
        "vault:",
        "vault:user/",
        "vault:user/UPPER",
        "vault:bot/x",
        "vault:other/x",
    ] {
        let error = SecretRequest::new("provider_key.resolve", bad, None)
            .expect_err("malformed vault reference");
        assert!(error.contains("vault"), "{bad}: {error}");
    }
    let request = SecretRequest::new("provider_key.resolve", "vault:bot/alpha/openai", None)
        .expect("bot-owned vault reference");
    assert_eq!(request.reference(), "vault:bot/alpha/openai");
}

#[test]
fn account_scoped_plan_and_oauth_slots_are_allowed_for_their_family() {
    for (operation, reference) in [
        ("plan_key.resolve", "keychain:hutch/opencode-go/account-a"),
        ("plan_key.store", "keychain:hutch/commandcode/account-b"),
        ("chatgpt_tokens.resolve", "keychain:hutch/chatgpt/account-c"),
    ] {
        let secret = (operation == "plan_key.store").then_some("secret");
        SecretRequest::new(operation, reference, secret).expect("account slot is allowed");
    }
    assert!(
        SecretRequest::new("plan_key.resolve", "keychain:hutch/opencode-go/../x", None).is_err()
    );
    assert!(
        SecretRequest::new(
            "chatgpt_tokens.resolve",
            "keychain:hutch/openai/account",
            None
        )
        .is_err()
    );
}
