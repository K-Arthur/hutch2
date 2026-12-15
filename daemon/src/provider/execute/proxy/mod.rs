use crate::json::Json;
use crate::policy::config::PolicyFiles;
use crate::provider::cache::CacheMeasurement;
use crate::provider::decision_json;
use crate::provider::http::HttpRequest;
use crate::provider::pricing::{self, ResolvedPricing};
use crate::provider::prompt::{self, CacheMechanism, PromptAssembly};
use crate::provider::request::{self, AttemptError, FallbackTrigger, ProviderAnswer};
use crate::provider::routing::{self, RouteDecision};
use crate::provider::types::{ModelMetadata, ProviderKind};
use crate::store::payload;
use crate::store::{Direction, EventType, RecordDraft, Source, SourceKind, StoreError};
use crate::time::now_rfc3339;

use super::record::{build_cost_with_id, served_model};
use super::{Router, RouterError, attempt_models, redact_error};

mod answer;

use answer::ParsedProxyRequest;

pub struct ProxyResponse {
    pub content_type: &'static str,
    pub body: String,
}

struct UpstreamSuccess {
    answer: ProviderAnswer,
    usage_present: bool,
    body: String,
}

impl Router {
    pub(crate) fn run_proxied(
        &self,
        run_id: &str,
        bot_id: &str,
        body: &Json,
    ) -> Result<ProxyResponse, RouterError> {
        let parsed = answer::parse_request(body, bot_id).map_err(RouterError::new)?;
        let config = self.load()?;
        let policy = PolicyFiles::load(&self.app_data);
        let decision = routing::resolve_route(&config, &policy, &self.store, &parsed.request)
            .map_err(RouterError::new)?;
        self.append_proxy_decision(run_id, &decision, &parsed.request)?;
        if decision.provider.provider.kind == ProviderKind::Anthropic {
            let message = "the ACP proxy forwards OpenAI chat-completions; Anthropic routes need message translation this slice does not provide".to_string();
            self.record_proxy_error(run_id, &message)?;
            return Err(RouterError::new(message));
        }
        let secret = self.proxy_secret(run_id, &decision, &parsed.request.bot_id)?;
        let models = attempt_models(&decision);
        let assembly = prompt::assemble(&parsed.request);
        for (index, model) in models.iter().enumerate() {
            match self.proxy_attempt(&decision, model, &parsed, body, secret.as_deref()) {
                Ok(upstream) => {
                    return self.record_proxy_success(
                        run_id,
                        &decision,
                        model,
                        index as u32,
                        &parsed,
                        &assembly,
                        upstream,
                        secret.as_deref(),
                    );
                }
                Err(error) => {
                    let error = redact_error(error, secret.as_deref());
                    if self.should_fallback(&decision, &error, index, models.len()) {
                        self.record_fallback(
                            run_id,
                            &decision,
                            model,
                            &models[index + 1].id,
                            index as u32 + 1,
                            &error,
                        )?;
                        continue;
                    }
                    self.record_proxy_error(run_id, &error.message)?;
                    return Err(RouterError::new(error.message));
                }
            }
        }
        let message = "proxied provider route produced no attempts".to_string();
        self.record_proxy_error(run_id, &message)?;
        Err(RouterError::new(message))
    }

    fn proxy_secret(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        bot_id: &str,
    ) -> Result<Option<String>, RouterError> {
        match self.secret_for(&decision.provider, bot_id) {
            Ok(secret) => Ok(secret),
            Err(error) => {
                self.record_proxy_error(run_id, &error.message)?;
                Err(error)
            }
        }
    }

    fn append_proxy_decision(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        request: &crate::provider::RunRequest,
    ) -> Result<(), RouterError> {
        let raw = decision_json(decision, request);
        self.store
            .append(RecordDraft::new(
                EventType::RoutingDecision,
                run_id,
                now_rfc3339(),
                Source::hutch("hutch:router"),
                raw,
            ))
            .map_err(store_error)?;
        Ok(())
    }

    fn proxy_attempt(
        &self,
        decision: &RouteDecision,
        model: &ModelMetadata,
        parsed: &ParsedProxyRequest,
        body: &Json,
        secret: Option<&str>,
    ) -> Result<UpstreamSuccess, AttemptError> {
        let model_id = pricing::request_model(&model.id, decision.variant.as_deref());
        let upstream = answer::upstream_body(body, &model_id, decision, parsed.stream)
            .map_err(AttemptError::other)?;
        let provider = &decision.provider.provider;
        let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
        for (name, value) in metadata_headers(provider, secret) {
            if !name.eq_ignore_ascii_case("accept") {
                headers.push((name, value));
            }
        }
        headers.push((
            "Accept".to_string(),
            if parsed.stream {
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

    #[allow(clippy::too_many_arguments)]
    fn record_proxy_success(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        model: &ModelMetadata,
        fallback_index: u32,
        parsed: &ParsedProxyRequest,
        assembly: &PromptAssembly,
        upstream: UpstreamSuccess,
        secret: Option<&str>,
    ) -> Result<ProxyResponse, RouterError> {
        let UpstreamSuccess {
            answer,
            usage_present,
            body,
        } = upstream;
        let pricing = self.proxy_pricing(decision, model, &answer, usage_present, secret);
        let detail = self
            .store
            .run(run_id)
            .map_err(store_error)?
            .ok_or_else(|| {
                RouterError::new(format!("transcript store: run {run_id} has not started"))
            })?;
        let tick_seq = detail
            .events
            .iter()
            .filter(|event| event.get("type").and_then(Json::as_str) == Some("budget.tick"))
            .count() as u64
            + 1;
        let (cost, _cost_json, tick_total) = build_cost_with_id(
            format!("cost-{run_id}-proxy-{tick_seq}"),
            decision,
            model,
            &answer,
            pricing.unit_prices,
        );
        let run_total = detail.run.cost.merged(tick_total);
        self.append_proxy_tick(run_id, decision, tick_seq, &cost, run_total)?;
        self.append_proxy_cache(run_id, decision, model, assembly, &answer, pricing)?;
        if fallback_index > 0 {
            self.record_fallback_served(run_id, decision, model, &answer, fallback_index)
                .map_err(|error| RouterError::new(format!("transcript store: {error}")))?;
        }
        Ok(ProxyResponse {
            content_type: if parsed.stream {
                "text/event-stream; charset=utf-8"
            } else {
                "application/json; charset=utf-8"
            },
            body,
        })
    }

    fn append_proxy_tick(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        tick_seq: u64,
        cost: &crate::store::CostInput,
        run_total: crate::store::Total,
    ) -> Result<(), RouterError> {
        let (payload, _) = payload::budget_tick(cost, run_total.spent_usd(), run_total.spent_usd());
        self.store
            .append(RecordDraft::new(
                EventType::BudgetTick,
                run_id,
                now_rfc3339(),
                Source {
                    kind: SourceKind::Provider,
                    reference: decision.provider.provider.id.clone(),
                    seq: Some(tick_seq),
                    direction: Some(Direction::In),
                },
                payload,
            ))
            .map_err(store_error)?;
        Ok(())
    }

    fn append_proxy_cache(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        model: &ModelMetadata,
        assembly: &PromptAssembly,
        answer: &ProviderAnswer,
        pricing: ResolvedPricing,
    ) -> Result<(), RouterError> {
        let served = served_model(model, answer);
        let mechanism: CacheMechanism =
            prompt::cache_mechanism(decision.provider.provider.kind, model);
        let measurement = CacheMeasurement {
            provider: &decision.provider.provider.id,
            model: &served,
            generation_id: answer.generation_id.as_deref(),
            serving_endpoint: answer.serving_endpoint.as_deref(),
            mechanism,
            assembly,
            answer,
            pricing,
        };
        self.store
            .append(RecordDraft::new(
                EventType::CacheMeasurement,
                run_id,
                now_rfc3339(),
                Source::hutch("hutch:router"),
                measurement.to_json(),
            ))
            .map_err(store_error)?;
        Ok(())
    }

    fn proxy_pricing(
        &self,
        decision: &RouteDecision,
        model: &ModelMetadata,
        answer: &ProviderAnswer,
        usage_present: bool,
        secret: Option<&str>,
    ) -> ResolvedPricing {
        if !usage_present {
            return ResolvedPricing::unknown();
        }
        let cached = answer.cached_input_tokens.unwrap_or(0);
        if decision.provider.provider.kind == ProviderKind::OpenRouter {
            let Some(endpoint) = answer.serving_endpoint.as_deref() else {
                return ResolvedPricing::unknown();
            };
            let Ok(rates) = crate::provider::metadata::fetch_openrouter_endpoint_rates_with_secret(
                &decision.provider.provider,
                &model.id,
                secret,
                self.transport.as_ref(),
            ) else {
                return ResolvedPricing::unknown();
            };
            pricing::endpoint_pricing(&rates, endpoint, answer.service_tier.as_deref(), cached)
        } else {
            pricing::model_pricing(model, cached)
        }
    }

    fn record_proxy_error(&self, run_id: &str, message: &str) -> Result<(), RouterError> {
        self.store
            .append_unmapped(
                run_id,
                "hutch:router",
                "proxied provider request failed",
                Json::object(vec![
                    ("event", Json::string("error")),
                    ("reason", Json::string(message)),
                ]),
            )
            .map_err(store_error)?;
        Ok(())
    }
}

fn metadata_headers(
    provider: &crate::provider::ProviderInfo,
    secret: Option<&str>,
) -> Vec<(String, String)> {
    crate::provider::metadata::auth_headers(provider, secret)
}

fn store_error(error: StoreError) -> RouterError {
    RouterError::new(format!("transcript store: {error}"))
}
