use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::model::{BotModel, ProviderKeys};
use crate::work::models::{ModelsView, load_models};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProviderKeyRow {
    pub bot_id: String,
    pub key_ref: String,
    pub provider_spend_limit_usd: Option<f64>,
    pub limit_enforced_by: String,
    pub hutch_cap_usd: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConfiguredProvider {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub api_base: String,
    pub auth_method: String,
    pub credential_ref: String,
    pub models: Vec<String>,
    pub zdr_enabled: Option<bool>,
    pub zdr_enforcement: String,
    pub zdr_scope: String,
    pub bot_keys: Vec<ProviderKeyRow>,
    pub fetched_at: String,
    pub selected: bool,
    pub local: bool,
}

impl ConfiguredProvider {
    pub fn key_label(&self) -> String {
        if !self.credential_ref.trim().is_empty() {
            return self.credential_ref.clone();
        }
        if self.local {
            return "local endpoint · no key".to_string();
        }
        "no credential reference recorded".to_string()
    }

    pub fn zdr_label(&self) -> String {
        match self.zdr_enabled {
            Some(true) => {
                let mut text = "ZDR on".to_string();
                if !self.zdr_enforcement.trim().is_empty() {
                    text.push_str(&format!(" · {}", self.zdr_enforcement));
                }
                text
            }
            Some(false) => "ZDR off".to_string(),
            None => "ZDR not recorded".to_string(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RouterBot {
    pub bot_id: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub zdr: Option<bool>,
    pub sticky: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProvidersView {
    pub providers: Vec<ConfiguredProvider>,
    pub models: ModelsView,
    pub router_bots: Vec<RouterBot>,
    pub error: Option<String>,
}

pub fn load_providers_view(
    app_data: &Path,
    bot_id: &str,
    fallback: Option<&BotModel>,
) -> ProvidersView {
    let models = load_models(app_data, bot_id, fallback);
    let mut errors = Vec::new();
    let providers = read_provider_records(app_data, &mut errors);
    let router_bots = read_router_bots(app_data, &mut errors);
    if let Some(error) = &models.error {
        errors.push(error.clone());
    }
    ProvidersView {
        providers,
        models,
        router_bots,
        error: if errors.is_empty() {
            None
        } else {
            Some(errors.join("; "))
        },
    }
}

fn read_provider_records(app_data: &Path, errors: &mut Vec<String>) -> Vec<ConfiguredProvider> {
    let directory = app_data.join("providers");
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            errors.push(format!("cannot read {}: {error}", directory.display()));
            return Vec::new();
        }
    };
    let mut paths: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("json"))
        .collect();
    paths.sort();
    let mut providers = Vec::new();
    for path in paths {
        match read_provider_record(&path) {
            Ok(provider) => providers.push(provider),
            Err(error) => errors.push(error),
        }
    }
    providers
}

fn read_provider_record(path: &Path) -> Result<ConfiguredProvider, String> {
    let raw_text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let value: Value = serde_json::from_str(&raw_text)
        .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))?;
    let provider = value
        .get("provider")
        .ok_or_else(|| format!("{} has no provider block", path.display()))?;
    let id = text(provider, "id");
    if id.trim().is_empty() {
        return Err(format!("{} provider.id is empty", path.display()));
    }
    let kind = text(provider, "kind");
    let local = matches!(kind.as_str(), "ollama" | "lmstudio" | "local");
    let models = value
        .get("models")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|model| {
                    nonempty(text(model, "id")).or_else(|| nonempty(text(model, "display_name")))
                })
                .collect()
        })
        .unwrap_or_default();
    let zdr = value.get("zdr");
    Ok(ConfiguredProvider {
        name: nonempty(text(provider, "display_name")).unwrap_or_else(|| id.clone()),
        api_base: text(provider, "api_base"),
        auth_method: provider
            .get("auth")
            .map(|auth| text(auth, "method"))
            .unwrap_or_default(),
        credential_ref: provider
            .get("auth")
            .map(|auth| text(auth, "credential_ref"))
            .unwrap_or_default(),
        models,
        zdr_enabled: zdr
            .and_then(|zdr| zdr.get("enabled"))
            .and_then(Value::as_bool),
        zdr_enforcement: zdr
            .and_then(|zdr| zdr.get("enforcement"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        zdr_scope: zdr
            .and_then(|zdr| zdr.get("scope"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        bot_keys: read_bot_keys(&value),
        fetched_at: text(&value, "fetched_at"),
        selected: false,
        local,
        id,
        kind,
    })
}

fn read_bot_keys(value: &Value) -> Vec<ProviderKeyRow> {
    value
        .get("bot_keys")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| ProviderKeyRow {
                    bot_id: text(item, "bot_id"),
                    key_ref: text(item, "key_ref"),
                    provider_spend_limit_usd: item
                        .get("provider_spend_limit_usd")
                        .and_then(Value::as_f64),
                    limit_enforced_by: text(item, "limit_enforced_by"),
                    hutch_cap_usd: item.get("hutch_cap_usd").and_then(Value::as_f64),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn read_router_bots(app_data: &Path, errors: &mut Vec<String>) -> Vec<RouterBot> {
    let path = app_data.join("router.json");
    let raw_text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            errors.push(format!("cannot read {}: {error}", path.display()));
            return Vec::new();
        }
    };
    let value: Value = match serde_json::from_str(&raw_text) {
        Ok(value) => value,
        Err(error) => {
            errors.push(format!("invalid JSON in {}: {error}", path.display()));
            return Vec::new();
        }
    };
    let Some(bots) = value.get("bots").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut rows: Vec<RouterBot> = bots
        .iter()
        .map(|(bot_id, rule)| RouterBot {
            bot_id: bot_id.clone(),
            provider: nonempty(text(rule, "provider")),
            model: nonempty(text(rule, "model")),
            zdr: rule.get("zdr").and_then(Value::as_bool),
            sticky: rule.get("sticky").and_then(Value::as_bool).unwrap_or(false),
        })
        .collect();
    rows.sort_by(|left, right| left.bot_id.cmp(&right.bot_id));
    rows
}

pub fn apply_key_records(view: &mut ProvidersView, keys: Option<&ProviderKeys>) {
    let Some(keys) = keys else {
        return;
    };
    for provider in &mut view.providers {
        let records: Vec<ProviderKeyRow> = keys
            .records
            .iter()
            .filter(|record| record.provider == provider.id)
            .map(|record| ProviderKeyRow {
                bot_id: record.bot_id.clone(),
                key_ref: record.key_ref.clone(),
                provider_spend_limit_usd: record.provider_spend_limit_usd,
                limit_enforced_by: record.limit_enforced_by.clone(),
                hutch_cap_usd: record.hutch_cap_usd,
            })
            .collect();
        if !records.is_empty() {
            provider.bot_keys = records;
        }
        if provider.zdr_enabled.is_none()
            && let Some(zdr) = keys.zdr.iter().find(|item| item.provider == provider.id)
        {
            provider.zdr_enabled = Some(zdr.enabled);
            provider.zdr_enforcement = zdr.enforcement.clone();
            provider.zdr_scope = zdr.scope.clone();
        }
    }
    let current = view.models.current_provider.clone();
    for provider in &mut view.providers {
        provider.selected = current.as_deref() == Some(provider.id.as_str());
    }
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn nonempty(value: String) -> Option<String> {
    if value.trim().is_empty() {
        None
    } else {
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_view_agrees_with_model_metadata_and_router_records() {
        let dir = std::env::temp_dir().join(format!("hutch-tui-providers-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("providers")).expect("providers");
        fs::write(
            dir.join("providers/openrouter.json"),
            r#"{"provider":{"id":"openrouter","display_name":"OpenRouter","kind":"openrouter","api_base":"https://openrouter.ai/api/v1","auth":{"method":"api_key","credential_ref":"keychain:hutch/openrouter/default"}},"fetched_at":"2026-12-15T00:00:00Z","models":[{"id":"deepseek-v4-flash","display_name":"deepseek-v4-flash"}],"zdr":{"enabled":true,"enforcement":"per_request","scope":"inference_routing_only"},"bot_keys":[{"bot_id":"default","key_ref":"keychain:hutch/openrouter/default","provider_spend_limit_usd":2.0,"limit_enforced_by":"provider","hutch_cap_usd":0.5}]}"#,
        )
        .expect("provider");
        fs::write(
            dir.join("router.json"),
            r#"{"provider_order":["openrouter"],"difficulty_rules":[{"id":"r1","difficulty":"trivial","tier":"cheap","provider":"openrouter","model":"deepseek-v4-flash","reason":"routine"}],"bots":{"default":{"sticky":true,"provider":"openrouter","model":"deepseek-v4-flash","zdr":true}}}"#,
        )
        .expect("router");
        let view = load_providers_view(&dir, "default", None);
        assert!(view.error.is_none(), "{:?}", view.error);
        assert_eq!(view.providers.len(), 1);
        assert_eq!(view.providers[0].name, "OpenRouter");
        assert_eq!(
            view.providers[0].credential_ref,
            "keychain:hutch/openrouter/default"
        );
        assert_eq!(view.providers[0].models, vec!["deepseek-v4-flash"]);
        assert_eq!(view.providers[0].zdr_label(), "ZDR on · per_request");
        assert_eq!(view.providers[0].bot_keys.len(), 1);
        assert_eq!(
            view.router_bots[0].model.as_deref(),
            Some("deepseek-v4-flash")
        );
        assert_eq!(view.models.choices.len(), 1);
        assert_eq!(view.models.rules.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
