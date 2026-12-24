use std::path::Path;

use super::store_config::{self, LoadedConfig};
use super::types::*;

const PROXY_FAMILY: &str = "custom";
const PROXY_ALIAS: &str = "hutch_proxy";
const SEED_MODEL: &str = "deepseek/deepseek-v4.1-flash-1017";
const DEFAULT_MAX_TOKENS: u32 = 4096;

#[derive(Clone, Debug)]
pub struct RenderedConfig {
    pub text: String,
    pub family: String,
    pub alias: String,
    pub credential_ref: Option<String>,
    pub env_name: String,
}

pub fn render(app_data: &Path, proxy_base: &str) -> Result<Option<RenderedConfig>, String> {
    if store_config::load_providers(app_data)?.is_empty() {
        return Ok(None);
    }
    let config = store_config::load_config(app_data)?;
    let model = selected_model(&config)?;
    Ok(Some(rendered_config(&model, proxy_base)))
}

pub fn render_seed(proxy_base: &str) -> RenderedConfig {
    let text = render_text(proxy_base, SEED_MODEL, None);
    RenderedConfig {
        text,
        family: PROXY_FAMILY.to_string(),
        alias: PROXY_ALIAS.to_string(),
        credential_ref: None,
        env_name: String::new(),
    }
}

fn rendered_config(model: &ModelMetadata, proxy_base: &str) -> RenderedConfig {
    let text = render_text(proxy_base, &model.id, Some(model.context_length));
    RenderedConfig {
        text,
        family: PROXY_FAMILY.to_string(),
        alias: PROXY_ALIAS.to_string(),
        credential_ref: None,
        env_name: String::new(),
    }
}

/// Picks the ZeroClaw default model with the shared router selection seam,
/// falling back to the first declared model when no rule matches.
fn selected_model(config: &LoadedConfig) -> Result<ModelMetadata, String> {
    let choice = config
        .router
        .bots
        .get("default")
        .cloned()
        .unwrap_or_default();
    let Some(rule) = config
        .router
        .difficulty_rules
        .iter()
        .find(|rule| rule.difficulty == Difficulty::Standard)
        .or_else(|| config.router.difficulty_rules.first())
    else {
        return fallback_first(config);
    };
    let order = super::selection::provider_order(config);
    let request = super::routing::RunRequest::new("zeroclaw-config");
    super::selection::select_candidate(config, &order, rule, &choice, &request)
        .map(|(_, model, _, _)| model)
        .or_else(|_| fallback_first(config))
}

fn fallback_first(config: &LoadedConfig) -> Result<ModelMetadata, String> {
    for provider in config.providers.values() {
        if let Some(model) = provider.models.first() {
            return Ok(model.clone());
        }
    }
    Err("provider configuration has no models".to_string())
}

fn render_text(proxy_base: &str, model: &str, context_window: Option<u32>) -> String {
    let mut text = String::new();
    text.push_str("schema_version = 4\n\n[tools]\noptional = [\"*\"]\n\n");
    text.push_str(&format!(
        "[providers.models.{PROXY_FAMILY}.{PROXY_ALIAS}]\n"
    ));
    text.push_str(&format!("model = \"{}\"\n", escape(model)));
    if let Some(context_window) = context_window {
        text.push_str(&format!("context_window = {context_window}\n"));
    }
    text.push_str(&format!("max_tokens = {DEFAULT_MAX_TOKENS}\n"));
    text.push_str(&format!("uri = \"{}\"\n", escape(proxy_base)));
    text.push_str("\n[agents.default]\n");
    text.push_str(&format!(
        "model_provider = \"{PROXY_FAMILY}.{PROXY_ALIAS}\"\n"
    ));
    text.push_str("risk_profile = \"default\"\n");
    text.push_str("runtime_profile = \"default\"\n\n");
    text.push_str("[risk_profiles.default]\nlevel = \"supervised\"\n\n");
    text.push_str("[runtime_profiles.default]\n");
    text
}

fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}
