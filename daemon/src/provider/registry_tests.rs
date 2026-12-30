use super::*;
use crate::provider::capability::hosted_responses_capability;
use crate::provider::types::{
    AuthMethod, Caching, ModelMetadata, Pricing, ProviderAuth, ProviderInfo, Tier,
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

fn model(id: &str, modalities: &[&str], parameters: &[&str]) -> ModelMetadata {
    ModelMetadata {
        id: id.to_string(),
        display_name: id.to_string(),
        metadata_source: "live".to_string(),
        fetched_at: Some("2026-12-24T00:00:00Z".to_string()),
        context_length: 1_048_576,
        max_output_tokens: 8_192,
        hard_limit_tokens: None,
        compaction_trigger_tokens: None,
        output_cap_tokens: None,
        tier: Tier::Balanced,
        pricing: Pricing {
            currency: "USD".to_string(),
            source: "provider_models_api".to_string(),
            fetched_at: "2026-12-24T00:00:00Z".to_string(),
            prompt_per_token: 0.0,
            completion_per_token: 0.0,
            cache_read_per_token: None,
            cache_write_per_token: None,
            endpoint: None,
            model_level: true,
        },
        supported_parameters: parameters.iter().map(|value| value.to_string()).collect(),
        modalities: modalities.iter().map(|value| value.to_string()).collect(),
        caching: Caching {
            supported: true,
            modes: vec!["implicit".to_string()],
            min_tokens: None,
            cache_read_priced: true,
        },
        tool_formats: vec!["openai_functions".to_string()],
        execution_modes: crate::provider::capability::default_execution_modes(),
        responses_api: None,
        ..Default::default()
    }
}

#[test]
fn deepseek_flash_preset_aliases_and_capabilities() {
    let preset = preset_for("deepseek-flash").expect("alias preset");
    assert_eq!(preset.canonical_id, DEEPSEEK_CANONICAL_ID);
    assert_eq!(
        preset.reasoning_effort_schema,
        ReasoningEffortSchema::Int1To100
    );
    assert!(preset.supports_vision && preset.supports_tool_image_results);
    assert!(preset.supports_parallel_tool_calls.sends_parallel_true());
    assert!(model_id_matches(
        "deepseek/deepseek-v4.1-flash-1214",
        "deepseek-v4.1-flash-1214"
    ));
    assert_eq!(
        resolve_alias("openrouter", ProviderKind::OpenRouter, "deepseek-flash"),
        DEEPSEEK_OPENROUTER_ID
    );
    assert_eq!(
        resolve_alias("deepseek", ProviderKind::Other, "deepseek-flash"),
        DEEPSEEK_DIRECT_ID
    );
}

#[test]
fn deepseek_capability_schema_follows_the_route_wire_dialect() {
    let openrouter_model = model(
        "deepseek/deepseek-v4.1-flash",
        &["text", "image"],
        &["tools", "vision", "reasoning"],
    );
    let openrouter = model_capabilities(
        &provider("openrouter", ProviderKind::OpenRouter),
        &openrouter_model,
    );
    assert_eq!(
        openrouter.reasoning_effort_schema,
        ReasoningEffortSchema::Discrete
    );
    let gateway = model_capabilities(
        &provider("commandcode", ProviderKind::Other),
        &openrouter_model,
    );
    assert_eq!(
        gateway.reasoning_effort_schema,
        ReasoningEffortSchema::Discrete
    );
    let direct_model = model(
        "deepseek-v4.1-flash-1214",
        &["text", "image"],
        &["tools", "vision", "reasoning"],
    );
    let direct = model_capabilities(&provider("deepseek", ProviderKind::Other), &direct_model);
    assert_eq!(
        direct.reasoning_effort_schema,
        ReasoningEffortSchema::Int1To100
    );
    let custom = model_capabilities(&provider("orca", ProviderKind::Other), &direct_model);
    assert_eq!(
        custom.reasoning_effort_schema,
        ReasoningEffortSchema::Int1To100
    );
}

#[test]
fn capabilities_come_from_live_metadata_and_presets() {
    let deepseek = model(
        DEEPSEEK_OPENROUTER_ID,
        &["text", "image"],
        &["tools", "vision", "reasoning"],
    );
    let caps = model_capabilities(&provider("openrouter", ProviderKind::OpenRouter), &deepseek);
    assert_eq!(caps.canonical_id, DEEPSEEK_CANONICAL_ID);
    assert_eq!(caps.context_window, 1_048_576);
    assert_eq!(
        caps.reasoning_effort_schema,
        ReasoningEffortSchema::Discrete
    );
    assert!(caps.supports_vision && caps.supports_tool_image_results);
    assert_eq!(
        caps.supports_parallel_tool_calls,
        ParallelToolCalls::Supported
    );
    assert!(caps.supports_prompt_caching);
    assert!(!caps.supports_responses_api && !caps.supports_persistent_mode);
    let json = caps.to_json();
    assert_eq!(
        json.get("supports_parallel_tool_calls")
            .and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(
        json.get("parallel_tool_calls").and_then(Json::as_str),
        Some("supported")
    );
    assert_eq!(
        json.get("reasoning_effort_schema").and_then(Json::as_str),
        Some("discrete")
    );
    assert_eq!(json.get("off_peak_window"), Some(&Json::Null));
    let window = OffPeakWindow::new("UTC", &["mon", "tue"], "22:00", "06:00").expect("window");
    let windowed = caps.with_off_peak_window(window).to_json();
    assert_eq!(
        windowed
            .get("off_peak_window")
            .and_then(|value| value.get("timezone"))
            .and_then(Json::as_str),
        Some("UTC")
    );
    assert!(OffPeakWindow::new("UTC", &[], "22:00", "06:00").is_err());
    assert!(OffPeakWindow::new("UTC", &["mon"], "25:00", "06:00").is_err());
}

#[test]
fn text_only_and_unknown_endpoints_are_not_vision_routable() {
    let text_only = model("vendor/text-only", &["text"], &["tools", "reasoning"]);
    let caps = model_capabilities(&provider("custom", ProviderKind::Other), &text_only);
    assert!(!caps.supports_vision && !caps.supports_tool_image_results);
    assert_eq!(
        caps.supports_parallel_tool_calls,
        ParallelToolCalls::Unknown
    );
    assert_eq!(
        caps.reasoning_effort_schema,
        ReasoningEffortSchema::Discrete
    );
    assert!(caps.aliases.is_empty());
}

#[test]
fn responses_and_persistent_flags_require_verified_capability() {
    let mut gpt = model(
        "gpt-5.1",
        &["text", "image"],
        &["tools", "vision", "reasoning"],
    );
    let caps = model_capabilities(&provider("openai", ProviderKind::OpenAi), &gpt);
    assert!(!caps.supports_responses_api && !caps.supports_persistent_mode);
    gpt.responses_api =
        hosted_responses_capability(ProviderKind::OpenAi, true, true, "2026-12-24T00:00:00Z");
    gpt.execution_modes = crate::provider::capability::persistent_execution_modes();
    let caps = model_capabilities(&provider("openai", ProviderKind::OpenAi), &gpt);
    assert!(caps.supports_responses_api && caps.supports_persistent_mode);
    assert!(caps.supports_vision);
}

#[test]
fn other_provider_presets_are_registered() {
    for name in [
        "claude-sonnet-4-5",
        "claude-sonnet-4-5-20250929",
        "gpt-5.1",
        "gemini-2.5-pro",
        "deepseek-v4.1-flash-1214",
    ] {
        assert!(preset_for(name).is_some(), "missing preset {name}");
    }
    let names = supported_model_names();
    assert!(names.iter().any(|name| name == "deepseek-flash"));
    assert!(names.iter().any(|name| name == "claude-sonnet-4-5"));
}
