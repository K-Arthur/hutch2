use super::*;
use crate::json::parse;

fn model_json(extra: &str) -> Json {
    parse(&format!(
        r#"{{"id":"m","execution_modes":["standard","persistent"],"responses_api":{{"protocol":"responses","supported":true,"state_chaining":"previous_response_id","continuation_loop":true,"store_allowed":true,"streaming":true,"tools":true,"verified_at":"2026-12-23T00:00:00Z"}}{extra}}}"#
    ))
    .expect("json")
}

fn model_with(modes: Vec<String>, api: Option<ResponsesApi>) -> ModelMetadata {
    ModelMetadata {
        id: "m".to_string(),
        display_name: "m".to_string(),
        metadata_source: "live".to_string(),
        fetched_at: Some("2026-12-23T00:00:00Z".to_string()),
        context_length: 1000,
        max_output_tokens: 100,
        hard_limit_tokens: None,
        compaction_trigger_tokens: None,
        output_cap_tokens: None,
        tier: crate::provider::Tier::Balanced,
        pricing: crate::provider::Pricing {
            currency: "USD".to_string(),
            source: "provider_models_api".to_string(),
            fetched_at: "2026-12-23T00:00:00Z".to_string(),
            prompt_per_token: 0.0,
            completion_per_token: 0.0,
            cache_read_per_token: None,
            cache_write_per_token: None,
            endpoint: None,
            model_level: true,
        },
        supported_parameters: vec!["tools".to_string(), "streaming".to_string()],
        modalities: vec!["text".to_string()],
        caching: crate::provider::Caching {
            supported: false,
            modes: Vec::new(),
            min_tokens: None,
            cache_read_priced: false,
        },
        tool_formats: vec!["openai_functions".to_string()],
        execution_modes: modes,
        responses_api: api,
        ..Default::default()
    }
}

#[test]
fn parses_and_encodes_persistent_capability() {
    let value = model_json("");
    let modes = parse_execution_modes(&value, "model").expect("modes");
    assert_eq!(modes, vec!["standard", "persistent"]);
    let api = parse_responses_api(&value, "model")
        .expect("api")
        .expect("some");
    assert!(api.supports_persistent());
    assert_eq!(
        api.to_json().get("protocol").and_then(Json::as_str),
        Some("responses")
    );
}

#[test]
fn rejects_unknown_modes_and_missing_verification() {
    let value = parse(r#"{"execution_modes":["persistent-plus"]}"#).expect("json");
    assert!(parse_execution_modes(&value, "model").is_err());
    let missing = parse(
        r#"{"execution_modes":["standard","persistent"],"responses_api":{"protocol":"responses","supported":true,"state_chaining":"previous_response_id","continuation_loop":false,"store_allowed":true,"streaming":true,"tools":true,"verified_at":null}}"#,
    )
    .expect("json");
    let modes = parse_execution_modes(&missing, "model").expect("modes");
    let api = parse_responses_api(&missing, "model")
        .expect("api")
        .expect("some");
    let model = model_with(modes, Some(api));
    assert!(!model.supports_persistent());
    assert!(
        validate_model_capability(&ProviderKind::OpenAi, &model)
            .expect_err("missing verification must fail")
            .contains("verified_at")
    );
}

#[test]
fn non_openai_provider_cannot_enable_persistent() {
    let value = model_json("");
    let modes = parse_execution_modes(&value, "model").expect("modes");
    let api = parse_responses_api(&value, "model").expect("api");
    let model = model_with(modes, api);
    assert!(validate_model_capability(&ProviderKind::OpenRouter, &model).is_err());
    assert!(validate_model_capability(&ProviderKind::OpenAi, &model).is_ok());
}

#[test]
fn parses_the_v12_conformance_record() {
    let text = include_str!("../../../contracts/conformance/v1.2-c4.json");
    let value = parse(text).expect("c4 json");
    let record = parse_provider_record_for_test(&value);
    let model = &record.models[0];
    assert!(model.supports_persistent());
    validate_model_capability(&ProviderKind::OpenAi, model).expect("valid");
}

fn parse_provider_record_for_test(value: &Json) -> crate::provider::ProviderRecord {
    crate::provider::parse_provider_record(value).expect("provider record")
}
