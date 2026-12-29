use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::json::Json;
use crate::policy::config::PolicyFiles;
use crate::policy::snapshot::PolicySnapshot;
use crate::store::{EventType, RecordDraft, Source, Store};
use crate::time::{now_rfc3339, unix_millis};

use super::config_cache::ConfigCache;
use super::context::ContextMemory;
use super::credentials::CredentialStore;
use super::decision::decision_json;
use super::http::HttpTransport;
use super::metadata;
use super::pricing::{self, ResolvedPricing};
use super::request::{AttemptError, ProviderAnswer};
use super::routing::{self, RouteDecision, RunRequest};
use super::store_config::LoadedConfig;
use super::types::{ModelMetadata, ProviderRecord};

mod cache_write;
mod checker;
mod checker_support;
mod construct;
mod direct;
mod models;
mod proxy;
mod record;
pub use checker::{IntentCheckCall, IntentCheckOutcome, IntentCheckVote, IntentVote};
pub use checker_support::CHECKER_CRITERIA;
pub use proxy::ProxyResponse;

static RUN_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug)]
pub struct RouterError {
    pub message: String,
}

impl RouterError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for RouterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for RouterError {}

mod outcome;
pub use outcome::RunOutcome;

pub struct Router {
    app_data: PathBuf,
    store: Arc<Store>,
    transport: Arc<dyn HttpTransport>,
    credentials: Arc<dyn CredentialStore>,
    scrubber: crate::scrub::SecretScrubber,
    context: ContextMemory,
    policy: Arc<PolicySnapshot>,
    config_cache: ConfigCache,
    responses: crate::provider::responses::chain::ChainStore,
}

impl Router {
    /// The OpenAI-compatible model list for the proxy's `/v1/models` route.
    pub fn models_json(&self) -> Result<Json, RouterError> {
        let config = self.load()?;
        Ok(models::list(&config))
    }

    pub fn route(&self, request: &RunRequest) -> Result<RouteDecision, RouterError> {
        let config = self.load()?;
        let policy = self.policy.files();
        routing::resolve_route(&config, &policy, &self.store, request).map_err(RouterError::new)
    }

    pub fn run_task(&self, request: RunRequest) -> Result<RunOutcome, RouterError> {
        let policy = self.policy.files();
        self.run_task_with_policy(request, &policy)
    }

    pub fn run_task_with_policy(
        &self,
        request: RunRequest,
        policy: &PolicyFiles,
    ) -> Result<RunOutcome, RouterError> {
        if request.private {
            return Err(RouterError::new(
                "private_not_supported: direct provider runs save a transcript",
            ));
        }
        let config = self.load()?;
        let mut request = self.resolve_request(request)?;
        let decision = routing::resolve_route(&config, policy, &self.store, &request)
            .map_err(RouterError::new)?;
        crate::provider::multimodal::validate_request_blocks(&request).map_err(RouterError::new)?;
        if request.reasoning_effort.is_none()
            && let Some(role) = &decision.selected_role
            && let Some(raw) = &role.route.reasoning_effort
        {
            request.reasoning_effort = Some(raw.clone());
        }
        let effective =
            super::effort::resolve_effort(&decision.provider.provider, &decision.model, &request)
                .map_err(RouterError::new)?;
        request.reasoning_effort = effective.map(|value| value.label);
        let run_id = self.mint_run_id();
        let occurred_at = now_rfc3339();
        self.start_run(&run_id, &decision, &request, &occurred_at)?;
        let secret = match self.secret_for(&decision.provider, &request.bot_id) {
            Ok(secret) => secret,
            Err(error) => {
                self.fail_run(&run_id, &error.message)?;
                return Err(error);
            }
        };
        self.run_provider_attempts(&run_id, &decision, &request, secret.as_deref())
    }

    fn run_provider_attempts(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        request: &RunRequest,
        secret: Option<&str>,
    ) -> Result<RunOutcome, RouterError> {
        let models = attempt_models(decision);
        let mut last_error = None;
        for (index, model) in models.iter().enumerate() {
            let outcome = self.attempt_with_silent_retries(
                run_id,
                decision,
                model,
                request,
                secret,
                index as u32,
            );
            match outcome {
                Ok(outcome) => return Ok(outcome),
                Err(error) => {
                    last_error = Some((error.clone(), model.id.clone(), index));
                    if !self.should_fallback(decision, &error, index, models.len()) {
                        break;
                    }
                    self.record_fallback(
                        run_id,
                        decision,
                        model,
                        &models[index + 1].id,
                        index as u32 + 1,
                        &error,
                    )?;
                }
            }
        }
        let message = last_error
            .map(|(error, _, _)| error.message)
            .unwrap_or_else(|| "provider router produced no attempts".to_string());
        self.fail_run(run_id, &message)?;
        Err(RouterError::new(message))
    }

    fn load(&self) -> Result<Arc<LoadedConfig>, RouterError> {
        self.config_cache
            .loaded(&self.app_data)
            .map_err(RouterError::new)
    }

    fn resolve_request(&self, mut request: RunRequest) -> Result<RunRequest, RouterError> {
        if request.private {
            request.memory.clear();
        }
        if let Some(handoff) = &request.handoff {
            request.bot_id = handoff.to_bot.clone();
            request.volatile_context = handoff.entries();
        }
        let bot = crate::bots::config::load_optional(&self.app_data, &request.bot_id)
            .map_err(RouterError::new)?;
        if let Some(bot) = bot {
            if request.system.is_empty() {
                request.system = bot.persona;
            }
            if request.memory.is_empty() && !request.private {
                request.memory = crate::bots::memory::load(&self.app_data, &request.bot_id)
                    .map_err(RouterError::new)?;
            }
        }
        if request.skills.is_empty() {
            request.skills =
                crate::skills::layer_for_bot(&self.app_data, &self.store, &request.bot_id)
                    .map_err(RouterError::new)?;
        }
        Ok(request)
    }

    fn mint_run_id(&self) -> String {
        loop {
            let counter = RUN_COUNTER.fetch_add(1, Ordering::SeqCst);
            let run_id = format!("run-router-{}-{counter}", unix_millis());
            if self.store.run(&run_id).ok().flatten().is_none() {
                return run_id;
            }
        }
    }

    fn start_run(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        request: &RunRequest,
        occurred_at: &str,
    ) -> Result<(), RouterError> {
        self.store
            .start_run_routed(
                crate::store::RunStart {
                    run_id: run_id.to_string(),
                    session_id: None,
                    prompt: request.prompt.clone(),
                    bot_id: request.bot_id.clone(),
                    backend: "provider_router".to_string(),
                    provider: decision.provider.provider.id.clone(),
                    model: decision.model.id.clone(),
                    routing_chain: decision.fallback_chain.clone(),
                    routing_index: 0,
                    turn: 1,
                    occurred_at: occurred_at.to_string(),
                },
                decision.variant.as_deref(),
            )
            .map_err(|error| RouterError::new(format!("transcript store: {error}")))?;
        let raw = decision_json(decision, request);
        self.store
            .append(RecordDraft::new(
                EventType::RoutingDecision,
                run_id,
                occurred_at,
                Source::hutch("hutch:router"),
                raw,
            ))
            .map_err(|error| RouterError::new(format!("transcript store: {error}")))?;
        if let Some(handoff) = &request.handoff {
            self.store
                .append_unmapped(
                    run_id,
                    "hutch:handoff",
                    "job-chat hand-off",
                    handoff.to_json(),
                )
                .map_err(|error| RouterError::new(format!("transcript store: {error}")))?;
        }
        Ok(())
    }

    pub(super) fn secret_for(
        &self,
        provider: &ProviderRecord,
        bot_id: &str,
    ) -> Result<Option<String>, RouterError> {
        let key_ref = provider.bot_key(bot_id).map(|key| key.key_ref.as_str());
        let result = match provider.bot_key(bot_id) {
            Some(key) => self
                .credentials
                .provider_key_resolve(&key.key_ref)
                .map(Some),
            None => super::auth::resolve_provider_secret(
                &self.app_data,
                &provider.provider,
                self.credentials.as_ref(),
            ),
        };
        match result {
            Ok(secret) => Ok(secret),
            Err(error) => Err(RouterError::new(auth_error(
                &provider.provider.id,
                bot_id,
                key_ref,
                &error,
            ))),
        }
    }

    fn resolve_pricing(
        &self,
        decision: &RouteDecision,
        model: &ModelMetadata,
        answer: &ProviderAnswer,
    ) -> ResolvedPricing {
        let cached = answer.cached_input_tokens.unwrap_or(0);
        let pricing = if decision.provider.provider.kind == super::types::ProviderKind::OpenRouter {
            let Some(endpoint) = answer.serving_endpoint.as_deref() else {
                return ResolvedPricing::unknown();
            };
            let Ok(rates) = metadata::fetch_openrouter_endpoint_rates(
                &decision.provider.provider,
                &model.id,
                self.transport.as_ref(),
                self.credentials.as_ref(),
            ) else {
                return ResolvedPricing::unknown();
            };
            pricing::endpoint_pricing(&rates, endpoint, answer.service_tier.as_deref(), cached)
        } else {
            pricing::model_pricing(model, cached)
        };
        self.cache_write_pricing(decision, model, answer, pricing)
    }

    pub(super) fn cache_write_pricing(
        &self,
        decision: &RouteDecision,
        model: &ModelMetadata,
        answer: &ProviderAnswer,
        pricing: ResolvedPricing,
    ) -> ResolvedPricing {
        if decision.provider.provider.kind != super::types::ProviderKind::Anthropic {
            return pricing;
        }
        let writes = answer.cache_write_tokens.unwrap_or(0);
        if writes == 0 {
            return pricing;
        }
        let rate = metadata::fetch_cache_write_rate(
            &decision.provider.provider,
            &model.id,
            self.transport.as_ref(),
        )
        .ok()
        .flatten();
        pricing.with_cache_write(writes, rate)
    }
}

fn auth_error(provider_id: &str, bot_id: &str, key_ref: Option<&str>, error: &str) -> String {
    let slot = key_ref
        .map(|reference| format!(" (slot {reference})"))
        .unwrap_or_default();
    format!(
        "provider_auth_missing: no usable API key for provider {provider_id} (bot {bot_id}){slot}. Store one with `hutch-daemon setup connect-key --provider {provider_id}` or POST /v1/setup/provider/key; detail: {error}"
    )
}

pub(super) fn attempt_models(decision: &RouteDecision) -> Vec<ModelMetadata> {
    let mut models = Vec::new();
    for model_id in &decision.fallback_chain {
        if let Some(model) = decision.provider.model(model_id) {
            models.push(model.clone());
        }
    }
    if models.is_empty() {
        models.push(decision.model.clone());
    }
    models
}

pub(super) fn redact_error(mut error: AttemptError, secret: Option<&str>) -> AttemptError {
    if let Some(secret) = secret
        && !secret.is_empty()
    {
        error.message = error.message.replace(secret, "[redacted]");
    }
    error
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::request::FallbackTrigger;

    #[test]
    fn redaction_removes_a_secret_from_an_error() {
        let error = AttemptError {
            trigger: Some(FallbackTrigger::Outage),
            billing: false,
            message: "failed with sk-secret".to_string(),
            retry_after_seconds: None,
        };
        let redacted = redact_error(error, Some("sk-secret"));
        assert_eq!(redacted.message, "failed with [redacted]");
    }
}
