use crate::provider::http::HttpRequest;
use crate::provider::types::ProviderInfo;

pub mod answer;
pub mod chain;
pub mod probe;
pub mod request;
pub mod stream;

pub fn request_url(provider: &ProviderInfo) -> String {
    crate::provider::metadata::join_url(&provider.api_base, "responses")
}

pub fn headers(
    provider: &ProviderInfo,
    secret: Option<&str>,
    session: &str,
    stream: bool,
) -> Vec<(String, String)> {
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    for (name, value) in crate::provider::metadata::auth_headers(provider, secret) {
        if !name.eq_ignore_ascii_case("accept") {
            headers.push((name.clone(), value));
        }
    }
    headers.extend(crate::provider::directory::request_headers(
        provider, session,
    ));
    headers.push((
        "Accept".to_string(),
        if stream {
            "text/event-stream".to_string()
        } else {
            "application/json".to_string()
        },
    ));
    headers
}

pub fn http_request(
    provider: &ProviderInfo,
    secret: Option<&str>,
    session: &str,
    stream: bool,
    body: &crate::json::Json,
) -> HttpRequest {
    HttpRequest {
        method: "POST".to_string(),
        url: request_url(provider),
        headers: headers(provider, secret, session, stream),
        body: Some(body.to_string()),
    }
}
