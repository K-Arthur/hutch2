use crate::json::Json;
use crate::provider::cache::CacheMeasurement;
use crate::provider::pricing::ResolvedPricing;
use crate::provider::prompt::{CacheMechanism, PromptAssembly};
use crate::provider::request::{AttemptError, FallbackTrigger, ProviderAnswer};
use crate::provider::routing::RouteDecision;
use crate::provider::types::ModelMetadata;
use crate::store::payload::{self, CostSummary};
use crate::store::{
    CostInput, Direction, EventType, Reconciliation, RecordDraft, Source, SourceKind, Total,
    rounded_usd,
};
use crate::time::now_rfc3339;

use super::{Router, RouterError, RunOutcome};

pub(super) struct SuccessInput<'a> {
    pub run_id: &'a str,
    pub decision: &'a RouteDecision,
    pub model: &'a ModelMetadata,
    pub answer: ProviderAnswer,
    pub pricing: ResolvedPricing,
    pub index: u32,
    pub assembly: &'a PromptAssembly,
    pub mechanism: CacheMechanism,
}

impl Router {
    pub(super) fn record_success(&self, input: SuccessInput<'_>) -> Result<RunOutcome, String> {
        let (cost, cost_json, tick_total) = build_cost(
            input.run_id,
            input.decision,
            input.model,
            &input.answer,
            input.pricing,
            input.index,
        );
        let prior = self.prior_total(input.run_id)?;
        let run_total = prior.merged(tick_total);
        self.append_tick(input.run_id, input.decision, input.index, &cost, run_total)?;
        self.record_cache_measurement(&input)?;
        self.record_cache_write_measurement(&input, &cost.cost_id)?;
        if input.index > 0 {
            self.record_fallback_served(
                input.run_id,
                input.decision,
                input.model,
                &input.answer,
                input.index,
            )?;
        }
        self.append_end(input.run_id, &input.answer.content, run_total)?;
        Ok(outcome(
            input.run_id,
            input.decision,
            input.model,
            input.answer,
            &cost_json,
            input.index,
            input.mechanism,
        ))
    }

    fn record_cache_measurement(&self, input: &SuccessInput<'_>) -> Result<(), String> {
        let served_model = served_model(input.model, &input.answer);
        let measurement = CacheMeasurement {
            provider: &input.decision.provider.provider.id,
            model: &served_model,
            generation_id: input.answer.generation_id.as_deref(),
            serving_endpoint: input.answer.serving_endpoint.as_deref(),
            mechanism: input.mechanism,
            assembly: input.assembly,
            answer: &input.answer,
            pricing: input.pricing,
        };
        self.store
            .append(RecordDraft::new(
                EventType::CacheMeasurement,
                input.run_id,
                now_rfc3339(),
                Source::hutch("hutch:router"),
                measurement.to_json(),
            ))
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    fn prior_total(&self, run_id: &str) -> Result<Total, String> {
        self.store
            .run(run_id)
            .map_err(|error| error.to_string())
            .map(|detail| detail.map(|detail| detail.run.cost).unwrap_or_default())
    }

    fn append_tick(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        index: u32,
        cost: &CostInput,
        run_total: Total,
    ) -> Result<(), String> {
        let (payload, _) = payload::budget_tick(cost, run_total.spent_usd(), run_total.spent_usd());
        self.store
            .append(RecordDraft::new(
                EventType::BudgetTick,
                run_id,
                now_rfc3339(),
                Source {
                    kind: SourceKind::Provider,
                    reference: decision.provider.provider.id.clone(),
                    seq: Some(u64::from(index) + 1),
                    direction: Some(Direction::In),
                },
                payload,
            ))
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    fn append_end(&self, run_id: &str, content: &str, run_total: Total) -> Result<(), String> {
        self.store
            .append(RecordDraft::new(
                EventType::RunEnded,
                run_id,
                now_rfc3339(),
                Source::hutch("router"),
                payload::run_ended(
                    "end_turn",
                    content,
                    if content.is_empty() { 0 } else { 1 },
                    true,
                    &now_rfc3339(),
                    CostSummary::from_total(&run_total),
                ),
            ))
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    pub(super) fn should_fallback(
        &self,
        decision: &RouteDecision,
        error: &AttemptError,
        index: usize,
        total: usize,
    ) -> bool {
        index + 1 < total
            && error.trigger.is_some_and(|trigger| {
                decision
                    .fallback_triggers
                    .iter()
                    .any(|value| value == trigger.as_str())
            })
    }

    pub(super) fn record_fallback(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        from: &ModelMetadata,
        to: &str,
        fallback_index: u32,
        error: &AttemptError,
    ) -> Result<(), RouterError> {
        let trigger = error
            .trigger
            .map(FallbackTrigger::as_str)
            .unwrap_or("other");
        let raw = Json::object(vec![
            ("reason", Json::string(&error.message)),
            ("trigger", Json::string(trigger)),
            ("fallback_index", Json::from(fallback_index)),
            ("first_choice", Json::string(&decision.model.id)),
            ("from_model", Json::string(&from.id)),
            ("to_model", Json::string(to)),
        ]);
        self.store
            .append(RecordDraft::new(
                EventType::RoutingFallback,
                run_id,
                now_rfc3339(),
                Source::hutch("hutch:router"),
                raw,
            ))
            .map_err(|error| RouterError::new(format!("transcript store: {error}")))?;
        Ok(())
    }

    pub(super) fn record_fallback_served(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        attempted: &ModelMetadata,
        answer: &ProviderAnswer,
        index: u32,
    ) -> Result<(), String> {
        let raw = Json::object(vec![
            ("fallback_index", Json::from(index)),
            ("first_choice", Json::string(&decision.model.id)),
            ("model", Json::string(&attempted.id)),
            ("served_model", Json::string(&answer.model)),
            (
                "serving_endpoint",
                Json::from(answer.serving_endpoint.clone()),
            ),
            ("generation_id", Json::from(answer.generation_id.clone())),
        ]);
        self.store
            .append(RecordDraft::new(
                EventType::RoutingFallbackServed,
                run_id,
                now_rfc3339(),
                Source::hutch("hutch:router"),
                raw,
            ))
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    pub(super) fn fail_run(&self, run_id: &str, message: &str) -> Result<(), RouterError> {
        let prior = self.prior_total(run_id).map_err(RouterError::new)?;
        self.store
            .append_unmapped(
                run_id,
                "hutch:router",
                "provider request failed",
                Json::object(vec![
                    ("event", Json::string("error")),
                    ("reason", Json::string(message)),
                ]),
            )
            .map_err(|error| RouterError::new(format!("transcript store: {error}")))?;
        self.store
            .append(RecordDraft::new(
                EventType::RunEnded,
                run_id,
                now_rfc3339(),
                Source::hutch("router"),
                payload::run_ended(
                    "error",
                    "",
                    0,
                    true,
                    &now_rfc3339(),
                    CostSummary::from_total(&prior),
                ),
            ))
            .map_err(|error| RouterError::new(format!("transcript store: {error}")))?;
        Ok(())
    }
}

fn build_cost(
    run_id: &str,
    decision: &RouteDecision,
    model: &ModelMetadata,
    answer: &ProviderAnswer,
    pricing: ResolvedPricing,
    index: u32,
) -> (CostInput, Json, Total) {
    build_cost_with_id(
        format!("cost-{run_id}-{index}"),
        decision,
        model,
        answer,
        pricing,
    )
}

pub(crate) fn build_cost_with_id(
    cost_id: String,
    decision: &RouteDecision,
    model: &ModelMetadata,
    answer: &ProviderAnswer,
    pricing: ResolvedPricing,
) -> (CostInput, Json, Total) {
    let mut cost = CostInput {
        cost_id,
        generation_id: answer.generation_id.clone(),
        serving_endpoint: answer.serving_endpoint.clone(),
        model: served_model(model, answer),
        provider: decision.provider.provider.id.clone(),
        input_tokens: answer.input_tokens,
        output_tokens: answer.output_tokens,
        cached_input_tokens: answer.cached_input_tokens.unwrap_or(0),
        cache_write_input_tokens: answer.cache_write_tokens.unwrap_or(0),
        cache_write_rate_per_token: pricing.cache_write_rate,
        total_tokens: answer.input_tokens.saturating_add(answer.output_tokens),
        unit_prices: pricing.unit_prices,
        provider_cost_usd: answer.provider_cost_usd,
        reconciliation: Reconciliation::Pending,
    };
    let (probe, tick_total) = cost.record();
    if let (Some(computed), Some(provider_cost)) = (
        probe.get("computed_usd").and_then(Json::as_f64),
        answer.provider_cost_usd,
    ) {
        cost.reconciliation = if rounded_usd(computed) == rounded_usd(provider_cost) {
            Reconciliation::Matched
        } else {
            Reconciliation::Mismatch
        };
    }
    if cost.reconciliation == Reconciliation::Pending {
        (cost, probe, tick_total)
    } else {
        let (json, total) = cost.record();
        (cost, json, total)
    }
}

pub(super) fn served_model(model: &ModelMetadata, answer: &ProviderAnswer) -> String {
    if answer.model.is_empty() {
        model.id.clone()
    } else {
        answer.model.clone()
    }
}

fn outcome(
    run_id: &str,
    decision: &RouteDecision,
    model: &ModelMetadata,
    answer: ProviderAnswer,
    cost_json: &Json,
    index: u32,
    mechanism: CacheMechanism,
) -> RunOutcome {
    let served_model = served_model(model, &answer);
    let cache_read_state = if answer.cached_input_tokens.is_some() {
        "measured"
    } else {
        "unavailable"
    };
    RunOutcome {
        run_id: run_id.to_string(),
        content: answer.content,
        provider: decision.provider.provider.id.clone(),
        requested_model: decision.model.id.clone(),
        served_model,
        serving_endpoint: answer.serving_endpoint,
        generation_id: answer.generation_id,
        input_tokens: answer.input_tokens,
        output_tokens: answer.output_tokens,
        cached_input_tokens: answer.cached_input_tokens,
        cache_read_state,
        cache_mechanism: mechanism,
        computed_usd: cost_json.get("computed_usd").and_then(Json::as_f64),
        pricing_available: cost_json
            .get("pricing_available")
            .and_then(Json::as_bool)
            .unwrap_or(false),
        provider_cost_usd: answer.provider_cost_usd,
        fallback_used: index > 0,
        fallback_index: index,
        variant: decision.variant.clone(),
        zdr: decision.zdr,
        rule_id: decision.rule_id.clone(),
        reason: decision.reason.clone(),
        tier: model.tier,
        price_source: model.pricing.source.clone(),
    }
}
