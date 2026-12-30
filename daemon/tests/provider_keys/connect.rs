//! Connecting directory providers with an API key: live prices, the suggested
//! model, the headers a provider asks for, and refusals that keep no key.

use hutch_daemon::json::{self, Json};
use hutch_daemon::provider::CredentialStore;

use crate::fake::{FakeNet, connect, header};
use crate::support::read_json;

const SHEET: &str = r#"{
  "xai": {"models": {
    "grok-old": {"tool_call": true, "release_date": "2025-01-01", "limit": {"context": 131072, "output": 8192}, "cost": {"input": 2, "output": 10}},
    "grok-new": {"tool_call": true, "release_date": "2026-11-01", "limit": {"context": 256000, "output": 32000}, "cost": {"input": 3, "output": 15, "cache_read": 0.75}},
    "grok-image": {"tool_call": true, "release_date": "2026-12-01", "limit": {"context": 8000, "output": 8000}, "cost": {"input": 1, "output": 1}, "modalities": {"input": ["text"], "output": ["image"]}},
    "grok-unserved": {"tool_call": true, "release_date": "2026-12-10", "limit": {"context": 8000, "output": 8000}, "cost": {"input": 1, "output": 1}}
  }},
  "google": {"models": {
    "gemini-x": {"tool_call": true, "release_date": "2026-10-01", "limit": {"context": 1048576, "output": 65536}, "cost": {"input": 1.25, "output": 10}}
  }},
  "deepseek": {"models": {
    "deepseek-v4.1-flash": {"tool_call": true, "release_date": "2026-10-17", "limit": {"context": 128000, "output": 8192}, "cost": {"input": 0.1, "output": 0.4}}
  }},
  "anthropic": {"models": {
    "claude-x": {"tool_call": true, "release_date": "2026-09-01", "limit": {"context": 200000, "output": 64000}, "cost": {"input": 3, "output": 15}}
  }}
}"#;

const XAI_MODELS: &str =
    r#"{"data":[{"id":"grok-old"},{"id":"grok-new"},{"id":"grok-image"},{"id":"grok-mystery"}]}"#;

fn model_record(app_data: &std::path::Path, provider: &str) -> Json {
    let record = read_json(&app_data.join(format!("providers/{provider}.json")));
    record
        .get("models")
        .and_then(Json::as_array)
        .and_then(|models| models.first())
        .cloned()
        .expect("model")
}

#[test]
fn xai_connects_with_the_newest_priced_tool_model_and_rate_sheet_prices() {
    let net = FakeNet::new("https://api.x.ai/v1/models", XAI_MODELS, SHEET);
    let key = "xai-secret-key-1";
    let connected = connect("xai", None, key, &net);
    let outcome = connected.result.expect("connected");
    assert_eq!(outcome.model.as_deref(), Some("grok-new"));
    assert!(outcome.test_run.is_some());
    assert_eq!(
        connected
            .credentials
            .provider_key_resolve("keychain:hutch/xai")
            .ok(),
        Some(key.to_string())
    );
    let model = model_record(&connected.dir.app_data(), "xai");
    let pricing = model.get("pricing").expect("pricing");
    assert_eq!(
        pricing.get("source").and_then(Json::as_str),
        Some("provider_rate_sheet")
    );
    let prompt = pricing
        .get("prompt_per_token")
        .and_then(Json::as_f64)
        .expect("prompt");
    assert!((prompt - 0.000003).abs() < 1e-12);
    assert_eq!(
        model.get("context_length").and_then(Json::as_u64),
        Some(256_000)
    );
    let sheet = net.sent_to("models.dev");
    assert!(!sheet.is_empty());
    assert!(
        sheet
            .iter()
            .all(|request| header(request, "authorization").is_none())
    );
    let listed = net.sent_to("api.x.ai/v1/models");
    assert_eq!(
        header(&listed[0], "authorization"),
        Some("Bearer xai-secret-key-1")
    );
    assert!(header(&listed[0], "user-agent").is_some_and(|value| value.starts_with("Hutch/")));
    let chat = net.sent_to("api.x.ai/v1/chat/completions");
    assert!(header(&chat[0], "user-agent").is_some_and(|value| value.starts_with("Hutch/")));
    let text = std::fs::read_to_string(connected.dir.app_data().join("providers/xai.json"))
        .expect("record");
    assert!(!text.contains(key));
}

#[test]
fn a_model_with_no_live_price_is_refused_and_the_key_is_not_kept() {
    let net = FakeNet::new("https://api.x.ai/v1/models", XAI_MODELS, SHEET);
    let connected = connect("xai", Some("grok-mystery"), "xai-secret-key-2", &net);
    let error = connected.result.err().expect("refused");
    assert_eq!(error.code, "provider_metadata_unavailable");
    assert!(error.message.contains("no live price"), "{}", error.message);
    assert!(!connected.credentials.contains_secret("xai-secret-key-2"));
    assert!(!connected.dir.app_data().join("providers/xai.json").exists());
}

#[test]
fn gemini_matches_its_prefixed_model_names() {
    let net = FakeNet::new(
        "https://generativelanguage.googleapis.com/v1beta/models",
        r#"{"models":[{"name":"models/gemini-x","displayName":"Gemini X","supportedGenerationMethods":["generateContent"]}]}"#,
        SHEET,
    );
    let connected = connect("google", None, "gemini-key", &net);
    let outcome = connected.result.expect("connected");
    assert_eq!(outcome.model.as_deref(), Some("gemini-x"));
    let listed = net.sent_to("/v1beta/models");
    assert_eq!(header(&listed[0], "x-goog-api-key"), Some("gemini-key"));
    let chat = net.sent_to("/v1beta/models/gemini-x:generateContent");
    assert_eq!(chat.len(), 1);
    assert_eq!(header(&chat[0], "x-goog-api-key"), Some("gemini-key"));
    assert!(header(&chat[0], "authorization").is_none());
    let body = json::parse(chat[0].body.as_deref().expect("body")).expect("json");
    assert!(body.get("contents").and_then(Json::as_array).is_some());
    assert!(body.get("generationConfig").is_some());
}

#[test]
fn opencode_go_prices_from_its_own_models_list_and_sends_a_session() {
    let models = r#"{"object":"list","data":[{"id":"kimi-k3","name":"Kimi K3","limit":{"context":262144,"output":32768},"cost":{"text":{"input":{"price":0.6},"output":{"price":2.5}}},"capabilities":{"tools":{"supported":true}},"release_date":"2026-11-20"}]}"#;
    let net = FakeNet::new("https://opencode.ai/inference/go/v1/models", models, "{}");
    let connected = connect("opencode-go", None, "go-key", &net);
    let outcome = connected.result.expect("connected");
    assert_eq!(outcome.model.as_deref(), Some("kimi-k3"));
    assert!(net.sent_to("models.dev").is_empty());
    let listed = net.sent_to("opencode.ai/inference/go/v1/models");
    assert!(header(&listed[0], "user-agent").is_some_and(|value| value.starts_with("Hutch/")));
    assert_eq!(
        header(&listed[0], "x-opencode-session"),
        Some("ses_hutch_setup_opencode_go")
    );
    let model = model_record(&connected.dir.app_data(), "opencode-go");
    assert_eq!(
        model
            .get("pricing")
            .and_then(|value| value.get("source"))
            .and_then(Json::as_str),
        Some("provider_models_api")
    );
    let chat = net.sent_to("opencode.ai/inference/go/openai/v1/chat/completions");
    let session = header(&chat[0], "x-opencode-session").expect("session header");
    assert!(session.starts_with("ses_hutch_"));
}

#[test]
fn command_code_prices_at_the_vendor_rate_and_skips_messages_only_models() {
    let models = r#"{"data":[{"id":"claude-x","supported_endpoints":["/v1/messages"]},{"id":"deepseek-v4.1-flash","supported_endpoints":["/v1/chat/completions","/v1/messages"]}]}"#;
    let net = FakeNet::new(
        "https://api.commandcode.ai/provider/v1/models",
        models,
        SHEET,
    );
    let connected = connect("commandcode", None, "cmd-key", &net);
    let outcome = connected.result.expect("connected");
    assert_eq!(outcome.model.as_deref(), Some("deepseek-v4.1-flash"));
    let net = FakeNet::new(
        "https://api.commandcode.ai/provider/v1/models",
        models,
        SHEET,
    );
    let refused = connect("commandcode", Some("claude-x"), "cmd-key", &net);
    let error = refused.result.err().expect("refused");
    assert!(
        error.message.contains("chat completions"),
        "{}",
        error.message
    );
}

#[test]
fn unknown_providers_name_every_supported_id() {
    let error = hutch_daemon::setup::catalog::hosted("mystery").expect_err("unknown");
    for id in [
        "anthropic",
        "openai",
        "google",
        "xai",
        "moonshot",
        "opencode-go",
        "commandcode",
    ] {
        assert!(error.message.contains(id), "{id}");
    }
}

#[test]
fn anthropic_keys_connect_through_messages_with_rate_sheet_prices() {
    let net = FakeNet::new(
        "https://api.anthropic.com/v1/models",
        r#"{"data":[{"id":"claude-x","display_name":"Claude X"}]}"#,
        SHEET,
    );
    let connected = connect("anthropic", Some("claude-x"), "anthropic-key", &net);
    connected.result.expect("connected");
    let listed = net.sent_to("api.anthropic.com/v1/models");
    assert_eq!(header(&listed[0], "x-api-key"), Some("anthropic-key"));
    assert!(!net.sent_to("api.anthropic.com/v1/messages").is_empty());
    let model = model_record(&connected.dir.app_data(), "anthropic");
    assert_eq!(
        model.get("display_name").and_then(Json::as_str),
        Some("Claude X")
    );
}
