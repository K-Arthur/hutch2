use super::*;
use crate::provider::http::{HttpRequest, HttpResponse, HttpTransport};
use crate::provider::types::{AuthMethod, ProviderAuth, ProviderKind};

struct ShapeHttp;

impl HttpTransport for ShapeHttp {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        if request.url == crate::provider::directory::RATE_SHEET_URL {
            return Ok(HttpResponse {
                    status: 200,
                    body: r#"{
                      "google":{"models":{"gemini-test":{"tool_call":true,"release_date":"2026-01-01","limit":{"context":128000,"output":8192},"cost":{"input":1,"output":2},"modalities":{"input":["text","image"],"output":["text"]}}}},
                      "ollama":{"models":{"kimi-k3":{"tool_call":true,"release_date":"2026-02-01","limit":{"context":200000,"output":8192},"cost":{"input":0.5,"output":1},"modalities":{"input":["text"],"output":["text"]}}}}
                    }"#
                    .to_string(),
                });
        }
        if request.url.ends_with("/v1beta/models") {
            assert_eq!(
                request
                    .headers
                    .iter()
                    .find(|(name, _)| name == "x-goog-api-key")
                    .map(|(_, value)| value.as_str()),
                Some("gem-key")
            );
            return Ok(HttpResponse {
                    status: 200,
                    body: r#"{"models":[
                      {"name":"models/gemini-test","displayName":"Gemini Test","supportedGenerationMethods":["generateContent"]},
                      {"name":"models/embed-only","displayName":"Embed Only","supportedGenerationMethods":["embedContent"]}
                    ]}"#
                    .to_string(),
                });
        }
        if request.url.ends_with("/api/tags") {
            return Ok(HttpResponse {
                status: 200,
                body: r#"{"models":[{"name":"kimi-k3"}]}"#.to_string(),
            });
        }
        Ok(HttpResponse {
            status: 404,
            body: "{}".to_string(),
        })
    }
}

fn google() -> ProviderInfo {
    ProviderInfo {
        id: "google".to_string(),
        kind: ProviderKind::Other,
        display_name: "Google Gemini".to_string(),
        api_base: "https://generativelanguage.googleapis.com/v1beta".to_string(),
        auth: ProviderAuth {
            method: AuthMethod::ApiKey,
            credential_ref: "env:GEM".to_string(),
        },
        ..Default::default()
    }
}

#[test]
fn native_gemini_models_are_discovered_and_ids_preserved() {
    let entry = crate::provider::directory::find("google").expect("entry");
    let fetched = models(
        &google(),
        entry,
        &[ModelSpec {
            id: "gemini-test".to_string(),
            tier: Tier::Balanced,
        }],
        Some("gem-key"),
        &ShapeHttp,
    )
    .expect("models");
    assert_eq!(fetched[0].id, "gemini-test");
    assert_eq!(fetched[0].display_name, "Gemini Test");
    assert_eq!(fetched[0].context_length, 128_000);
    assert_eq!(fetched[0].pricing.prompt_per_token, 0.000_001);
    assert!(
        fetched[0]
            .supported_parameters
            .contains(&"tools".to_string())
    );
    assert!(
        models(
            &google(),
            entry,
            &[ModelSpec {
                id: "embed-only".to_string(),
                tier: Tier::Balanced,
            }],
            Some("gem-key"),
            &ShapeHttp,
        )
        .expect_err("embed model refused")
        .contains("generateContent")
    );
    let chosen = default_model(&google(), entry, "gem-key", &ShapeHttp).expect("default");
    assert_eq!(chosen, "gemini-test");
}

#[test]
fn ollama_cloud_tags_are_parsed_and_missing_prices_fail_closed() {
    let entry = crate::provider::directory::find("ollama-cloud").expect("entry");
    let provider = ProviderInfo {
        id: "ollama-cloud".to_string(),
        kind: ProviderKind::Other,
        display_name: "Ollama Cloud".to_string(),
        api_base: "https://ollama.com/v1".to_string(),
        auth: ProviderAuth {
            method: AuthMethod::ApiKey,
            credential_ref: "env:OLLAMA_API_KEY".to_string(),
        },
        ..Default::default()
    };
    let fetched = models(
        &provider,
        entry,
        &[ModelSpec {
            id: "kimi-k3".to_string(),
            tier: Tier::Balanced,
        }],
        Some("key"),
        &ShapeHttp,
    )
    .expect("models");
    assert_eq!(fetched[0].id, "kimi-k3");
    assert_eq!(fetched[0].context_length, 200_000);
    let missing = models(
        &provider,
        entry,
        &[ModelSpec {
            id: "lastest".to_string(),
            tier: Tier::Balanced,
        }],
        Some("key"),
        &ShapeHttp,
    )
    .expect_err("absent model");
    assert!(missing.contains("absent"));
}
