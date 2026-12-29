//! Report persistence and model-cost accounting for web search calls.

use crate::json::Json;
use crate::store::{
    CostInput, EventType, Reconciliation, RecordDraft, Source, UnitPrices, payload,
};
use crate::time::now_rfc3339;

use super::{ENGINE, SERVER_TOOL, TOOL_NAME, WebSearchHost, WebSearchInput, providers, response};

impl WebSearchHost {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn record_report(
        &self,
        run_id: &str,
        skill_id: &str,
        bot_id: &str,
        input: &WebSearchInput,
        definition: &'static providers::SearchProviderDef,
        notice: &str,
        report: &response::SearchReport,
    ) -> Result<(), String> {
        let is_openrouter = definition.id == providers::DEFAULT_PROVIDER;
        let raw = self.gate.scrubber().scrub_json(&record_json(
            skill_id,
            input,
            definition,
            notice,
            report,
            is_openrouter,
        ));
        let reason = if is_openrouter {
            "OpenRouter web_search per-result cost".to_string()
        } else {
            format!("{} web_search usage and results", definition.display_name)
        };
        self.store
            .append_unmapped(run_id, "hutch:web_search", &reason, raw)
            .map_err(|error| error.to_string())?;
        if is_openrouter {
            self.record_model_tick(run_id, bot_id, report)?;
        }
        Ok(())
    }

    fn record_model_tick(
        &self,
        run_id: &str,
        bot_id: &str,
        report: &response::SearchReport,
    ) -> Result<(), String> {
        let (provider, model) = self.provider_and_model(bot_id)?;
        if report.prompt_tokens == 0 && report.completion_tokens == 0 {
            return Ok(());
        }
        let prices = UnitPrices {
            prompt: model.pricing.prompt_per_token,
            completion: model.pricing.completion_per_token,
            cache_read: model.pricing.cache_read_per_token.unwrap_or(0.0),
        };
        let cost = CostInput {
            cost_id: format!("cost-{run_id}-websearch-model"),
            generation_id: report.generation_id.clone(),
            serving_endpoint: report.serving_endpoint.clone(),
            model: model.id.clone(),
            provider: provider.provider.id.clone(),
            input_tokens: report.prompt_tokens,
            output_tokens: report.completion_tokens,
            cached_input_tokens: report.cached_input_tokens,
            cache_write_input_tokens: 0,
            cache_write_rate_per_token: None,
            total_tokens: report
                .prompt_tokens
                .saturating_add(report.completion_tokens),
            unit_prices: Some(prices),
            provider_cost_usd: None,
            reconciliation: Reconciliation::Unavailable,
        };
        let prior = self
            .store
            .run(run_id)
            .map_err(|error| error.to_string())?
            .map(|detail| detail.run.cost)
            .unwrap_or_default();
        let (_, tick_total) = cost.record();
        let merged = prior.merged(tick_total);
        let payload = payload::budget_tick(&cost, merged.spent_usd(), merged.spent_usd()).0;
        self.store
            .append(RecordDraft::new(
                EventType::BudgetTick,
                run_id,
                now_rfc3339(),
                Source::hutch("hutch:web_search"),
                payload,
            ))
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

fn record_json(
    skill_id: &str,
    input: &WebSearchInput,
    definition: &'static providers::SearchProviderDef,
    notice: &str,
    report: &response::SearchReport,
    is_openrouter: bool,
) -> Json {
    let mut fields = vec![
        ("tool", Json::string(TOOL_NAME)),
        (
            "server_tool",
            if is_openrouter {
                Json::string(SERVER_TOOL)
            } else {
                Json::Null
            },
        ),
        ("search_provider", Json::string(&report.provider)),
        ("search_host", Json::string(definition.host)),
        ("skill_id", Json::string(skill_id)),
        ("query", Json::string(&input.query)),
        ("searches", Json::from(report.searches)),
        ("result_count", Json::from(report.result_count)),
        (
            "results",
            Json::Array(report.results.iter().map(|item| item.to_json()).collect()),
        ),
    ];
    fields.extend(search_metadata(
        input,
        definition,
        notice,
        report,
        is_openrouter,
    ));
    Json::object(fields)
}

fn search_metadata(
    input: &WebSearchInput,
    definition: &'static providers::SearchProviderDef,
    notice: &str,
    report: &response::SearchReport,
    is_openrouter: bool,
) -> Vec<(&'static str, Json)> {
    vec![
        (
            "freshness",
            Json::from(
                input
                    .freshness
                    .clone()
                    .or_else(|| definition.supports_freshness.then(|| "none".to_string())),
            ),
        ),
        (
            "depth",
            Json::from(
                input
                    .depth
                    .clone()
                    .or_else(|| definition.supports_depth.then(|| "balanced".to_string())),
            ),
        ),
        (
            "engine",
            if is_openrouter {
                Json::string(ENGINE)
            } else {
                Json::string(definition.id)
            },
        ),
        (
            "per_result_cost_usd",
            Json::from(report.per_result_cost_usd),
        ),
        ("search_cost_usd", Json::from(report.search_cost_usd)),
        ("credits", Json::from(report.credits)),
        ("pricing_available", Json::from(report.pricing_available)),
        ("zdr_notice", Json::string(notice)),
    ]
}
