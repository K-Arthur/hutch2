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
            ..Default::default()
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
            ..Default::default()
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

#[test]
fn provider_scoped_identifiers_and_non_secret_headers_round_trip() {
    let mut value = record();
    value.provider.organization = Some("org-1".to_string());
    value.provider.project = Some("project-1".to_string());
    value.provider.api_version = Some("2024-12-01".to_string());
    value.provider.headers = vec![("X-Tenant".to_string(), "hutch".to_string())];
    validate_provider_record(&value).expect("valid provider headers");
    let encoded = crate::provider::provider_record_to_json(&value);
    let parsed = crate::provider::parse_provider_record(&encoded).expect("round trip");
    assert_eq!(parsed.provider.organization.as_deref(), Some("org-1"));
    assert_eq!(parsed.provider.project.as_deref(), Some("project-1"));
    assert_eq!(parsed.provider.api_version.as_deref(), Some("2024-12-01"));
    assert_eq!(parsed.provider.headers, value.provider.headers);
    let mut injected = value;
    injected.provider.headers = vec![("X-Tenant".to_string(), "bad\r\nvalue".to_string())];
    assert!(validate_provider_record(&injected).is_err());
    injected.provider.headers = vec![("Authorization".to_string(), "Bearer x".to_string())];
    assert!(validate_provider_record(&injected).is_err());
}

#[test]
fn custom_local_record_accepts_public_https_but_not_private_addresses() {
    let mut value = record();
    value.provider.id = "custom".to_string();
    value.provider.kind = ProviderKind::Local;
    value.provider.api_base = "https://93.184.216.34/v1".to_string();
    value.models[0].tier = Tier::Local;
    value.models[0].pricing.source = "pinned".to_string();
    value.models[0].pricing.prompt_per_token = 0.0;
    value.models[0].pricing.completion_per_token = 0.0;
    value.variants = default_variants(ProviderKind::Local);
    value.zdr = default_zdr(ProviderKind::Local);
    validate_provider_record(&value).expect("public https custom endpoint");
    for base in [
        "https://10.0.0.1/v1",
        "http://example.com/v1",
        "https://169.254.169.254/latest",
    ] {
        let mut invalid = value.clone();
        invalid.provider.api_base = base.to_string();
        assert!(validate_provider_record(&invalid).is_err(), "{base}");
    }
}
