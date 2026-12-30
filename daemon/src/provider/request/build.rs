//! Provider request construction and error mapping for the direct router.

use super::super::effort;
use super::super::multimodal;
use super::super::pricing;
use super::super::prompt::{self, PromptAssembly};
use super::super::request_body;
use super::super::routing::{EffectiveRouting, RunRequest, output_ceiling};
use super::super::types::{ModelMetadata, ProviderInfo};
use super::{AttemptError, FallbackTrigger, ProviderAnswer, parse_answer};
use crate::provider::deepseek;

pub fn build_request(
    provider: &ProviderInfo,
    model: &ModelMetadata,
    request: &RunRequest,
    variant: Option<&str>,
    routing: &EffectiveRouting,
    secret: Option<&str>,
    assembly: &PromptAssembly,
) -> Result<crate::provider::http::HttpRequest, String> {
    multimodal::validate_request_blocks(request)?;
    let protocol = crate::provider::definition::for_provider(provider).protocol;
    let model_id = pricing::request_model(&model.id, variant);
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    headers.extend(crate::provider::auth_header::headers(
        provider, secret, false,
    )?);
    let mechanism = prompt::cache_mechanism(provider.kind, model);
    let effective = effort::resolve_effort(provider, model, request)?;
    let max_tokens = capped_tokens(provider, model, request, effective.as_ref());
    let max_tokens = effort::output_tokens_for(model, max_tokens, effective.as_ref())?;
    let (url, body) = protocol_request(
        provider,
        model,
        request,
        routing,
        assembly,
        mechanism,
        max_tokens,
        effective.as_ref(),
        &model_id,
        protocol,
    )?;
    Ok(crate::provider::http::HttpRequest {
        method: "POST".to_string(),
        url,
        headers,
        body: Some(body.to_string()),
    })
}

fn capped_tokens(
    provider: &ProviderInfo,
    model: &ModelMetadata,
    request: &RunRequest,
    effective: Option<&effort::EffectiveEffort>,
) -> u32 {
    let max_tokens = output_ceiling(request.max_tokens, model.max_output_tokens);
    if deepseek::is_deepseek_route(&provider.id, &model.id) {
        effective.map_or(max_tokens, |value| {
            deepseek::output_ceiling(
                max_tokens,
                model.max_output_tokens,
                value.value.headroom_tier(),
            )
        })
    } else {
        max_tokens
    }
}

#[allow(clippy::too_many_arguments)]
fn protocol_request(
    provider: &ProviderInfo,
    model: &ModelMetadata,
    request: &RunRequest,
    routing: &EffectiveRouting,
    assembly: &PromptAssembly,
    mechanism: prompt::CacheMechanism,
    max_tokens: u32,
    effective: Option<&effort::EffectiveEffort>,
    model_id: &str,
    protocol: crate::provider::protocol::ProviderProtocol,
) -> Result<(String, crate::json::Json), String> {
    use crate::provider::definition::ProviderProtocol;
    if protocol == ProviderProtocol::GeminiNative {
        let id = model_id.strip_prefix("models/").unwrap_or(model_id);
        let body = crate::provider::gemini::request_body(model_id, request, assembly, max_tokens);
        let path = format!("models/{id}:generateContent");
        return Ok((
            crate::provider::metadata::join_url(&provider.api_base, &path),
            body,
        ));
    }
    let body = request_body::body(
        model_id, provider, model, request, routing, assembly, mechanism, max_tokens, effective,
        protocol,
    );
    let path = match protocol {
        ProviderProtocol::AnthropicMessages
        | ProviderProtocol::AnthropicCompatible
        | ProviderProtocol::VertexAnthropic => "messages",
        ProviderProtocol::OpenAiResponses => "responses",
        _ => "chat/completions",
    };
    Ok((
        crate::provider::metadata::join_url(&provider.api_base, path),
        body,
    ))
}

pub fn send_attempt(
    transport: &dyn crate::provider::http::HttpTransport,
    request: &crate::provider::http::HttpRequest,
    provider: &ProviderInfo,
) -> Result<ProviderAnswer, AttemptError> {
    let (response, headers) =
        transport
            .send_with_headers(request)
            .map_err(|error| AttemptError {
                trigger: Some(FallbackTrigger::Outage),
                billing: false,
                message: error,
                retry_after_seconds: None,
            })?;
    if !(200..300).contains(&response.status) {
        return Err(http_error_with_headers(
            response.status,
            &response.body,
            &headers,
        ));
    }
    parse_answer(provider, &response.body).map_err(|error| AttemptError {
        trigger: Some(FallbackTrigger::Outage),
        billing: false,
        message: error,
        retry_after_seconds: None,
    })
}

pub fn http_error(status: u16, body: &str) -> AttemptError {
    http_error_with_headers(status, body, &[])
}

pub fn http_error_with_headers(
    status: u16,
    body: &str,
    headers: &[(String, String)],
) -> AttemptError {
    let info = crate::provider::error::normalize_http_error_with_headers(status, body, headers);
    AttemptError {
        trigger: info.trigger,
        billing: info.billing,
        message: info.message,
        retry_after_seconds: info.retry_after_seconds,
    }
}
