use crate::json::Json;
use crate::provider::credentials::{CredentialStore, SecretAction, SecretReply, SecretRequest};

use super::capabilities::{MediaCapability, MediaCategory};
use super::catalog::all;
use super::selection;
use super::{find, resolve_alias, view};

struct MemoryCredentials {
    present: bool,
}

impl CredentialStore for MemoryCredentials {
    fn execute(&self, request: SecretRequest) -> Result<SecretReply, String> {
        match request.action() {
            SecretAction::Resolve => {
                if self.present {
                    Ok(SecretReply::Value("test-value".to_string()))
                } else {
                    Err("not found".to_string())
                }
            }
            SecretAction::Present => Ok(SecretReply::Present(self.present)),
            SecretAction::Store => Ok(SecretReply::Stored),
            SecretAction::Remove => Ok(SecretReply::Removed(self.present)),
        }
    }
}

fn temp_app(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "hutch-media-providers-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp app");
    dir
}

#[test]
fn every_named_provider_is_registered_once_with_honest_capabilities() {
    let required = [
        "openai-media",
        "google-media",
        "xai-media",
        "minimax-media",
        "fal",
        "comfyui",
        "runway",
        "pixverse",
        "deepgram",
        "elevenlabs",
    ];
    for id in required {
        let provider = find(id).unwrap_or_else(|| panic!("missing provider {id}"));
        assert!(!provider.display_name.is_empty());
        assert!(provider.requires_key() || id == "comfyui");
        assert!(
            !provider.capabilities.is_empty()
                || !provider.conditional.is_empty()
                || !provider.unverified.is_empty(),
            "{id} declares no capability information"
        );
        for capability in provider.capabilities {
            assert!(
                !provider.conditional.contains(capability),
                "{id} lists {} as both wired and conditional",
                capability.as_str()
            );
            assert!(
                !provider.unverified.contains(capability),
                "{id} lists {} as both wired and unverified",
                capability.as_str()
            );
        }
    }
    assert_eq!(all().len(), required.len());
    let mut ids: Vec<&str> = all().iter().map(|entry| entry.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), all().len());
    assert_eq!(resolve_alias("comfy"), Some("comfyui"));
    assert_eq!(resolve_alias("FAL.AI"), Some("fal"));
    assert!(find("unknown").is_none());
}

#[test]
fn providers_do_not_claim_operations_they_do_not_support() {
    let deepgram = find("deepgram").expect("deepgram");
    assert_eq!(
        deepgram.state(MediaCapability::VideoTextToVideo).as_str(),
        "unsupported"
    );
    assert_eq!(
        deepgram.state(MediaCapability::Transcription).as_str(),
        "supported"
    );
    let eleven = find("elevenlabs").expect("elevenlabs");
    assert_eq!(
        eleven.state(MediaCapability::MusicGeneration).as_str(),
        "supported"
    );
    assert_eq!(
        eleven.state(MediaCapability::ImageGeneration).as_str(),
        "unsupported"
    );
    let pixverse = find("pixverse").expect("pixverse");
    assert!(pixverse.selectable(MediaCapability::VideoImageToVideo));
    assert_eq!(
        pixverse.state(MediaCapability::VideoExtension).as_str(),
        "unverified"
    );
    assert!(!pixverse.selectable(MediaCapability::SpeechSynthesis));
    let fal = find("fal").expect("fal");
    assert_eq!(
        fal.state(MediaCapability::ImageGeneration).as_str(),
        "conditional"
    );
    assert_eq!(
        fal.state(MediaCapability::MusicGeneration).as_str(),
        "unverified"
    );
}

#[test]
fn selection_rejects_unsupported_roles_and_round_trips_valid_choices() {
    let app = temp_app("selection");
    let initial = selection::load_selection(&app).expect("initial");
    assert_eq!(initial.get("image"), Some(&Json::Null));
    let err = selection::save_selection(
        &app,
        &Json::object(vec![("image", Json::string("deepgram"))]),
    )
    .expect_err("deepgram has no image role");
    assert!(err.contains("does not support"), "{err}");
    let err = selection::save_selection(
        &app,
        &Json::object(vec![("music", Json::string("pixverse"))]),
    )
    .expect_err("pixverse has no music role");
    assert!(err.contains("does not support"), "{err}");
    let saved = selection::save_selection(
        &app,
        &Json::object(vec![
            ("image", Json::string("openai")),
            ("video", Json::string("pixverse")),
            ("speech", Json::string("elevenlabs")),
            ("transcription", Json::string("minimax-media")),
        ]),
    );
    assert!(saved.is_err(), "minimax transcription is unverified");
    let saved = selection::save_selection(
        &app,
        &Json::object(vec![
            ("image", Json::string("openai-media")),
            ("video", Json::string("pixverse")),
            ("speech", Json::string("elevenlabs")),
            ("transcription", Json::string("deepgram")),
            ("music", Json::string("minimax-media")),
        ]),
    )
    .expect("valid selection");
    assert_eq!(saved.get("video").and_then(Json::as_str), Some("pixverse"));
    assert_eq!(
        selection::selected(&app, "image").expect("selected"),
        Some("openai-media".to_string())
    );
    let _ = std::fs::remove_dir_all(&app);
}

#[test]
fn unverified_account_is_never_reported_as_connected() {
    let app = temp_app("view");
    let credentials = MemoryCredentials { present: true };
    crate::provider::auth::upsert_profile(
        &app,
        crate::provider::auth::AccountProfile {
            id: "default".to_string(),
            provider_id: "openai-media".to_string(),
            label: "OpenAI work".to_string(),
            auth_kind: crate::provider::auth::AuthKind::ApiKey,
            credential_ref: "keychain:hutch/openai-media".to_string(),
            account_identifier: None,
            scopes: Vec::new(),
            expires_at: None,
            created_at: 0,
            updated_at: 0,
            selected: true,
        },
    )
    .expect("profile");
    let query = view::MediaQuery::parse(Some("image"), Some("image_generation"), Some("openai"))
        .expect("query");
    let list = view::list(&app, &query, &credentials).expect("list");
    let providers = list
        .get("providers")
        .and_then(Json::as_array)
        .expect("providers");
    assert_eq!(providers.len(), 1);
    let entry = &providers[0];
    assert_eq!(
        entry.get("connection_state").and_then(Json::as_str),
        Some("unverified")
    );
    assert_eq!(entry.get("connected").and_then(Json::as_bool), Some(false));
    let account = entry.get("selected_account").expect("selected account");
    assert_eq!(
        account.get("key_present").and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(account.get("verified").and_then(Json::as_bool), Some(false));
    assert!(
        account
            .get("credential_ref")
            .and_then(Json::as_str)
            .is_some_and(|value| value.starts_with("keychain:"))
    );
    assert!(
        !entry.to_string().contains("test-value"),
        "secret material must never appear in the read model"
    );
    let categories: Vec<MediaCategory> = MediaCategory::ALL.to_vec();
    assert_eq!(categories.len(), 4);
    let _ = std::fs::remove_dir_all(&app);
}

#[test]
fn recording_verification_switches_connection_state() {
    let app = temp_app("verify");
    let credentials = MemoryCredentials { present: true };
    crate::provider::auth::upsert_profile(
        &app,
        crate::provider::auth::AccountProfile {
            id: "default".to_string(),
            provider_id: "openai-media".to_string(),
            label: "OpenAI work".to_string(),
            auth_kind: crate::provider::auth::AuthKind::ApiKey,
            credential_ref: "keychain:hutch/openai-media".to_string(),
            account_identifier: None,
            scopes: Vec::new(),
            expires_at: None,
            created_at: 0,
            updated_at: 0,
            selected: true,
        },
    )
    .expect("profile");
    selection::record_verified(
        &app,
        "openai-media",
        "default",
        "read_check",
        Json::object(vec![("models", Json::from(1))]),
    )
    .expect("verify");
    let detail = view::detail(&app, "openai-media", &credentials).expect("detail");
    assert_eq!(
        detail.get("connection_state").and_then(Json::as_str),
        Some("connected")
    );
    selection::clear_verified(&app, "openai-media", "default").expect("clear");
    let detail = view::detail(&app, "openai-media", &credentials).expect("detail");
    assert_eq!(
        detail.get("connection_state").and_then(Json::as_str),
        Some("unverified")
    );
    let _ = std::fs::remove_dir_all(&app);
}
