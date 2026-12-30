//! One Hutch tool, `web_search`, wrapping OpenRouter's hosted
//! `openrouter:web_search` server tool behind the per-skill allowlist, the
//! bot's tool set and the C2 policy engine.

pub mod backends;
mod call;
pub mod providers;
mod record;
mod response;
mod wire;

use call::{build_call, provider_tool_name};

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

use crate::json::Json;
use crate::policy::PolicyGate;
use crate::provider::credentials::CredentialStore;
use crate::provider::http::{HttpRequest, HttpTransport};
use crate::provider::types::{ModelMetadata, ProviderKind, ProviderRecord};
use crate::store::Store;
use crate::tools::{CallResult, ToolCost, ToolExecution, ToolHost};

use super::skills::gate::gate_status;
use super::skills::loader::load_skill;

pub const TOOL_NAME: &str = "web_search";
pub const SERVER_TOOL: &str = "openrouter:web_search";
pub const ENGINE: &str = "exa";
pub const ZDR_NOTICE: &str = "Web search is run by a third party (OpenRouter) under its own retention policy and sits outside Zero Data Retention routing.";

pub struct WebSearchInput {
    pub query: String,
    pub max_results: u32,
    pub freshness: Option<String>,
    pub depth: Option<String>,
}

/// Privacy disclosure for the selected third-party search provider.
pub fn search_notice(definition: &providers::SearchProviderDef) -> String {
    if definition.id == providers::DEFAULT_PROVIDER {
        return ZDR_NOTICE.to_string();
    }
    format!(
        "Web search is run by a third party ({}) under its own retention policy and sits outside Zero Data Retention routing.",
        definition.display_name
    )
}

struct SearchTarget {
    config: providers::SearchConfig,
    definition: &'static providers::SearchProviderDef,
    notice: String,
    receipt_target: String,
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
        let target = self.search_target(&skill.id)?;
        let host = ToolHost::new(Arc::clone(&self.store), Arc::clone(&self.gate));
        let call = build_call(
            &host,
            run_id,
            &skill.id,
            &detail.run.prompt,
            input,
            max_results,
            target.definition,
            &target.notice,
            &target.receipt_target,
        );
        let report_slot = RefCell::new(None);
        let bot_id = detail.run.bot_id.clone();
        let result = host.run(&call, || {
            self.execute(
                &bot_id,
                &skill.id,
                input,
                max_results,
                &target,
                &report_slot,
            )
        })?;
        if result.executed
            && let Some(report) = report_slot.borrow().clone()
        {
            self.record_report(
                run_id,
                skill_id,
                &bot_id,
                input,
                target.definition,
                &target.notice,
                &report,
            )?;
        }
        Ok(result)
    }

    fn search_target(&self, skill_id: &str) -> Result<SearchTarget, String> {
        let config = providers::load_config(&self.app_data)?;
        let definition = providers::find(&config.provider)
            .ok_or_else(|| format!("unknown search provider {}", config.provider))?;
        let notice = search_notice(definition);
        let receipt_target = format!(
            "{} for skill {} (outside Zero Data Retention routing)",
            provider_tool_name(definition),
            skill_id
        );
        Ok(SearchTarget {
            config,
            definition,
            notice,
            receipt_target,
        })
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
        target: &SearchTarget,
        report_slot: &RefCell<Option<response::SearchReport>>,
    ) -> Result<ToolExecution, String> {
        let definition = target.definition;
        let report = if definition.id == providers::DEFAULT_PROVIDER {
            self.execute_openrouter(bot_id, input, max_results)?
        } else {
            backends::execute(
                &self.app_data,
                &target.config,
                definition,
                self.credentials.as_ref(),
                self.transport.as_ref(),
                input,
                max_results,
            )
            .map_err(|error| error.message())?
        };
        let output = wire::format_output(skill_id, input, &report, &target.notice);
        let (model_name, serving_endpoint) = if definition.id == providers::DEFAULT_PROVIDER {
            (SERVER_TOOL.to_string(), Some(ENGINE.to_string()))
        } else {
            (
                format!("{}:web_search", definition.id),
                Some(definition.host.to_string()),
            )
        };
        let cost = ToolCost {
            model: model_name,
            provider: definition.id.to_string(),
            serving_endpoint,
            known_usd: report.search_cost_usd,
            provider_cost_usd: None,
        };
        *report_slot.borrow_mut() = Some(report);
        Ok(ToolExecution {
            output,
            content: Vec::new(),
            status: "completed",
            command: None,
            target: Some(target.receipt_target.clone()),
            costs: vec![cost],
        })
    }

    fn execute_openrouter(
        &self,
        bot_id: &str,
        input: &WebSearchInput,
        max_results: u32,
    ) -> Result<response::SearchReport, String> {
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
        response::parse_response(&response.body)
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
