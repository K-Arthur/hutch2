use super::*;
use crate::json::Json;
use crate::provider::definition;
use crate::provider::runtime;
use crate::provider::runtime::RuntimeId;
use crate::provider::types::{
    AuthMethod, Caching, ModelMetadata, Pricing, ProviderAuth, ProviderInfo, ProviderKind, Tier,
};

fn provider(id: &str, kind: ProviderKind) -> ProviderInfo {
    ProviderInfo {
        id: id.to_string(),
        kind,
        display_name: id.to_string(),
        api_base: "https://example.test/v1".to_string(),
        auth: ProviderAuth {
            method: AuthMethod::ApiKey,
            credential_ref: "env:TEST".to_string(),
        },
        ..Default::default()
    }
}

fn model(parameters: &[&str], modalities: &[&str]) -> ModelMetadata {
    ModelMetadata {
        id: "vendor/model".to_string(),
        display_name: "Vendor Model".to_string(),
        metadata_source: "live".to_string(),
        fetched_at: Some("2026-12-28T00:00:00Z".to_string()),
        context_length: 100_000,
        max_output_tokens: 8_000,
        tier: Tier::Balanced,
        pricing: Pricing {
            currency: "USD".to_string(),
            source: "provider_models_api".to_string(),
            fetched_at: "2026-12-28T00:00:00Z".to_string(),
            prompt_per_token: 0.000001,
            completion_per_token: 0.000002,
            cache_read_per_token: None,
            cache_write_per_token: None,
            endpoint: None,
            model_level: true,
        },
        supported_parameters: parameters.iter().map(|v| (*v).to_string()).collect(),
        modalities: modalities.iter().map(|v| (*v).to_string()).collect(),
        caching: Caching {
            supported: false,
            modes: Vec::new(),
            min_tokens: None,
            cache_read_priced: false,
        },
        tool_formats: vec!["openai_functions".to_string()],
        execution_modes: crate::provider::capability::default_execution_modes(),
        ..Default::default()
    }
}

#[test]
fn explicit_capabilities_never_advertise_unknown_or_unimplemented_features() {
    let info = provider("openai", ProviderKind::OpenAi);
    let model = model(&["tools", "streaming"], &["text"]);
    let matrix = model_capability_matrix(&info, &model);
    assert!(matrix.supports(CapabilityName::TextGeneration));
    assert!(matrix.supports(CapabilityName::Streaming));
    assert!(matrix.supports(CapabilityName::Tools));
    assert!(!matrix.supports(CapabilityName::ImageGeneration));
    assert!(!matrix.supports(CapabilityName::VideoGeneration));
    assert!(!matrix.supports(CapabilityName::AudioOutput));
    assert!(!matrix.supports(CapabilityName::Embeddings));
    assert!(!matrix.supports(CapabilityName::PersistentExecution));
    assert_eq!(
        matrix.state(CapabilityName::ImageInput),
        CapabilityState::Unsupported
    );
    let advertised = matrix.advertised();
    assert!(!advertised.contains(&CapabilityName::MusicGeneration));
    let json = matrix.to_json();
    assert_eq!(json.get("tools").and_then(Json::as_str), Some("supported"));
    assert_eq!(
        json.get("music_generation").and_then(Json::as_str),
        Some("unsupported")
    );
}

#[test]
fn route_capabilities_combine_model_with_runtime_and_explicit_declarations() {
    let info = provider("openrouter", ProviderKind::OpenRouter);
    let mut model = model(
        &["tools", "vision", "reasoning", "streaming"],
        &["text", "image"],
    );
    let definition = definition::find("openrouter").expect("definition");
    let direct = runtime::find(RuntimeId::DirectApi);
    let matrix = route_capability_matrix(definition, &direct, &info, &model);
    assert!(matrix.supports(CapabilityName::ImageInput));
    assert!(matrix.supports(CapabilityName::Tools));
    assert!(matrix.supports(CapabilityName::WebSearch));
    assert!(!matrix.supports(CapabilityName::ImageGeneration));

    let cli = runtime::find(RuntimeId::NativeCli);
    let cli_matrix = route_capability_matrix(definition, &cli, &info, &model);
    assert!(cli_matrix.supports(CapabilityName::Tools));
    assert!(!cli_matrix.supports(CapabilityName::PersistentExecution));

    model.route_capabilities = vec![ModelRouteCapability {
        runtime: RuntimeId::DirectApi.as_str().to_string(),
        capabilities: CapabilityMatrix::from_c4_bools(
            &crate::json::parse(r#"{"text_generation":true,"tools":true}"#).expect("json"),
            "test",
        )
        .expect("matrix"),
    }];
    let explicit = route_capability_matrix(definition, &direct, &info, &model);
    assert!(explicit.supports(CapabilityName::Tools));
    assert!(!explicit.supports(CapabilityName::ImageInput));
}

#[test]
fn model_identity_uses_presets_and_rejects_unknown_capability_names() {
    let mut model = model(&[], &["text"]);
    model.id = "deepseek/deepseek-v4.1-flash-1214".to_string();
    let identity = identity_for("openrouter", ProviderKind::OpenRouter, &model);
    assert_eq!(identity.canonical_id, "deepseek-v4.1-flash");
    assert!(
        identity
            .aliases
            .iter()
            .any(|alias| alias == "deepseek/deepseek-v4.1-flash-1214")
    );
    assert!(
        identity
            .aliases
            .iter()
            .any(|alias| alias == "deepseek-flash")
    );
    let error = CapabilityMatrix::from_c4_bools(
        &crate::json::parse(r#"{"teleportation":true}"#).expect("json"),
        "test",
    )
    .expect_err("unknown capability refused");
    assert!(error.contains("unknown name"), "{error}");
    let unknown_state = CapabilityMatrix::new().state(CapabilityName::Tools);
    assert_eq!(unknown_state, CapabilityState::Unknown);
    assert!(!unknown_state.is_supported());
}
