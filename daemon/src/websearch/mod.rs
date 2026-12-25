//! One Hutch tool, `web_search`, wrapping OpenRouter's hosted
//! `openrouter:web_search` server tool behind the per-skill allowlist, the
//! bot's tool set and the C2 policy engine.

mod response;
mod wire;

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

use hutch_policy::{Action, ActionClass, Money, Target, TargetKind};

use crate::json::Json;
use crate::policy::PolicyGate;
use crate::provider::credentials::CredentialStore;
use crate::provider::http::{HttpRequest, HttpTransport};
use crate::provider::types::{ModelMetadata, ProviderKind, ProviderRecord};
use crate::store::{
    CostInput, EventType, Reconciliation, RecordDraft, Source, Store, UnitPrices, payload,
};
use crate::time::now_rfc3339;
use crate::tools::{CallResult, ProposedCall, ToolCost, ToolExecution, ToolHost};

use super::skills::gate::gate_status;
use super::skills::loader::load_skill;

pub const TOOL_NAME: &str = "web_search";
pub const SERVER_TOOL: &str = "openrouter:web_search";
pub const ENGINE: &str = "exa";
pub const ZDR_NOTICE: &str = "Web search is run by a third party (OpenRouter) under its own retention policy and sits outside Zero Data Retention routing.";

pub struct WebSearchInput {
    pub query: String,
    pub max_results: u32,
}

pub struct WebSearchHost {
    app_data: PathBuf,
    store: Arc<Store>,
    gate: Arc<PolicyGate>,
    transport: Arc<dyn HttpTransport>,
    credentials: Arc<dyn CredentialStore>,
}

impl WebSearchHost {
    pub fn new(
        app_data: impl Into<PathBuf>,
        store: Arc<Store>,
        gate: Arc<PolicyGate>,
        transport: Arc<dyn HttpTransport>,
        credentials: Arc<dyn CredentialStore>,
    ) -> Self {
        Self {
            app_data: app_data.into(),
            store,
            gate,
            transport,
            credentials,
        }
    }

    pub fn invoke(
        &self,
        run_id: &str,
        skill_id: &str,
        input: &WebSearchInput,
    ) -> Result<CallResult, String> {
        if input.query.trim().is_empty() {
            return Err("web search query must not be empty".to_string());
        }
        let skill = self.checked_skill(run_id, skill_id)?;
        let detail = self
            .store
            .run(run_id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("run {run_id} is not in the transcript store"))?;
        let max_results = input.max_results.clamp(1, 25);
        let receipt_target = format!(
            "openrouter:web_search for skill {} (outside Zero Data Retention routing)",
            skill.id
        );
        let host = ToolHost::new(Arc::clone(&self.store), Arc::clone(&self.gate));
        let call = build_call(
            &host,
            run_id,
            &skill.id,
            &detail.run.prompt,
            input,
            max_results,
            &receipt_target,
        );
        let report_slot = RefCell::new(None);
        let bot_id = detail.run.bot_id.clone();
        let result = host.run(&call, || {
            self.execute(
                &bot_id,
                &skill.id,
                input,
                max_results,
                &receipt_target,
                &report_slot,
            )
        })?;
        if result.executed
            && let Some(report) = report_slot.borrow().clone()
        {
            self.record_report(run_id, skill_id, &bot_id, input, &report)?;
        }
        Ok(result)
    }

    fn checked_skill(&self, run_id: &str, skill_id: &str) -> Result<crate::skills::Skill, String> {
        let skill = load_skill(&self.app_data, skill_id)?;
        if !skill.web_search {
            let reason = format!(
                "web search is off by default and is not enabled in skill {} configuration",
                skill.id
            );
            record_web_refusal(&self.store, run_id, &skill.id, &reason);
            return Err(reason);
        }
        if !gate_status(&self.store, &skill)?.passed {
            let reason = format!(
                "skill {} first-use gate has not been passed for digest {}",
                skill.id, skill.digest
            );
            record_web_refusal(&self.store, run_id, &skill.id, &reason);
            return Err(reason);
        }
        Ok(skill)
    }

    fn execute(
        &self,
        bot_id: &str,
        skill_id: &str,
        input: &WebSearchInput,
        max_results: u32,
        receipt_target: &str,
        report_slot: &RefCell<Option<response::SearchReport>>,
    ) -> Result<ToolExecution, String> {
        let (provider, model) = self.provider_and_model(bot_id)?;
        let secret = crate::provider::metadata::resolve_secret(
            &provider.provider,
            self.credentials.as_ref(),
        )?;
        let body = wire::request_body(&model, &provider, input, max_results);
        let request = HttpRequest {
            method: "POST".to_string(),
            url: crate::provider::metadata::join_url(
                &provider.provider.api_base,
                "chat/completions",
            ),
            headers: wire::request_headers(&provider, secret.as_deref()),
            body: Some(body.to_string()),
        };
        let response = self.transport.send(&request)?;
        if !(200..300).contains(&response.status) {
            return Err(crate::provider::metadata::provider_http_error(
                response.status,
                &response.body,
            ));
        }
        let report = response::parse_response(&response.body)?;
        let output = wire::format_output(skill_id, input, &report);
        let cost = ToolCost {
            model: SERVER_TOOL.to_string(),
            provider: "openrouter".to_string(),
            serving_endpoint: Some(ENGINE.to_string()),
            known_usd: report.search_cost_usd,
            provider_cost_usd: None,
        };
        *report_slot.borrow_mut() = Some(report);
        Ok(ToolExecution {
            output,
            content: Vec::new(),
            status: "completed",
            command: None,
            target: Some(receipt_target.to_string()),
            costs: vec![cost],
        })
    }

    fn provider_and_model(&self, bot_id: &str) -> Result<(ProviderRecord, ModelMetadata), String> {
        let config = crate::provider::load_config(&self.app_data)?;
        let provider = config
            .providers
            .values()
            .find(|record| record.provider.kind == ProviderKind::OpenRouter)
            .cloned()
            .ok_or_else(|| "no OpenRouter provider is configured for web search".to_string())?;
        let model_id = config
            .router
            .bots
            .get(bot_id)
            .and_then(|choice| choice.model.clone())
            .or_else(|| provider.models.first().map(|model| model.id.clone()))
            .ok_or_else(|| "OpenRouter provider has no model for web search".to_string())?;
        let model = provider
            .model(&model_id)
            .cloned()
            .or_else(|| provider.models.first().cloned())
            .ok_or_else(|| "OpenRouter provider has no model metadata".to_string())?;
        Ok((provider, model))
    }

    fn record_report(
        &self,
        run_id: &str,
        skill_id: &str,
        bot_id: &str,
        input: &WebSearchInput,
        report: &response::SearchReport,
    ) -> Result<(), String> {
        let raw = self.gate.scrubber().scrub_json(&Json::object(vec![
            ("tool", Json::string(TOOL_NAME)),
            ("server_tool", Json::string(SERVER_TOOL)),
            ("skill_id", Json::string(skill_id)),
            ("query", Json::string(&input.query)),
            ("engine", Json::string(ENGINE)),
            ("searches", Json::from(report.searches)),
            ("result_count", Json::from(report.result_count)),
            (
                "results",
                Json::Array(report.results.iter().map(|item| item.to_json()).collect()),
            ),
            (
                "per_result_cost_usd",
                Json::from(report.per_result_cost_usd),
            ),
            ("search_cost_usd", Json::from(report.search_cost_usd)),
            ("pricing_available", Json::from(report.pricing_available)),
            ("zdr_notice", Json::string(ZDR_NOTICE)),
        ]));
        self.store
            .append_unmapped(
                run_id,
                "hutch:web_search",
                "OpenRouter web_search per-result cost",
                raw,
            )
            .map_err(|error| error.to_string())?;
        self.record_model_tick(run_id, bot_id, report)?;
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

fn build_call(
    host: &ToolHost,
    run_id: &str,
    skill_id: &str,
    prompt: &str,
    input: &WebSearchInput,
    max_results: u32,
    receipt_target: &str,
) -> ProposedCall {
    let action = Action {
        class: ActionClass::Network,
        tool: TOOL_NAME.to_string(),
        target: Target {
            kind: TargetKind::Domain,
            value: "openrouter.ai".to_string(),
            display: Some(format!(
                "{SERVER_TOOL} (outside Zero Data Retention routing)"
            )),
        },
        intent: prompt.to_string(),
        content_summary: Some(input.query.chars().take(200).collect()),
        recipients: Vec::new(),
        attachments: Vec::new(),
        amount: Some(Money::unknown()),
        reversible: true,
    };
    ProposedCall {
        run_id: run_id.to_string(),
        tool_call_id: host.mint_call_id("websearch"),
        tool_name: TOOL_NAME.to_string(),
        source_ref: "hutch:web_search".to_string(),
        raw_input: wire::raw_input(skill_id, input, max_results),
        action,
        summary: format!(
            "web search for skill {skill_id}: {} — {}",
            input.query.chars().take(120).collect::<String>(),
            ZDR_NOTICE
        ),
        receipt_target: receipt_target.to_string(),
    }
}

fn record_web_refusal(store: &Store, run_id: &str, skill_id: &str, reason: &str) {
    let raw = Json::object(vec![
        ("event", Json::string("web_search_refused")),
        ("skill_id", Json::string(skill_id)),
        ("reason", Json::string(reason)),
        ("server_tool", Json::string(SERVER_TOOL)),
        ("zdr_notice", Json::string(ZDR_NOTICE)),
    ]);
    let _ = store.append_unmapped(run_id, "hutch:web_search", reason, raw);
}
