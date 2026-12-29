const TEST_VAULT_KEY: &str = "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";

use hutch_daemon::json::{self, Json};
use hutch_daemon::provider::{
    AuthMethod, FetchOptions, ModelSpec, ProviderKind, SystemCredentials, SystemHttp, Tier,
    fetch_provider,
};

use crate::harness::{Harness, MockServer, TOKEN};

const MODEL: &str = "vendor/check-model";

fn mock_provider() -> MockServer {
    MockServer::start(move |_method, path, _body| {
        if path.ends_with("/models") {
            let entry = json::parse(
                r#"{"id":"vendor/check-model","name":"Check Model","context_length":128000,"top_provider":{"max_completion_tokens":8192},"pricing":{"prompt":"0.000001","completion":"0.000002"},"supported_parameters":["tools"],"architecture":{"input_modalities":["text"],"output_modalities":["text"]}}"#,
            )
            .expect("model entry");
            let body = Json::object(vec![("data", Json::Array(vec![entry]))]);
            return (200, body.to_string());
        }
        (404, "{}".to_string())
    })
}

fn file_secret(harness: &Harness, value: &str) {
    let reference = hutch_daemon::setup::catalog::key_ref_for("openrouter");
    let slot = reference
        .strip_prefix("keychain:")
        .expect("keychain reference");
    let path = harness.app_data().join("secrets/credentials.json");
    std::fs::create_dir_all(path.parent().expect("secrets dir")).expect("secrets dir");
    let body = format!("{{\"{slot}\":\"{value}\"}}\n");
    std::fs::write(&path, body).expect("secret file");
}

fn seed_provider(harness: &Harness, base: &str) {
    let options = FetchOptions {
        provider_id: "openrouter".to_string(),
        kind: Some(ProviderKind::OpenRouter),
        display_name: Some("OpenRouter".to_string()),
        api_base: Some(base.to_string()),
        auth_method: Some(AuthMethod::ApiKey),
        credential_ref: Some(hutch_daemon::setup::catalog::key_ref_for("openrouter")),
        models: vec![ModelSpec {
            id: MODEL.to_string(),
            tier: Tier::Balanced,
        }],
        sort: None,
        ..Default::default()
    };
    let credentials = SystemCredentials::file_store_with_master(harness.app_data(), TEST_VAULT_KEY)
        .expect("vault");
    fetch_provider(harness.app_data(), options, &SystemHttp, &credentials)
        .expect("seed provider record");
}

fn code(body: &str) -> String {
    json::parse(body)
        .expect("json")
        .get("code")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string()
}

#[test]
fn checking_and_removing_a_provider_key_uses_the_file_store_and_clear_errors() {
    let harness = Harness::new("setup-provider-check-remove");
    let server = mock_provider();
    file_secret(&harness, "live-check-key");
    seed_provider(&harness, &server.base);

    let (status, body) = harness.call(
        "POST",
        "/v1/setup/provider/check",
        Some(TOKEN),
        r#"{"provider":"openrouter"}"#,
    );
    assert_eq!(status, 200, "{body}");
    let view = json::parse(&body).expect("json");
    assert_eq!(
        view.get("provider").and_then(Json::as_str),
        Some("openrouter")
    );
    assert_eq!(view.get("model").and_then(Json::as_str), Some(MODEL));
    assert_eq!(view.get("key_present").and_then(Json::as_bool), Some(true));
    assert_eq!(view.get("tested").and_then(Json::as_bool), Some(false));

    let (status, body) = harness.call(
        "DELETE",
        "/v1/setup/provider/key",
        Some(TOKEN),
        r#"{"provider":"openrouter"}"#,
    );
    assert_eq!(status, 200, "{body}");
    let view = json::parse(&body).expect("json");
    assert_eq!(view.get("removed").and_then(Json::as_bool), Some(true));

    let (status, body) = harness.call(
        "POST",
        "/v1/setup/provider/check",
        Some(TOKEN),
        r#"{"provider":"openrouter"}"#,
    );
    assert_eq!(status, 401, "{body}");
    assert_eq!(code(&body), "key_missing");
    let message = json::parse(&body)
        .expect("json")
        .get("message")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(message.contains("POST /v1/setup/provider/key"), "{message}");
    assert!(message.contains("setup connect-key"), "{message}");
}

#[test]
fn provider_key_routes_validate_fields_and_require_a_configured_provider() {
    let harness = Harness::new("setup-provider-validation");
    let (status, body) = harness.call(
        "POST",
        "/v1/setup/provider/check",
        Some(TOKEN),
        r#"{"provider":"openrouter","extra":true}"#,
    );
    assert_eq!(status, 400, "{body}");
    assert_eq!(code(&body), "invalid_field");
    let (status, body) = harness.call(
        "DELETE",
        "/v1/setup/provider/key",
        Some(TOKEN),
        r#"{"provider":"mystery"}"#,
    );
    assert_eq!(status, 400, "{body}");
    assert_eq!(code(&body), "unknown_provider");
    let (status, body) = harness.call(
        "POST",
        "/v1/setup/provider/check",
        Some(TOKEN),
        r#"{"provider":"openrouter"}"#,
    );
    assert_eq!(status, 404, "{body}");
    assert_eq!(code(&body), "provider_not_connected");
}
