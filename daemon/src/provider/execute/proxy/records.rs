use crate::json::Json;
use crate::provider::cache::CacheMeasurement;
use crate::provider::decision_json;
use crate::provider::pricing::{self, ResolvedPricing};
use crate::provider::prompt::{self, CacheMechanism, PromptAssembly};
use crate::provider::request::ProviderAnswer;
use crate::provider::routing::RouteDecision;
use crate::provider::types::{ModelMetadata, ProviderKind};
use crate::store::payload;
use crate::store::{Direction, EventType, RecordDraft, Source, SourceKind, StoreError};
use crate::time::now_rfc3339;

use super::super::record::{build_cost_with_id, served_model};
use super::{ProxyResponse, Router, RouterError, UpstreamSuccess};

impl Router {
    pub(super) fn append_proxy_decision(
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

    #[allow(clippy::too_many_arguments)]
    pub(super) fn record_proxy_success(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        model: &ModelMetadata,
        fallback_index: u32,
        stream: bool,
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
            pricing,
        );
        let run_total = detail.run.cost.merged(tick_total);
        self.append_proxy_tick(run_id, decision, tick_seq, &cost, run_total)?;
        self.append_proxy_cache(run_id, decision, model, assembly, &answer, pricing)?;
        if fallback_index > 0 {
            self.record_fallback_served(run_id, decision, model, &answer, fallback_index)
                .map_err(|error| RouterError::new(format!("transcript store: {error}")))?;
        }
        Ok(ProxyResponse {
            content_type: if stream {
                "text/event-stream; charset=utf-8"
            } else {
                "application/json; charset=utf-8"
            },
            body,
        })
    }

    pub(super) fn append_proxy_tick(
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

    pub(super) fn proxy_pricing(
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
        let base = if decision.provider.provider.kind == ProviderKind::OpenRouter {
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
        };
        self.cache_write_pricing(decision, model, answer, base)
    }

    pub(super) fn record_proxy_error(
        &self,
        run_id: &str,
        message: &str,
    ) -> Result<(), RouterError> {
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

fn store_error(error: StoreError) -> RouterError {
    RouterError::new(format!("transcript store: {error}"))
}
