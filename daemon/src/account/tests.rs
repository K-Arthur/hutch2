use std::path::PathBuf;

use crate::json::Json;

use super::store::{AccountStore, Link};
use super::sync;
use super::sync_filter;
use super::{Entitlement, MAX_CACHED_AGE_SECONDS};

fn temp_dir(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "hutch-account-test-{name}-{}-{}",
        std::process::id(),
        crate::time::unix_millis()
    ));
    std::fs::create_dir_all(&path).expect("temp dir");
    path
}

fn active_entitlement() -> Entitlement {
    Entitlement {
        active: true,
        relay_enabled: true,
        sync_enabled: true,
        plan: Some("relay_monthly".to_string()),
        plan_name: "Relay + Sync monthly".to_string(),
        price_label: "$9 a month".to_string(),
        status: "active".to_string(),
        trial_ends_at: None,
        student_verified_until: None,
        current_period_end: Some(9_999_999_999),
        stopped_at: None,
        stop_reason: None,
        founder: false,
        supporter: false,
        household: super::model::Household {
            desktops_used: 1,
            desktops_limit: 3,
            phones_used: 0,
            phones_limit: 5,
            devices: Vec::new(),
        },
    }
}

#[test]
fn planted_provider_and_channel_secrets_never_enter_the_sync_bundle() {
    let marker = "PLANTED-PROVIDER-SECRET-4F2A";
    let ref_marker = "PLANTED-REF-SECRET-9C1D";
    let provider = format!(
        r#"{{"provider":{{"id":"openrouter","auth":{{"method":"api_key","credential_ref":"keychain:hutch/openrouter"}}}},"api_key":"sk-{marker}"}}"#
    );
    let leaky = format!(
        r#"{{"provider":{{"id":"leaky","auth":{{"method":"api_key","credential_ref":"{ref_marker}"}}}}}}"#
    );
    let channels = format!(
        r#"{{"version":1,"telegram":{{"enabled":false,"credential_ref":"keychain:hutch/telegram/bot-token","secret":"{marker}"}}}}"#
    );
    let provider_filtered = String::from_utf8(sync_filter::sanitize_file(
        "providers/openrouter.json",
        provider.as_bytes(),
    ))
    .expect("utf8");
    assert!(!provider_filtered.contains(marker), "{provider_filtered}");
    assert!(provider_filtered.contains("keychain:hutch/openrouter"));
    let leaky_filtered = String::from_utf8(sync_filter::sanitize_file(
        "providers/leaky.json",
        leaky.as_bytes(),
    ))
    .expect("utf8");
    assert!(!leaky_filtered.contains(ref_marker), "{leaky_filtered}");
    let channels_filtered = String::from_utf8(sync_filter::sanitize_file(
        "channels/config.json",
        channels.as_bytes(),
    ))
    .expect("utf8");
    assert!(!channels_filtered.contains(marker));
    assert!(channels_filtered.contains("keychain:hutch/telegram/bot-token"));

    // And through the real bundle collection: decode every synced file entry.
    let root = temp_dir("bundle-secret");
    std::fs::create_dir_all(root.join("providers")).expect("providers");
    std::fs::create_dir_all(root.join("channels")).expect("channels");
    std::fs::write(root.join("providers/openrouter.json"), provider).expect("provider file");
    std::fs::write(root.join("channels/config.json"), channels).expect("channels file");
    let bundle = sync::collect_bundle(&root).expect("bundle");
    let files = bundle.get("files").and_then(Json::as_array).expect("files");
    for entry in files {
        let hex = entry
            .get("content_hex")
            .and_then(Json::as_str)
            .expect("hex");
        let bytes = super::crypto::decode_hex(hex).expect("decode");
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains(marker), "bundle leaked marker in {text}");
        assert!(
            !text.contains(ref_marker),
            "bundle leaked ref marker in {text}"
        );
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn cached_entitlement_age_updates_on_refresh_and_detects_stale() {
    let root = temp_dir("freshness");
    let store = AccountStore::open(&root);
    let link = Link {
        base_url: "http://127.0.0.1:1".to_string(),
        account_id: "acct-test".to_string(),
        account_token: "token".to_string(),
        device_id: "desktop-test".to_string(),
        sync_key: "00".repeat(32),
        updated_at: 1,
    };
    store
        .save_link(link, active_entitlement())
        .expect("save link");
    let (_, checked_at) = store.cached_with_age().expect("cached").expect("some");
    assert_eq!(checked_at, 1);
    store
        .save_entitlement(active_entitlement())
        .expect("save entitlement");
    let (_, checked_at) = store.cached_with_age().expect("cached").expect("some");
    assert!(crate::account::now_unix().saturating_sub(checked_at) <= MAX_CACHED_AGE_SECONDS);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn computer_screenshots_never_enter_the_sync_bundle() {
    let marker = "COMPUTER-SCREENSHOT-MARKER-7A2F";
    let root = temp_dir("sync-screenshot");
    let shots = root.join("computer/screenshots");
    std::fs::create_dir_all(&shots).expect("screenshots dir");
    std::fs::write(shots.join("shot-1-1.png"), marker).expect("screenshot");
    let bundle = sync::collect_bundle(&root).expect("bundle");
    let files = bundle.get("files").and_then(Json::as_array).expect("files");
    assert!(
        files.iter().all(|entry| !entry
            .get("path")
            .and_then(Json::as_str)
            .unwrap_or("")
            .starts_with("computer/")),
        "a computer screenshot entered the sync bundle"
    );
    assert!(!bundle.to_string().contains(marker));
    let _ = std::fs::remove_dir_all(root);
}
