use crate::json::Json;
use crate::provider::http::HttpRequest;
use crate::provider::pricing;
use crate::provider::request::{self, AttemptError, FallbackTrigger};
use crate::provider::routing::{RouteDecision, output_ceiling};
use crate::provider::types::{ModelMetadata, ProviderInfo};

use super::answer;
use super::{Router, UpstreamSuccess};

impl Router {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn proxy_attempt(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        model: &ModelMetadata,
        stream: bool,
        body: &Json,
        secret: Option<&str>,
        requested_max_tokens: u32,
    ) -> Result<UpstreamSuccess, AttemptError> {
        let model_id = pricing::request_model(&model.id, decision.variant.as_deref());
        let max_tokens = output_ceiling(requested_max_tokens, model.max_output_tokens);
        let upstream = answer::upstream_body(body, &model_id, decision, stream, max_tokens)
            .map_err(AttemptError::other)?;
        let provider = &decision.provider.provider;
        let request = HttpRequest {
            method: "POST".to_string(),
            url: crate::provider::metadata::join_url(&provider.api_base, "chat/completions"),
            headers: upstream_headers(provider, secret, run_id, stream),
            body: Some(upstream.to_string()),
        };
        let response = self
            .transport
            .send(&request)
            .map_err(|message| AttemptError {
                trigger: Some(FallbackTrigger::Outage),
                billing: false,
                message,
            })?;
        if !(200..300).contains(&response.status) {
            return Err(request::http_error(response.status, &response.body));
        }
        let parsed_answer =
            answer::parse_answer(provider, &response.body).map_err(|message| AttemptError {
                trigger: Some(FallbackTrigger::Outage),
                billing: false,
                message,
            })?;
        Ok(UpstreamSuccess {
            answer: parsed_answer.answer,
            usage_present: parsed_answer.usage_present,
            body: response.body,
        })
    }
}

fn upstream_headers(
    provider: &ProviderInfo,
    secret: Option<&str>,
    run_id: &str,
    stream: bool,
) -> Vec<(String, String)> {
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    for (name, value) in crate::provider::metadata::auth_headers(provider, secret) {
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
    headers
}
