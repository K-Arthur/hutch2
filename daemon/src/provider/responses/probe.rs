use crate::json::Json;
use crate::provider::capability::{
    RESPONSES_PROTOCOL, ResponsesApi, STATE_CHAINING_PREVIOUS_RESPONSE_ID,
};
use crate::provider::http::{HttpRequest, HttpTransport};
use crate::provider::metadata;
use crate::provider::types::ProviderInfo;
use crate::time::now_rfc3339;

pub fn probe_capability(
    provider: &ProviderInfo,
    model: &str,
    secret: Option<&str>,
    transport: &dyn HttpTransport,
) -> Result<ResponsesApi, String> {
    if !provider.kind.supports_responses_api() {
        return Err(format!(
            "provider {} has no Responses API route",
            provider.id
        ));
    }
    let request = probe_request(provider, model, secret);
    let response = transport.send(&request)?;
    if !(200..300).contains(&response.status) {
        return Err(format!(
            "responses probe returned HTTP {}: {}",
            response.status,
            metadata::provider_http_error(response.status, &response.body)
        ));
    }
    if !response_completed(&response.body) {
        return Err("responses probe did not complete".to_string());
    }
    Ok(ResponsesApi {
        protocol: RESPONSES_PROTOCOL.to_string(),
        supported: true,
        state_chaining: Some(STATE_CHAINING_PREVIOUS_RESPONSE_ID.to_string()),
        continuation_loop: true,
        store_allowed: true,
        streaming: true,
        tools: true,
        verified_at: Some(now_rfc3339()),
    })
}

fn probe_request(provider: &ProviderInfo, model: &str, secret: Option<&str>) -> HttpRequest {
    let body = Json::object(vec![
        ("model", Json::string(model)),
        ("input", Json::string("capability probe")),
        ("max_output_tokens", Json::from(16)),
        ("store", Json::from(false)),
        ("stream", Json::from(false)),
        (
            "tools",
            Json::Array(vec![Json::object(vec![
                ("type", Json::string("function")),
                ("name", Json::string("probe")),
                ("description", Json::string("capability probe")),
                (
                    "parameters",
                    Json::object(vec![("type", Json::string("object"))]),
                ),
            ])]),
        ),
    ]);
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    for (name, value) in metadata::auth_headers(provider, secret) {
        if !name.eq_ignore_ascii_case("accept") {
            headers.push((name, value));
        }
    }
    headers.push(("Accept".to_string(), "application/json".to_string()));
    HttpRequest {
        method: "POST".to_string(),
        url: metadata::join_url(&provider.api_base, "responses"),
        headers,
        body: Some(body.to_string()),
    }
}

fn response_completed(body: &str) -> bool {
    body.contains("response.completed")
        || crate::json::parse(body)
            .ok()
            .and_then(|value| {
                value
                    .get("status")
                    .and_then(Json::as_str)
                    .map(str::to_string)
            })
            .as_deref()
            == Some("completed")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::http::HttpResponse;
    use crate::provider::types::{AuthMethod, ProviderAuth, ProviderKind};

    struct Reply(u16, &'static str);

    impl HttpTransport for Reply {
        fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
            assert!(request.url.ends_with("/responses"), "{}", request.url);
            let body = crate::json::parse(request.body.as_deref().expect("body")).expect("json");
            assert_eq!(body.get("store").and_then(Json::as_bool), Some(false));
            assert!(body.get("tools").and_then(Json::as_array).is_some());
            Ok(HttpResponse {
                status: self.0,
                body: self.1.to_string(),
            })
        }
    }

    fn provider() -> ProviderInfo {
        ProviderInfo {
            id: "openai".to_string(),
            kind: ProviderKind::OpenAi,
            display_name: "OpenAI".to_string(),
            api_base: "https://api.openai.com/v1".to_string(),
            auth: ProviderAuth {
                method: AuthMethod::ApiKey,
                credential_ref: "env:KEY".to_string(),
            },
            ..Default::default()
        }
    }

    #[test]
    fn probe_success_verifies_and_failure_hides_persistent() {
        let api = probe_capability(
            &provider(),
            "gpt-5.1",
            Some("secret"),
            &Reply(200, r#"{"id":"resp-1","status":"completed","output":[]}"#),
        )
        .expect("capability");
        assert!(api.supports_persistent());
        assert!(api.verified_at.is_some());
        assert!(
            probe_capability(
                &provider(),
                "gpt-5.1",
                Some("secret"),
                &Reply(200, r#"{"status":"failed","error":{"message":"no"}}"#),
            )
            .is_err()
        );
    }
}
