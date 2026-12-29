use std::cell::Cell;

use crate::json::Json;
use crate::provider::deepseek::{self, CompletionContext};
use crate::provider::effort;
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
        let (upstream, _capabilities) = chat_upstream_body(
            provider,
            decision,
            model,
            body,
            stream,
            requested_max_tokens,
        )?;
        let (_upstream, response) = self.send_with_retry(
            run_id, provider, model, upstream, stream, secret, emitted, emit,
        )?;
        if !(200..300).contains(&response.status) {
            return Err(request::http_error(response.status, &response.body));
        }
        let parsed_answer =
            answer::parse_answer(provider, &response.body).map_err(|message| AttemptError {
                trigger: Some(FallbackTrigger::Outage),
                billing: false,
                message,
                retry_after_seconds: None,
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

    #[allow(clippy::too_many_arguments)]
    fn send_with_retry(
        &self,
        run_id: &str,
        provider: &crate::provider::types::ProviderInfo,
        model: &ModelMetadata,
        upstream: Json,
        stream: bool,
        secret: Option<&str>,
        emitted: &Cell<bool>,
        emit: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(Json, crate::provider::HttpResponse), AttemptError> {
        let response =
            self.send_proxy_chat(provider, &upstream, stream, secret, run_id, emitted, emit)?;
        let retry = !(200..300).contains(&response.status)
            && effort::rejects_parallel(response.status, &response.body)
            && upstream.get("parallel_tool_calls").and_then(Json::as_bool) != Some(false)
            && (!stream || !emitted.get());
        if !retry {
            return Ok((upstream, response));
        }
        self.record_parallel_degraded(run_id, provider, model);
        let retry_body = effort::serialized_retry(&upstream);
        let response =
            self.send_proxy_chat(provider, &retry_body, stream, secret, run_id, emitted, emit)?;
        Ok((retry_body, response))
    }

    #[allow(clippy::too_many_arguments)]
    fn send_proxy_chat(
        &self,
        provider: &crate::provider::types::ProviderInfo,
        body: &Json,
        stream: bool,
        secret: Option<&str>,
        run_id: &str,
        emitted: &Cell<bool>,
        emit: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<crate::provider::HttpResponse, AttemptError> {
        let request = HttpRequest {
            method: "POST".to_string(),
            url: crate::provider::metadata::join_url(&provider.api_base, "chat/completions"),
            headers: upstream_headers(
                provider,
                secret,
                &self.context.session_token(run_id),
                stream,
            ),
            body: Some(body.to_string()),
        };
        send_upstream(self.transport.as_ref(), &request, stream, emitted, emit)
    }

    fn record_parallel_degraded(
        &self,
        run_id: &str,
        provider: &crate::provider::types::ProviderInfo,
        model: &ModelMetadata,
    ) {
        let raw = Json::object(vec![
            ("event", Json::string("tool.parallel_degraded")),
            ("provider", Json::string(&provider.id)),
            ("model", Json::string(&model.id)),
            (
                "reason",
                Json::string("endpoint rejected parallel tool calls; retried serialized"),
            ),
        ]);
        let _ = self.store.append_unmapped(
            run_id,
            "hutch:router",
            "parallel tool calls degraded to sequential",
            raw,
        );
    }
}

fn chat_upstream_body(
    provider: &crate::provider::types::ProviderInfo,
    decision: &RouteDecision,
    model: &ModelMetadata,
    body: &Json,
    stream: bool,
    requested_max_tokens: u32,
) -> Result<(Json, crate::provider::registry::ModelCapabilities), AttemptError> {
    let model_id = pricing::request_model(&model.id, decision.variant.as_deref());
    let base_max_tokens = output_ceiling(requested_max_tokens, model.max_output_tokens);
    let role_effort = decision
        .selected_role
        .as_ref()
        .and_then(|role| role.route.reasoning_effort.as_deref());
    let resolved = effort::proxy_effort_with_override(provider, model, body, role_effort)
        .map_err(AttemptError::other)?;
    let effort = resolved.as_ref();
    let max_tokens = if deepseek::is_deepseek_route(&provider.id, &model.id) {
        effort.map_or(base_max_tokens, |value| {
            deepseek::output_ceiling(
                base_max_tokens,
                model.max_output_tokens,
                value.value.headroom_tier(),
            )
        })
    } else {
        base_max_tokens
    };
    let capabilities = crate::provider::registry::model_capabilities(provider, model);
    let upstream = answer::upstream_body(
        body,
        &model_id,
        decision,
        stream,
        max_tokens,
        effort,
        &capabilities,
    )
    .map_err(AttemptError::other)?;
    Ok((upstream, capabilities))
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
        retry_after_seconds: None,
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
