use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::json::Json;
use crate::provider::capability::ResponsesApi;
use crate::provider::deepseek;
use crate::provider::effort;
use crate::provider::registry;
use crate::provider::request::AttemptError;
use crate::provider::responses as adapter;
use crate::provider::routing::{RouteDecision, output_ceiling};
use crate::provider::types::ModelMetadata;

use super::{Router, UpstreamSuccess};

struct AttemptFailure {
    error: AttemptError,
    used_previous: bool,
}

struct AttemptOutput {
    completed: adapter::answer::CompletedResponse,
    messages: Vec<Json>,
    store: bool,
}

struct Attempt<'a> {
    router: &'a Router,
    run_id: &'a str,
    decision: &'a RouteDecision,
    model: &'a ModelMetadata,
    api: &'a ResponsesApi,
    stream: bool,
    body: &'a Json,
    secret: Option<&'a str>,
    cancel: Option<Arc<AtomicBool>>,
    max_tokens: u32,
    effort: Option<&'a str>,
    allow_store: bool,
}

impl Attempt<'_> {
    fn execute(
        &self,
        force_stateless: bool,
        emitted: &Cell<bool>,
        emit: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<AttemptOutput, AttemptFailure> {
        let capabilities =
            registry::model_capabilities(&self.decision.provider.provider, self.model);
        let prepared = adapter::request::build_with_parallel(
            self.body,
            &self.model.id,
            &self.router.responses,
            self.run_id,
            self.api,
            self.allow_store && !force_stateless,
            self.stream,
            self.max_tokens,
            self.effort,
            Some(capabilities.supports_parallel_tool_calls),
        )
        .map_err(|error| AttemptFailure {
            error: AttemptError::other(error),
            used_previous: false,
        })?;
        let used_previous = prepared.previous_response_id.is_some();
        let provider = &self.decision.provider.provider;
        let request = adapter::http_request(
            provider,
            self.secret,
            &self.router.context.session_token(self.run_id),
            self.stream,
            &prepared.body,
        );
        let outcome = if self.stream {
            adapter::stream::send_stream(
                provider,
                self.router.transport.as_ref(),
                &request,
                self.cancel.clone(),
                emitted,
                emit,
            )
        } else {
            adapter::stream::send_json(provider, self.router.transport.as_ref(), &request)
        };
        outcome
            .map(|completed| AttemptOutput {
                completed,
                messages: prepared.messages,
                store: prepared.store,
            })
            .map_err(|error| AttemptFailure {
                error,
                used_previous,
            })
    }
}

impl Router {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn proxy_responses_attempt(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        model: &ModelMetadata,
        stream: bool,
        body: &Json,
        secret: Option<&str>,
        requested_max_tokens: u32,
        cancel: Option<Arc<AtomicBool>>,
        emitted: &Cell<bool>,
        emit: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<UpstreamSuccess, AttemptError> {
        if cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
        {
            return Err(AttemptError::other("cancelled"));
        }
        let Some(api) = model.responses_api.as_ref() else {
            return Err(AttemptError::other(
                "persistent_not_supported: model has no Responses API capability",
            ));
        };
        let provider = &decision.provider.provider;
        let base_tokens = output_ceiling(requested_max_tokens, model.max_output_tokens);
        let role_effort = decision
            .selected_role
            .as_ref()
            .and_then(|role| role.route.reasoning_effort.as_deref());
        let resolved = effort::proxy_effort_with_override(provider, model, body, role_effort)
            .map_err(AttemptError::other)?;
        let max_tokens = response_max_tokens(provider, model, base_tokens, resolved.as_ref());
        let attempt = Attempt {
            router: self,
            run_id,
            decision,
            model,
            api,
            stream,
            body,
            secret,
            cancel,
            max_tokens,
            effort: resolved.as_ref().and_then(|value| value.wire_discrete()),
            allow_store: !decision.zdr && model.persistent_store_allowed(),
        };
        self.responses_loop(&attempt, run_id, model, emitted, emit)
    }

    fn responses_loop(
        &self,
        attempt: &Attempt<'_>,
        run_id: &str,
        model: &ModelMetadata,
        emitted: &Cell<bool>,
        emit: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<UpstreamSuccess, AttemptError> {
        let mut stateless_retry = false;
        loop {
            match attempt.execute(stateless_retry, emitted, emit) {
                Ok(output) => {
                    return self.finish_attempt(run_id, model, attempt.stream, output);
                }
                Err(failure) => {
                    self.responses.reset(run_id);
                    if !stateless_retry
                        && failure.used_previous
                        && !emitted.get()
                        && previous_response_missing(&failure.error.message)
                    {
                        stateless_retry = true;
                        continue;
                    }
                    return Err(failure.error);
                }
            }
        }
    }

    fn finish_attempt(
        &self,
        run_id: &str,
        model: &ModelMetadata,
        stream: bool,
        output: AttemptOutput,
    ) -> Result<UpstreamSuccess, AttemptError> {
        let response_id = output.completed.answer.generation_id.clone();
        self.responses.complete(
            run_id,
            &model.id,
            &output.messages,
            response_id.as_deref(),
            output.store,
        );
        let translated = if stream {
            String::new()
        } else {
            adapter::answer::chat_completion_json(&output.completed.answer).to_string()
        };
        Ok(UpstreamSuccess {
            answer: output.completed.answer,
            usage_present: output.completed.usage_present,
            body: translated,
        })
    }
}

fn response_max_tokens(
    provider: &crate::provider::types::ProviderInfo,
    model: &ModelMetadata,
    base_tokens: u32,
    resolved: Option<&effort::EffectiveEffort>,
) -> u32 {
    if !deepseek::is_deepseek_route(&provider.id, &model.id) {
        return base_tokens;
    }
    resolved.map_or(base_tokens, |value| {
        deepseek::output_ceiling(
            base_tokens,
            model.max_output_tokens,
            value.value.headroom_tier(),
        )
    })
}

fn previous_response_missing(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("previous_response_not_found")
        || (lower.contains("previous response")
            && (lower.contains("not found") || lower.contains("expired")))
}
