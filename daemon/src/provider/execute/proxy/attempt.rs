use crate::json::Json;
use crate::provider::http::HttpRequest;
use crate::provider::pricing;
use crate::provider::request::{self, AttemptError, FallbackTrigger};
use crate::provider::routing::RouteDecision;
use crate::provider::types::{ModelMetadata, ProviderInfo};

use super::answer;
use super::{Router, UpstreamSuccess};

impl Router {
    pub(super) fn proxy_attempt(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        model: &ModelMetadata,
        stream: bool,
        body: &Json,
        secret: Option<&str>,
    ) -> Result<UpstreamSuccess, AttemptError> {
        let model_id = pricing::request_model(&model.id, decision.variant.as_deref());
        let upstream = answer::upstream_body(body, &model_id, decision, stream)
            .map_err(AttemptError::other)?;
        let provider = &decision.provider.provider;
        let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
        for (name, value) in metadata_headers(provider, secret) {
            if !name.eq_ignore_ascii_case("accept") {
                headers.push((name, value));
            }
        }
        headers.extend(crate::provider::directory::request_headers(
            provider, run_id,
        ));
        headers.push((
            "Accept".to_string(),
            if stream {
                "text/event-stream".to_string()
            } else {
                "application/json".to_string()
            },
        ));
        let request = HttpRequest {
            method: "POST".to_string(),
            url: crate::provider::metadata::join_url(&provider.api_base, "chat/completions"),
            headers,
            body: Some(upstream.to_string()),
        };
        let response = self
            .transport
            .send(&request)
            .map_err(|message| AttemptError {
                trigger: Some(FallbackTrigger::Outage),
                message,
            })?;
        if !(200..300).contains(&response.status) {
            return Err(request::http_error(response.status, &response.body));
        }
        let parsed_answer =
            answer::parse_answer(provider, &response.body).map_err(|message| AttemptError {
                trigger: Some(FallbackTrigger::Outage),
                message,
            })?;
        Ok(UpstreamSuccess {
            answer: parsed_answer.answer,
            usage_present: parsed_answer.usage_present,
            body: response.body,
        })
    }
}

fn metadata_headers(provider: &ProviderInfo, secret: Option<&str>) -> Vec<(String, String)> {
    crate::provider::metadata::auth_headers(provider, secret)
}
