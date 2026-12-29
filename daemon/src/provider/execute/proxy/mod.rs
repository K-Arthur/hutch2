use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::json::Json;
use crate::provider::deepseek;
use crate::provider::prompt::{self, PromptAssembly};
use crate::provider::routing::{self, PinnedRoute, RouteDecision};
use crate::provider::types::{ModelMetadata, ProviderKind};

use super::{Router, RouterError, attempt_models, redact_error};

mod answer;
mod attempt;
mod condense;
mod context;
mod layers;
mod prefix;
mod private;
mod records;
mod responses;
mod retry;
mod stream;

use answer::ParsedProxyRequest;
use context::{ContextBody, proxy_chat_compatible};

fn validate_private_request(
    request: &mut crate::provider::RunRequest,
    persistent: bool,
) -> Result<(), RouterError> {
    if persistent {
        return Err(RouterError::new(
            "private_persistent_not_supported: private runs cannot use Persistent mode",
        ));
    }
    request.private = true;
    if !request.memory.is_empty() {
        return Err(RouterError::new(
            "a private run request carried a memory layer; refusing to send it",
        ));
    }
    Ok(())
}

fn resolve_proxy_effort(
    request: &mut crate::provider::RunRequest,
    decision: &RouteDecision,
    body: &Json,
) -> Result<(), RouterError> {
    let role_effort = decision
        .selected_role
        .as_ref()
        .and_then(|role| role.route.reasoning_effort.as_deref());
    let resolved = crate::provider::effort::proxy_effort_with_override(
        &decision.provider.provider,
        &decision.model,
        body,
        role_effort,
    )
    .map_err(RouterError::new)?;
    request.reasoning_effort = resolved.map(|value| value.label);
    Ok(())
}

pub struct ProxyResponse {
    pub content_type: &'static str,
    pub body: String,
}

struct UpstreamSuccess {
    answer: crate::provider::request::ProviderAnswer,
    usage_present: bool,
    body: String,
}

impl Router {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run_proxied(
        &self,
        run_id: &str,
        conversation_id: &str,
        bot_id: &str,
        pinned: Option<&PinnedRoute>,
        body: &Json,
        persistent: bool,
        cancel: Option<Arc<AtomicBool>>,
        emit: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<ProxyResponse, RouterError> {
        let layered = self.with_hutch_layers(bot_id, body, pinned.is_some())?;
        let (mut parsed, decision, private) =
            self.resolve_proxy(run_id, pinned, &layered, bot_id, persistent)?;
        self.context.set_conversation(run_id, conversation_id);
        self.ensure_proxy_provider(run_id, &decision, private, persistent)?;
        let secret = self.proxy_secret(run_id, &decision, &parsed.request.bot_id, !private)?;
        let models = attempt_models(&decision);
        let bot = parsed.request.bot_id.clone();
        let repaired = deepseek::complete_tool_results(&layered);
        let body = &repaired;
        let context =
            self.context_body(run_id, &bot, body, &decision, secret.as_deref(), private)?;
        let processed = self.scrubber.scrub_json(&context.body);
        self.record_prefix_mutation(run_id, &processed, &decision, &context, private)?;
        parsed = answer::parse_request(&processed, &bot).map_err(RouterError::new)?;
        if private {
            parsed.request.private = true;
        }
        let assembly = prompt::assemble(&parsed.request);
        let emitted = Cell::new(false);
        self.proxy_attempts(
            run_id,
            bot_id,
            &parsed,
            &processed,
            &decision,
            &models,
            &assembly,
            secret.as_deref(),
            private,
            persistent,
            cancel,
            &emitted,
            emit,
        )
    }

    fn context_body(
        &self,
        run_id: &str,
        bot_id: &str,
        body: &Json,
        decision: &RouteDecision,
        secret: Option<&str>,
        private: bool,
    ) -> Result<ContextBody, RouterError> {
        match self.prepare_context(run_id, bot_id, body, decision, secret, private) {
            Ok(processed) => Ok(processed),
            Err(error) => {
                if !private {
                    let _ = self.record_proxy_error(run_id, &error.message);
                }
                Err(error)
            }
        }
    }

    fn resolve_proxy(
        &self,
        run_id: &str,
        pinned: Option<&PinnedRoute>,
        body: &Json,
        bot_id: &str,
        persistent: bool,
    ) -> Result<(ParsedProxyRequest, RouteDecision, bool), RouterError> {
        let mut parsed = answer::parse_request(body, bot_id).map_err(RouterError::new)?;
        parsed.request.needs.persistent = persistent;
        let private = pinned.is_some();
        if private {
            validate_private_request(&mut parsed.request, persistent)?;
        }
        let config = self.load()?;
        let policy = self.policy.files();
        let decision = match pinned {
            Some(pinned) => crate::provider::pinned::resolve_pinned_route(
                &config,
                &policy,
                &self.store,
                &parsed.request,
                pinned,
            )
            .map_err(RouterError::new)?,
            None => routing::resolve_route(&config, &policy, &self.store, &parsed.request)
                .map_err(|message| {
                    RouterError::new(if persistent {
                        format!("persistent_not_supported: {message}")
                    } else {
                        message
                    })
                })?,
        };
        resolve_proxy_effort(&mut parsed.request, &decision, body)?;
        if pinned.is_none() {
            self.append_proxy_decision(run_id, &decision, &parsed.request)?;
        }
        Ok((parsed, decision, private))
    }

    fn ensure_proxy_provider(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        private: bool,
        persistent: bool,
    ) -> Result<(), RouterError> {
        if persistent {
            if decision.provider.provider.kind != ProviderKind::OpenAi {
                let message = format!(
                    "persistent_not_supported: provider {} ({}) does not offer a Responses API route",
                    decision.provider.provider.id,
                    decision.provider.provider.kind.as_str()
                );
                if !private {
                    self.record_proxy_error(run_id, &message)?;
                }
                return Err(RouterError::new(message));
            }
            if decision.zdr {
                let message =
                    "persistent_not_supported: Persistent mode cannot run with ZDR".to_string();
                if !private {
                    self.record_proxy_error(run_id, &message)?;
                }
                return Err(RouterError::new(message));
            }
            if let Err(reason) = decision.model.persistent_reason() {
                let message = format!(
                    "persistent_not_supported: model {} cannot run persistently: {reason}",
                    decision.model.id
                );
                if !private {
                    self.record_proxy_error(run_id, &message)?;
                }
                return Err(RouterError::new(message));
            }
            return Ok(());
        }
        let protocol =
            crate::provider::definition::for_provider(&decision.provider.provider).protocol;
        if proxy_chat_compatible(protocol) {
            return Ok(());
        }
        let message = format!(
            "the ACP proxy forwards OpenAI chat-completions; provider {} uses {} which needs message translation this slice does not provide",
            decision.provider.provider.id,
            protocol.as_str()
        );
        if !private {
            self.record_proxy_error(run_id, &message)?;
        }
        Err(RouterError::new(message))
    }

    #[allow(clippy::too_many_arguments)]
    fn proxy_attempts(
        &self,
        run_id: &str,
        bot_id: &str,
        parsed: &ParsedProxyRequest,
        body: &Json,
        decision: &RouteDecision,
        models: &[ModelMetadata],
        assembly: &PromptAssembly,
        secret: Option<&str>,
        private: bool,
        persistent: bool,
        cancel: Option<Arc<AtomicBool>>,
        emitted: &Cell<bool>,
        emit: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<ProxyResponse, RouterError> {
        for (index, model) in models.iter().enumerate() {
            match self.proxy_attempt_model(
                run_id,
                decision,
                model,
                parsed.stream,
                body,
                secret,
                parsed.request.max_tokens,
                persistent,
                cancel.clone(),
                emitted,
                emit,
            ) {
                Ok(upstream) => {
                    return self.proxy_success(
                        run_id, bot_id, parsed, decision, model, index, assembly, upstream, secret,
                        private,
                    );
                }
                Err(error) => {
                    self.handle_attempt_error(
                        run_id, decision, model, models, index, secret, private, emitted, error,
                    )?;
                }
            }
        }
        let message = "proxied provider route produced no attempts".to_string();
        if !private {
            self.record_proxy_error(run_id, &message)?;
        }
        Err(RouterError::new(message))
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_attempt_error(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        model: &ModelMetadata,
        models: &[ModelMetadata],
        index: usize,
        secret: Option<&str>,
        private: bool,
        emitted: &Cell<bool>,
        error: crate::provider::request::AttemptError,
    ) -> Result<(), RouterError> {
        let error = redact_error(error, secret);
        if emitted.get() {
            if !private {
                let _ = self.record_proxy_error(run_id, &error.message);
            }
            return Err(RouterError::new(error.message));
        }
        if self.should_fallback(decision, &error, index, models.len()) {
            return self
                .record_fallback(
                    run_id,
                    decision,
                    model,
                    &models[index + 1].id,
                    index as u32 + 1,
                    &error,
                )
                .map(|_| ());
        }
        if !private {
            self.record_proxy_error(run_id, &error.message)?;
        }
        Err(RouterError::new(error.message))
    }

    #[allow(clippy::too_many_arguments)]
    fn proxy_success(
        &self,
        run_id: &str,
        bot_id: &str,
        parsed: &ParsedProxyRequest,
        decision: &RouteDecision,
        model: &ModelMetadata,
        index: usize,
        assembly: &PromptAssembly,
        upstream: UpstreamSuccess,
        secret: Option<&str>,
        private: bool,
    ) -> Result<ProxyResponse, RouterError> {
        if !private {
            return self.record_proxy_success(
                run_id,
                decision,
                model,
                index as u32,
                parsed.stream,
                assembly,
                upstream,
                secret,
            );
        }
        let pricing = self.proxy_pricing(
            decision,
            model,
            &upstream.answer,
            upstream.usage_present,
            secret,
        );
        self.record_private_success(
            run_id,
            bot_id,
            decision,
            model,
            upstream,
            pricing,
            parsed.stream,
        )
    }

    fn proxy_secret(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        bot_id: &str,
        record: bool,
    ) -> Result<Option<String>, RouterError> {
        match self.secret_for(&decision.provider, bot_id) {
            Ok(secret) => Ok(secret),
            Err(error) => {
                if record {
                    self.record_proxy_error(run_id, &error.message)?;
                }
                Err(error)
            }
        }
    }
}
