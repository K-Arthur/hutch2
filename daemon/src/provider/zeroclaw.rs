use std::path::Path;

use super::credentials::{CredentialStore, SystemCredentials};
use super::store_config::{self, LoadedConfig};
use super::types::*;

#[derive(Clone, Debug)]
pub struct RenderedConfig {
    pub text: String,
    pub family: String,
    pub alias: String,
    pub credential_ref: Option<String>,
    pub env_name: String,
}

pub fn render(app_data: &Path) -> Result<Option<RenderedConfig>, String> {
    if !store_config::providers_dir(app_data).exists() {
        return Ok(None);
    }
    let config = store_config::load_config(app_data)?;
    let (provider, model) = selected(&config)?;
    let family = family(&provider.provider.kind);
    let alias = alias(&provider.provider.id);
    let text = render_text(&config, provider, model, &family, &alias);
    let env_name = format!("ZEROCLAW_providers__models__{}__{}__api_key", family, alias);
    let credential_ref = (provider.provider.auth.method != AuthMethod::None)
        .then(|| provider.provider.auth.credential_ref.clone());
    Ok(Some(RenderedConfig {
        text,
        family,
        alias,
        credential_ref,
        env_name,
    }))
}

pub fn supervisor_env(app_data: &Path) -> Result<Option<(String, String)>, String> {
    let Some(rendered) = render(app_data)? else {
        return Ok(None);
    };
    let Some(credential_ref) = rendered.credential_ref else {
        return Ok(None);
    };
    SystemCredentials
        .resolve(&credential_ref)
        .map(|secret| Some((rendered.env_name, secret)))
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

fn render_text(
    config: &LoadedConfig,
    provider: &ProviderRecord,
    model: &ModelMetadata,
    family: &str,
    alias: &str,
) -> String {
    let mut text = String::new();
    text.push_str("schema_version = 4\n\n[tools]\noptional = [\"*\"]\n\n");
    text.push_str(&format!("[providers.models.{family}.{alias}]\n"));
    text.push_str(&format!("model = \"{}\"\n", escape(model.id.as_str())));
    text.push_str(&format!("context_window = {}\n", model.context_length));
    if let Some(fallback) = config.router.bots.get("default").and_then(|_| {
        provider
            .fallbacks
            .iter()
            .find(|fallback| fallback.bot_id == "default")
    }) {
        let values: Vec<String> = fallback
            .models
            .iter()
            .filter(|candidate| candidate.as_str() != model.id)
            .map(|candidate| format!("\"{}\"", escape(candidate)))
            .collect();
        if !values.is_empty() {
            text.push_str(&format!("fallback_models = [{}]\n", values.join(", ")));
        }
    }
    if provider.provider.kind == ProviderKind::OpenRouter {
        text.push_str("provider_extra = { provider = {");
        text.push_str(&routing_toml(provider, config));
        text.push_str(" } }\n");
    }
    text.push_str("\n[agents.default]\n");
    text.push_str(&format!("model_provider = \"{family}.{alias}\"\n"));
    text.push_str("risk_profile = \"default\"\n");
    text.push_str("runtime_profile = \"default\"\n\n");
    text.push_str("[risk_profiles.default]\nlevel = \"supervised\"\n\n");
    text.push_str("[runtime_profiles.default]\n");
    text
}

fn routing_toml(provider: &ProviderRecord, config: &LoadedConfig) -> String {
    let routing = &provider.routing;
    let mut parts = Vec::new();
    if !routing.order.is_empty() {
        parts.push(format!("order = {}", toml_array(&routing.order)));
    }
    if !routing.only.is_empty() {
        parts.push(format!("only = {}", toml_array(&routing.only)));
    }
    if !routing.ignore.is_empty() {
        parts.push(format!("ignore = {}", toml_array(&routing.ignore)));
    }
    parts.push(format!("sort = \"{}\"", escape(&routing.sort)));
    parts.push("data_collection = \"deny\"".to_string());
    parts.push("require_parameters = true".to_string());
    parts.push(format!("allow_fallbacks = {}", routing.allow_fallbacks));
    if provider.zdr.enabled
        && config
            .router
            .bots
            .get("default")
            .and_then(|choice| choice.zdr)
            == Some(true)
    {
        parts.push("zdr = true".to_string());
    }
    format!(" {} ", parts.join(", "))
}

fn toml_array(values: &[String]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(|value| format!("\"{}\"", escape(value)))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn family(kind: &ProviderKind) -> String {
    match kind {
        ProviderKind::Anthropic => "anthropic".to_string(),
        ProviderKind::OpenAi => "openai".to_string(),
        ProviderKind::OpenRouter => "openrouter".to_string(),
        ProviderKind::Ollama => "ollama".to_string(),
        ProviderKind::LmStudio => "lmstudio".to_string(),
        ProviderKind::Local | ProviderKind::Other => "custom".to_string(),
    }
}

fn alias(provider_id: &str) -> String {
    let mut out = String::new();
    for character in provider_id.chars() {
        if character.is_ascii_alphanumeric() || character == '_' {
            out.push(character);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "provider".to_string()
    } else {
        out
    }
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
