use crate::json::Json;
use crate::provider::request::{AttemptError, FallbackTrigger, ProviderAnswer};
use crate::provider::routing::RouteDecision;
use crate::provider::types::ModelMetadata;
use crate::store::payload::{self, CostSummary};
use crate::store::{
    CostInput, Direction, EventType, Reconciliation, RecordDraft, Source, SourceKind, Total,
    UnitPrices, rounded_usd,
};
use crate::time::now_rfc3339;

use super::{Router, RouterError, RunOutcome};

impl Router {
    pub(super) fn record_success(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        model: &ModelMetadata,
        answer: ProviderAnswer,
        unit_prices: Option<UnitPrices>,
        index: u32,
    ) -> Result<RunOutcome, String> {
        let (cost, cost_json, tick_total) =
            build_cost(run_id, decision, model, &answer, unit_prices, index);
        let prior = self.prior_total(run_id)?;
        let run_total = prior.merged(tick_total);
        self.append_tick(run_id, decision, index, &cost, run_total)?;
        if index > 0 {
            self.record_fallback_served(run_id, decision, model, &answer, index)?;
        }
        self.append_end(run_id, &answer.content, run_total)?;
        Ok(outcome(run_id, decision, model, answer, &cost_json, index))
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
            ("event", Json::string("fallback")),
            ("reason", Json::string(&error.message)),
            ("trigger", Json::string(trigger)),
            ("fallback_index", Json::from(fallback_index)),
            ("first_choice", Json::string(&decision.model.id)),
            ("from_model", Json::string(&from.id)),
            ("to_model", Json::string(to)),
        ]);
        self.store
            .append_unmapped(
                run_id,
                "hutch:router",
                &format!("fallback selected after {trigger}"),
                raw,
            )
            .map_err(|error| RouterError::new(format!("transcript store: {error}")))?;
        Ok(())
    }

    fn record_fallback_served(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        attempted: &ModelMetadata,
        answer: &ProviderAnswer,
        index: u32,
    ) -> Result<(), String> {
        let raw = Json::object(vec![
            ("event", Json::string("fallback_served")),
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
            .append_unmapped(
                run_id,
                "hutch:router",
                "fallback model served the generation",
                raw,
            )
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
    unit_prices: Option<UnitPrices>,
    index: u32,
) -> (CostInput, Json, Total) {
    let served_model = if answer.model.is_empty() {
        model.id.clone()
    } else {
        answer.model.clone()
    };
    let mut cost = CostInput {
        cost_id: format!("cost-{run_id}-{index}"),
        generation_id: answer.generation_id.clone(),
        serving_endpoint: answer.serving_endpoint.clone(),
        model: served_model,
        provider: decision.provider.provider.id.clone(),
        input_tokens: answer.input_tokens,
        output_tokens: answer.output_tokens,
        cached_input_tokens: answer.cached_input_tokens,
        total_tokens: answer.input_tokens.saturating_add(answer.output_tokens),
        unit_prices,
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

fn outcome(
    run_id: &str,
    decision: &RouteDecision,
    model: &ModelMetadata,
    answer: ProviderAnswer,
    cost_json: &Json,
    index: u32,
) -> RunOutcome {
    let served_model = if answer.model.is_empty() {
        model.id.clone()
    } else {
        answer.model.clone()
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
