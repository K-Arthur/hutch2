use super::*;
use crate::provider::routing::RunRequest;
use crate::provider::types::{AuthMethod, Caching, Difficulty, Pricing, ProviderAuth, Tier};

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

fn model(id: &str, parameters: &[&str], modalities: &[&str]) -> ModelMetadata {
    ModelMetadata {
        id: id.to_string(),
        display_name: id.to_string(),
        metadata_source: "live".to_string(),
        fetched_at: Some("2026-12-24T00:00:00Z".to_string()),
        context_length: 1_000_000,
        max_output_tokens: 32_000,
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
            supported: false,
            modes: Vec::new(),
            min_tokens: None,
            cache_read_priced: false,
        },
        tool_formats: vec!["openai_functions".to_string()],
        execution_modes: crate::provider::capability::default_execution_modes(),
        responses_api: None,
        ..Default::default()
    }
}

#[test]
fn parses_aliases_slider_and_rejects_invalid_values() {
    for (raw, expected) in [
        ("fast", CanonicalEffort::Low),
        ("balanced", CanonicalEffort::Medium),
        ("deep", CanonicalEffort::High),
        ("max", CanonicalEffort::Max),
        ("minimal", CanonicalEffort::Minimal),
        ("none", CanonicalEffort::None),
        ("55", CanonicalEffort::Slider(55)),
        ("1", CanonicalEffort::Slider(1)),
        ("100", CanonicalEffort::Slider(100)),
    ] {
        assert_eq!(CanonicalEffort::parse(raw).expect(raw), expected, "{raw}");
    }
    for raw in ["", "0", "101", "-1", "1.5", "NaN", "extreme", "true"] {
        let error = CanonicalEffort::parse(raw).expect_err(raw);
        assert!(
            error.starts_with("invalid_reasoning_effort"),
            "{raw}: {error}"
        );
    }
    assert_eq!(CanonicalEffort::Slider(100).discrete_tier(), "high");
    assert_eq!(CanonicalEffort::Slider(50).discrete_tier(), "medium");
    assert_eq!(CanonicalEffort::Max.anthropic_budget(), Some(16_000));
}

#[test]
fn deepseek_direct_translates_to_integer_one_to_hundred() {
    let direct = provider("deepseek", ProviderKind::Other);
    let model = model(
        "deepseek-v4.1-flash-1214",
        &["tools", "reasoning", "vision"],
        &["text", "image"],
    );
    let mut request = RunRequest::new("qc");
    request.reasoning_effort = Some("deep".to_string());
    let resolved = resolve_effort(&direct, &model, &request)
        .expect("resolve")
        .expect("effort");
    assert_eq!(resolved.value, ResolvedEffort::Int(75));
    assert_eq!(resolved.label, "high");
    request.reasoning_effort = Some("37".to_string());
    let resolved = resolve_effort(&direct, &model, &request)
        .expect("resolve")
        .expect("effort");
    assert_eq!(resolved.value, ResolvedEffort::Int(37));
    request.reasoning_effort = Some("none".to_string());
    let resolved = resolve_effort(&direct, &model, &request)
        .expect("resolve")
        .expect("effort");
    assert_eq!(resolved.value, ResolvedEffort::Omit);
}

#[test]
fn deepseek_gateway_uses_discrete_effort_while_direct_stays_integer() {
    let gateway = provider("commandcode", ProviderKind::Other);
    let model = model(
        "deepseek/deepseek-v4.1-flash",
        &["tools", "reasoning", "vision"],
        &["text", "image"],
    );
    let mut request = RunRequest::new("qc");
    request.reasoning_effort = Some("deep".to_string());
    let resolved = resolve_effort(&gateway, &model, &request)
        .expect("resolve")
        .expect("effort");
    assert_eq!(resolved.value, ResolvedEffort::OpenAi("high".to_string()));
    assert_eq!(resolved.label, "high");
    request.reasoning_effort = None;
    let default = resolve_effort(&gateway, &model, &request)
        .expect("default")
        .expect("effort");
    assert_eq!(default.value, ResolvedEffort::OpenAi("medium".to_string()));
}

#[test]
fn explicit_effort_beats_turn_class_and_invalid_fails_before_spend() {
    let openrouter = provider("openrouter", ProviderKind::OpenRouter);
    let deepseek = model(
        "deepseek/deepseek-v4.1-flash-1214",
        &["tools", "reasoning"],
        &["text"],
    );
    let mut request = RunRequest::new("hard work");
    request.difficulty = Difficulty::Hard;
    request.needs.tools = true;
    let default = resolve_effort(&openrouter, &deepseek, &request)
        .expect("default")
        .expect("effort");
    assert_eq!(
        default.value,
        ResolvedEffort::OpenRouter("high".to_string())
    );
    request.reasoning_effort = Some("fast".to_string());
    let explicit = resolve_effort(&openrouter, &deepseek, &request)
        .expect("explicit")
        .expect("effort");
    assert_eq!(
        explicit.value,
        ResolvedEffort::OpenRouter("low".to_string())
    );
    request.reasoning_effort = Some("101".to_string());
    assert!(resolve_effort(&openrouter, &deepseek, &request).is_err());
}

#[test]
fn openai_anthropic_and_disabled_dialects_translate_cleanly() {
    let openai = provider("openai", ProviderKind::OpenAi);
    let gpt = model("gpt-5.1", &["tools", "reasoning"], &["text"]);
    let mut request = RunRequest::new("plan");
    request.reasoning_effort = Some("balanced".to_string());
    let resolved = resolve_effort(&openai, &gpt, &request)
        .expect("resolve")
        .expect("effort");
    assert_eq!(resolved.value, ResolvedEffort::OpenAi("medium".to_string()));

    let anthropic = provider("anthropic", ProviderKind::Anthropic);
    let claude = model("claude-sonnet-4-5", &["tools", "reasoning"], &["text"]);
    request.reasoning_effort = Some("max".to_string());
    let resolved = resolve_effort(&anthropic, &claude, &request)
        .expect("resolve")
        .expect("effort");
    assert_eq!(resolved.value, ResolvedEffort::AnthropicBudget(16_000));
    let mut small = claude.clone();
    small.max_output_tokens = 1_000;
    assert!(
        output_tokens_for(&small, 256, Some(&resolved))
            .expect_err("budget exceeds max output")
            .starts_with("invalid_reasoning_effort")
    );
    assert_eq!(
        output_tokens_for(&claude, 256, Some(&resolved)).expect("fits"),
        16_256
    );

    let local = provider("local", ProviderKind::Local);
    let plain = model("llama3.2", &[], &["text"]);
    request.reasoning_effort = Some("high".to_string());
    assert!(resolve_effort(&local, &plain, &request).is_err());
}

#[test]
fn proxy_explicit_effort_parses_ints_and_rejects_floats() {
    let body = Json::object(vec![("reasoning_effort", Json::from(60))]);
    assert_eq!(
        explicit_from_body(&body).expect("int"),
        Some(CanonicalEffort::Slider(60))
    );
    let body = Json::object(vec![(
        "reasoning",
        Json::object(vec![("effort", Json::string("minimal"))]),
    )]);
    assert_eq!(
        explicit_from_body(&body).expect("nested"),
        Some(CanonicalEffort::Minimal)
    );
    let body = Json::object(vec![("reasoning_effort", Json::Float(1.5))]);
    assert!(explicit_from_body(&body).is_err());
    let body = Json::object(vec![("reasoning_effort", Json::from(500))]);
    assert!(explicit_from_body(&body).is_err());
}

#[test]
fn applies_wire_effort_and_parallel_policy_to_entries() {
    let mut entries = vec![
        ("model".to_string(), Json::string("m")),
        (
            "tools".to_string(),
            Json::Array(vec![Json::object(vec![("type", Json::string("function"))])]),
        ),
        (
            "reasoning".to_string(),
            Json::object(vec![("effort", Json::string("low"))]),
        ),
    ];
    let effort = EffectiveEffort {
        value: ResolvedEffort::Int(75),
        label: "high".to_string(),
    };
    apply_to_entries(&mut entries, Some(&effort));
    let body = Json::Object(entries.clone());
    assert_eq!(body.get("reasoning_effort"), Some(&Json::from(75)));
    assert!(body.get("reasoning").is_none());

    let caps = crate::provider::registry::model_capabilities(
        &provider("openrouter", ProviderKind::OpenRouter),
        &model("deepseek/deepseek-v4.1-flash-1214", &["tools"], &["text"]),
    );
    apply_parallel_policy(&mut entries, &caps);
    let body = Json::Object(entries.clone());
    assert_eq!(body.get("parallel_tool_calls"), Some(&Json::from(true)));
    assert!(rejects_parallel(
        400,
        r#"{"error":"parallel_tool_calls unsupported"}"#
    ));
    assert!(!rejects_parallel(400, r#"{"error":"bad model"}"#));
    let retry = serialized_retry(&body);
    assert_eq!(retry.get("parallel_tool_calls"), Some(&Json::from(false)));
}
