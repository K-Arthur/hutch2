use super::*;

fn record() -> ProviderRecord {
    ProviderRecord {
        contract_version: CONTRACT_VERSION.to_string(),
        provider: ProviderInfo {
            id: "openrouter".to_string(),
            kind: ProviderKind::OpenRouter,
            display_name: "OpenRouter".to_string(),
            api_base: "https://openrouter.ai/api/v1".to_string(),
            auth: ProviderAuth {
                method: AuthMethod::ApiKey,
                credential_ref: "env:OPENROUTER_API_KEY".to_string(),
            },
        },
        fetched_at: "2026-12-15T00:00:00Z".to_string(),
        models: vec![ModelMetadata {
            id: "test/model".to_string(),
            display_name: "Test".to_string(),
            metadata_source: "live".to_string(),
            fetched_at: Some("2026-12-15T00:00:00Z".to_string()),
            context_length: 1000,
            max_output_tokens: 100,
            hard_limit_tokens: None,
            compaction_trigger_tokens: None,
            output_cap_tokens: None,
            tier: Tier::Cheap,
            pricing: Pricing {
                currency: "USD".to_string(),
                source: "provider_models_api".to_string(),
                fetched_at: "2026-12-15T00:00:00Z".to_string(),
                prompt_per_token: 0.000001,
                completion_per_token: 0.000002,
                cache_read_per_token: None,
                cache_write_per_token: None,
                endpoint: None,
                model_level: true,
            },
            supported_parameters: vec!["tools".to_string()],
            modalities: vec!["text".to_string()],
            caching: Caching {
                supported: false,
                modes: Vec::new(),
                min_tokens: None,
                cache_read_priced: false,
            },
            tool_formats: vec!["openrouter_tools".to_string()],
            execution_modes: super::super::capability::default_execution_modes(),
            responses_api: None,
        }],
        routing: default_routing(),
        fallbacks: Vec::new(),
        variants: default_variants(ProviderKind::OpenRouter),
        zdr: default_zdr(ProviderKind::OpenRouter),
        bot_keys: Vec::new(),
    }
}

#[test]
fn accepts_a_minimal_openrouter_record() {
    validate_provider_record(&record()).expect("valid");
}

#[test]
fn hosted_pinned_metadata_is_rejected() {
    let mut value = record();
    value.models[0].metadata_source = "pinned".to_string();
    assert!(validate_provider_record(&value).is_err());
}

#[test]
fn routing_must_deny_data_collection_and_require_parameters() {
    let mut value = record();
    value.routing.data_collection = "allow".to_string();
    assert!(validate_provider_record(&value).is_err());
    let mut value = record();
    value.routing.require_parameters = false;
    assert!(validate_provider_record(&value).is_err());
}

#[test]
fn zdr_note_states_its_limit() {
    let value = record();
    assert!(validate_provider_record(&value).is_ok());
    let mut value = record();
    value.zdr.note = "ZDR".to_string();
    assert!(validate_provider_record(&value).is_err());
}

#[test]
fn hand_set_context_window_is_rejected_by_the_strict_parser() {
    let json = crate::json::parse(
        r#"{"contract_version":"1.0.0","provider":{"id":"x","kind":"openai","display_name":"X","api_base":"https://x","auth":{"method":"api_key","credential_ref":"env:X"}},"fetched_at":"2026-12-15T00:00:00Z","models":[{"id":"m","display_name":"M","metadata_source":"live","fetched_at":"2026-12-15T00:00:00Z","context_length":1,"max_output_tokens":1,"tier":"cheap","pricing":{"currency":"USD","source":"provider_models_api","fetched_at":"2026-12-15T00:00:00Z","prompt_per_token":0,"completion_per_token":0,"cache_read_per_token":null,"model_level":true},"supported_parameters":[],"modalities":["text"],"caching":{"supported":false,"modes":[],"min_tokens":null,"cache_read_priced":false},"tool_formats":["none"],"context_window":1}],"routing":{"order":[],"only":[],"ignore":[],"sort":"price","max_price":{"prompt":null,"completion":null,"request":null},"data_collection":"deny","require_parameters":true,"allow_fallbacks":false},"fallbacks":[],"variants":{"floor":{"enabled":true,"shorthand":":floor","use_for":"x","constraints":[]},"nitro":{"enabled":true,"shorthand":":nitro","use_for":"x","constraints":[]},"exacto":{"enabled":true,"shorthand":":exacto","use_for":"x","constraints":[]},"free":{"enabled":true,"shorthand":":free","use_for":"x","constraints":[]}},"zdr":{"enabled":true,"scope":"inference_routing_only","excludes":["plugins","web_search"],"enforcement":"per_request","provider_flag":"zdr","note":"inference routing only; never plugins or web search"},"bot_keys":[]}"#,
    )
    .expect("json");
    assert!(super::super::parse::parse_provider_record(&json).is_err());
}
