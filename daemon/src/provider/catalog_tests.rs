use std::path::PathBuf;

use crate::json::Json;
use crate::provider::types::*;
use crate::provider::{auth, store_config};
use crate::time::now_rfc3339;

use super::*;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "hutch-catalog-{name}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("temp dir");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn test_model(fetched_at: &str, modalities: &[&str], params: &[&str]) -> ModelMetadata {
    ModelMetadata {
        id: "gpt-test".to_string(),
        display_name: "GPT Test".to_string(),
        metadata_source: "live".to_string(),
        fetched_at: Some(fetched_at.to_string()),
        context_length: 128_000,
        max_output_tokens: 8_000,
        tier: Tier::Balanced,
        pricing: Pricing {
            currency: "USD".to_string(),
            source: "provider_models_api".to_string(),
            fetched_at: fetched_at.to_string(),
            prompt_per_token: 0.000001,
            completion_per_token: 0.000002,
            cache_read_per_token: None,
            cache_write_per_token: None,
            endpoint: None,
            model_level: true,
        },
        supported_parameters: params.iter().map(|v| (*v).to_string()).collect(),
        modalities: modalities.iter().map(|v| (*v).to_string()).collect(),
        caching: Caching {
            supported: false,
            modes: Vec::new(),
            min_tokens: None,
            cache_read_priced: false,
        },
        tool_formats: if params.contains(&"tools") {
            vec!["openai_functions".to_string()]
        } else {
            vec!["none".to_string()]
        },
        execution_modes: crate::provider::capability::default_execution_modes(),
        ..Default::default()
    }
}

fn record(fetched_at: &str, model: ModelMetadata) -> ProviderRecord {
    ProviderRecord {
        contract_version: CONTRACT_VERSION.to_string(),
        provider: ProviderInfo {
            id: "openai".to_string(),
            kind: ProviderKind::OpenAi,
            display_name: "OpenAI".to_string(),
            api_base: "https://api.openai.com/v1".to_string(),
            auth: ProviderAuth {
                method: AuthMethod::ApiKey,
                credential_ref: "env:OPENAI_TEST_SECRET".to_string(),
            },
            ..Default::default()
        },
        fetched_at: fetched_at.to_string(),
        models: vec![model],
        routing: default_routing(),
        fallbacks: Vec::new(),
        variants: default_variants(ProviderKind::OpenAi),
        zdr: default_zdr(ProviderKind::OpenAi),
        bot_keys: Vec::new(),
    }
}

#[test]
fn freshness_never_calls_stale_or_pinned_metadata_live() {
    let now = 1_700_000_000_000i64;
    let ttl = 60_000;
    assert_eq!(
        freshness_for("live", Some("2023-11-14T22:13:20Z"), now, ttl),
        CatalogFreshness::Live
    );
    assert_eq!(
        freshness_for("live", Some("2023-11-14T21:00:00Z"), now, ttl),
        CatalogFreshness::Stale
    );
    assert_eq!(
        freshness_for("live", None, now, ttl),
        CatalogFreshness::Unverified
    );
    assert_eq!(
        freshness_for("pinned", Some("2023-11-14T22:13:20Z"), now, ttl),
        CatalogFreshness::Pinned
    );
    assert!(!CatalogFreshness::Stale.is_live_verified());
    assert!(CatalogFreshness::Live.is_live_verified());
}

#[test]
fn catalog_lists_definitions_without_secrets_and_filters_by_capability() {
    let dir = TempDir::new("list");
    let now = now_rfc3339();
    let model = test_model(&now, &["text", "image"], &["tools", "vision"]);
    let record = record(&now, model);
    store_config::write_provider_record(&dir.0, &record).expect("write record");

    let query = CatalogQuery::parse(None, None).expect("query");
    let catalog = list(&dir.0, &query).expect("catalog");
    let counts = catalog.get("counts").expect("counts");
    assert_eq!(counts.get("hosted").and_then(Json::as_u64), Some(50));
    assert_eq!(counts.get("local").and_then(Json::as_u64), Some(6));
    assert_eq!(counts.get("subscriptions").and_then(Json::as_u64), Some(4));
    let text = catalog.to_string();
    assert!(!text.contains("sk-"));
    assert!(text.contains("env:OPENAI_TEST_SECRET"));
    let providers = catalog
        .get("providers")
        .and_then(Json::as_array)
        .expect("providers");
    assert_eq!(providers.len(), 60);
    let openai = providers
        .iter()
        .find(|item| item.get("id").and_then(Json::as_str) == Some("openai"))
        .expect("openai");
    assert_eq!(
        openai.get("status").and_then(Json::as_str),
        Some("configured")
    );
    assert_eq!(
        openai.get("protocol").and_then(Json::as_str),
        Some("openai_chat_completions")
    );

    let image = CatalogQuery::parse(None, Some("image_input")).expect("filter");
    let filtered = list(&dir.0, &image).expect("filtered");
    let ids: Vec<&str> = filtered
        .get("providers")
        .and_then(Json::as_array)
        .expect("providers")
        .iter()
        .filter_map(|item| item.get("id").and_then(Json::as_str))
        .collect();
    assert_eq!(ids, vec!["openai"]);
    assert!(CatalogQuery::parse(None, Some("teleportation")).is_err());
}

#[test]
fn provider_detail_reports_live_models_and_migrated_account_metadata() {
    let dir = TempDir::new("detail");
    let now = now_rfc3339();
    let model = test_model(&now, &["text", "image"], &["tools", "vision"]);
    store_config::write_provider_record(&dir.0, &record(&now, model)).expect("write record");
    let detail = detail(&dir.0, "openai").expect("detail");
    let models = detail
        .get("models")
        .and_then(Json::as_array)
        .expect("models");
    assert_eq!(
        models[0].get("metadata_freshness").and_then(Json::as_str),
        Some("live")
    );
    assert_eq!(
        models[0].get("live_verified").and_then(Json::as_bool),
        Some(true)
    );
    let accounts = detail
        .get("accounts")
        .and_then(Json::as_array)
        .expect("accounts");
    assert_eq!(accounts.len(), 1);
    assert_eq!(
        accounts[0].get("credential_ref").and_then(Json::as_str),
        Some("env:OPENAI_TEST_SECRET")
    );
    assert!(auth::accounts_path(&dir.0).exists());
}

#[test]
fn stale_records_are_marked_stale_not_verified_live() {
    let dir = TempDir::new("stale");
    let old = "2026-12-01T00:00:00Z";
    let model = test_model(old, &["text"], &["tools"]);
    store_config::write_provider_record(&dir.0, &record(old, model)).expect("write");
    let view = detail(&dir.0, "openai").expect("detail");
    let model = &view.get("models").and_then(Json::as_array).expect("models")[0];
    assert_eq!(
        model.get("metadata_freshness").and_then(Json::as_str),
        Some("stale")
    );
    assert_eq!(
        model.get("live_verified").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(view.get("region"), Some(&Json::Null));
    assert!(detail(&dir.0, "mystery").is_err());
}

#[test]
fn capability_matrix_for_rejects_runtime_not_supported_by_provider() {
    let info = ProviderInfo {
        id: "openai".to_string(),
        kind: ProviderKind::OpenAi,
        ..Default::default()
    };
    let model = test_model("2026-12-28T00:00:00Z", &["text"], &["tools"]);
    assert!(
        capability_matrix_for(
            &info,
            &model,
            crate::provider::runtime::RuntimeId::DirectApi
        )
        .is_ok()
    );
    assert!(
        capability_matrix_for(
            &info,
            &model,
            crate::provider::runtime::RuntimeId::NativeCli
        )
        .is_err()
    );
    assert!(advertises(&info, &model, CapabilityName::Tools));
    assert_eq!(identity_of(&info, &model).canonical_id, model.id);
}
