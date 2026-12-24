use std::cell::Cell;

use crate::json::Json;
use crate::provider::deepseek::{self, CompletionContext};
use crate::provider::http::HttpRequest;
use crate::provider::pricing;
use crate::provider::request::{self, AttemptError, FallbackTrigger};
use crate::provider::routing::{RouteDecision, output_ceiling};
use crate::provider::types::{ModelMetadata, ProviderInfo};

use super::answer;
use super::stream::StreamForwarder;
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
        persistent: bool,
        cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
        emitted: &Cell<bool>,
        emit: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<UpstreamSuccess, AttemptError> {
        if persistent {
            return self.proxy_responses_attempt(
                run_id,
                decision,
                model,
                stream,
                body,
                secret,
                requested_max_tokens,
                cancel,
                emitted,
                emit,
            );
        }
        self.proxy_chat_attempt(
            run_id,
            decision,
            model,
            stream,
            body,
            secret,
            requested_max_tokens,
            emitted,
            emit,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn proxy_chat_attempt(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        model: &ModelMetadata,
        stream: bool,
        body: &Json,
        secret: Option<&str>,
        requested_max_tokens: u32,
        emitted: &Cell<bool>,
        emit: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<UpstreamSuccess, AttemptError> {
        let provider = &decision.provider.provider;
        let model_id = pricing::request_model(&model.id, decision.variant.as_deref());
        let base_max_tokens = output_ceiling(requested_max_tokens, model.max_output_tokens);
        let effort = deepseek::proxy_effort(&provider.id, &model.id, body);
        let max_tokens = effort.map_or(base_max_tokens, |value| {
            deepseek::output_ceiling(base_max_tokens, model.max_output_tokens, value)
        });
        let upstream = answer::upstream_body(body, &model_id, decision, stream, max_tokens, effort)
            .map_err(AttemptError::other)?;
        let request = HttpRequest {
            method: "POST".to_string(),
            url: crate::provider::metadata::join_url(&provider.api_base, "chat/completions"),
            headers: upstream_headers(
                provider,
                secret,
                &self.context.session_token(run_id),
                stream,
            ),
            body: Some(upstream.to_string()),
        };
        let response = send_upstream(self.transport.as_ref(), &request, stream, emitted, emit)?;
        if !(200..300).contains(&response.status) {
            return Err(request::http_error(response.status, &response.body));
        }
        let parsed_answer =
            answer::parse_answer(provider, &response.body).map_err(|message| AttemptError {
                trigger: Some(FallbackTrigger::Outage),
                billing: false,
                message,
            })?;
        let context = CompletionContext::from_body(body);
        if let Some(kind) = deepseek::detect_silent(&parsed_answer.answer, &context) {
            return Err(deepseek::silent_attempt_error(kind));
        }
        Ok(UpstreamSuccess {
            answer: parsed_answer.answer,
            usage_present: parsed_answer.usage_present,
            body: response.body,
        })
    }
}

fn send_upstream(
    transport: &dyn crate::provider::HttpTransport,
    request: &HttpRequest,
    stream: bool,
    emitted: &Cell<bool>,
    emit: &mut dyn FnMut(&[u8]) -> Result<(), String>,
) -> Result<crate::provider::HttpResponse, AttemptError> {
    let outage = |message: String| AttemptError {
        trigger: Some(FallbackTrigger::Outage),
        billing: false,
        message,
    };
    if !stream {
        return transport.send(request).map_err(outage);
    }
    let mut forwarder = StreamForwarder::new(emit, emitted);
    let outcome = {
        let mut on_event = |status: Option<u16>, bytes: &[u8]| {
            forwarder.on_event(status, bytes);
        };
        transport.send_stream(request, &mut on_event)
    };
    if let Some(error) = forwarder.take_error() {
        return Err(AttemptError::other(error));
    }
    outcome.map_err(outage)
}

fn upstream_headers(
    provider: &ProviderInfo,
    secret: Option<&str>,
    session: &str,
    stream: bool,
) -> Vec<(String, String)> {
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    for (name, value) in crate::provider::metadata::auth_headers(provider, secret) {
        if !name.eq_ignore_ascii_case("accept") {
            headers.push((name, value));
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
