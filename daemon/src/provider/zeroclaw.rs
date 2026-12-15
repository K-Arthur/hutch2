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
    if !store_config::providers_dir(app_data).exists() {
        return Ok(None);
    }
    let config = store_config::load_config(app_data)?;
    let (_provider, model) = selected(&config)?;
    Ok(Some(rendered_config(&config, model, proxy_base)))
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

fn rendered_config(
    _config: &LoadedConfig,
    model: &ModelMetadata,
    proxy_base: &str,
) -> RenderedConfig {
    let text = render_text(proxy_base, &model.id, Some(model.context_length));
    RenderedConfig {
        text,
        family: PROXY_FAMILY.to_string(),
        alias: PROXY_ALIAS.to_string(),
        credential_ref: None,
        env_name: String::new(),
    }
}

fn selected(config: &LoadedConfig) -> Result<(&ProviderRecord, &ModelMetadata), String> {
    let choice = config
        .router
        .bots
        .get("default")
        .cloned()
        .unwrap_or_default();
    let rule = config
        .router
        .difficulty_rules
        .iter()
        .find(|rule| rule.difficulty == Difficulty::Standard)
        .or_else(|| config.router.difficulty_rules.first());
    let mut order = Vec::new();
    for provider in &config.router.provider_order {
        if config.providers.contains_key(provider) && !order.contains(provider) {
            order.push(provider.clone());
        }
    }
    for provider in config.providers.keys() {
        if !order.contains(provider) {
            order.push(provider.clone());
        }
    }
    for provider_id in order {
        if choice.sticky
            && let Some(pinned) = &choice.provider
            && pinned != &provider_id
        {
            continue;
        }
        let record = &config.providers[&provider_id];
        for model in &record.models {
            if choice.sticky {
                if let Some(pinned) = &choice.model
                    && pinned != &model.id
                {
                    continue;
                }
                if choice.model.is_none() && rule.is_some_and(|rule| model.tier != rule.tier) {
                    continue;
                }
            } else if rule.is_some_and(|rule| model.tier != rule.tier) {
                continue;
            }
            return Ok((record, model));
        }
    }
    fallback_first(config)
}

fn fallback_first(config: &LoadedConfig) -> Result<(&ProviderRecord, &ModelMetadata), String> {
    for provider in config.providers.values() {
        if let Some(model) = provider.models.first() {
            return Ok((provider, model));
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

pub fn strip_hand_set_context_window(text: &str) -> (String, bool) {
    let mut stripped = false;
    let mut out = String::new();
    for line in text.lines() {
        if line.trim_start().starts_with("context_window") {
            stripped = true;
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    (out, stripped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_set_context_window_lines_are_removed() {
        let (text, stripped) = strip_hand_set_context_window(
            "[providers.models.openrouter.default]\nmodel = \"x\"\ncontext_window = 1048576\n",
        );
        assert!(stripped);
        assert!(!text.contains("context_window"));
        assert!(!text.contains("1048576"));
    }
}
