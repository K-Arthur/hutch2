use std::collections::HashMap;

use super::types::*;

pub fn validate_router_config(
    config: &RouterConfig,
    providers: &std::collections::BTreeMap<String, ProviderRecord>,
) -> Result<(), String> {
    if config.contract_version != CONTRACT_VERSION {
        return Err(format!(
            "router config contract_version must be {CONTRACT_VERSION}"
        ));
    }
    if config.difficulty_rules.is_empty() {
        return Err("router config needs at least one difficulty rule".to_string());
    }
    let mut ids = HashMap::new();
    let mut seen_order = HashMap::new();
    for provider in &config.provider_order {
        if providers.get(provider).is_none() {
            return Err(format!("provider_order names unknown provider {provider}"));
        }
        if seen_order.insert(provider.clone(), ()).is_some() {
            return Err(format!("provider_order repeats {provider}"));
        }
    }
    for rule in &config.difficulty_rules {
        if ids.insert(rule.id.clone(), ()).is_some() {
            return Err(format!("duplicate difficulty rule {}", rule.id));
        }
        validate_rule(rule, providers)?;
    }
    for (bot_id, choice) in &config.bots {
        validate_bot_choice(bot_id, choice, providers)?;
    }
    if let Some(checker) = &config.intent_checker {
        validate_intent_checker(checker, providers)?;
    }
    for (provider_id, record) in providers {
        let pinned = record
            .models
            .iter()
            .any(|model| model.metadata_source == "pinned");
        if pinned
            && config
                .pinned_notes
                .get(provider_id)
                .is_none_or(String::is_empty)
        {
            return Err(format!(
                "provider {provider_id} has pinned metadata without a pinned_notes reason"
            ));
        }
    }
    Ok(())
}

fn validate_rule(
    rule: &DifficultyRule,
    providers: &std::collections::BTreeMap<String, ProviderRecord>,
) -> Result<(), String> {
    match (&rule.provider, &rule.model) {
        (Some(provider), Some(model)) => {
            let record = providers
                .get(provider)
                .ok_or_else(|| format!("rule {} names unknown provider {provider}", rule.id))?;
            if record.model(model).is_none() {
                return Err(format!(
                    "rule {} names model {model} not declared by {provider}",
                    rule.id
                ));
            }
        }
        (Some(provider), None) => {
            if !providers.contains_key(provider) {
                return Err(format!(
                    "rule {} names unknown provider {provider}",
                    rule.id
                ));
            }
        }
        (None, Some(model)) => {
            if !providers
                .values()
                .any(|record| record.model(model).is_some())
            {
                return Err(format!("rule {} names undeclared model {model}", rule.id));
            }
        }
        (None, None) => {}
    }
    Ok(())
}

fn validate_intent_checker(
    checker: &IntentCheckerChoice,
    providers: &std::collections::BTreeMap<String, ProviderRecord>,
) -> Result<(), String> {
    let record = providers
        .get(&checker.provider)
        .ok_or_else(|| format!("intent_checker names unknown provider {}", checker.provider))?;
    let model = record.model(&checker.model).ok_or_else(|| {
        format!(
            "intent_checker names model {} not declared by {}",
            checker.model, checker.provider
        )
    })?;
    if !matches!(model.tier, Tier::Cheap | Tier::Local) {
        return Err(format!(
            "intent_checker model {} must be a cheap or local tier model",
            checker.model
        ));
    }
    Ok(())
}

fn validate_bot_choice(
    bot_id: &str,
    choice: &BotChoice,
    providers: &std::collections::BTreeMap<String, ProviderRecord>,
) -> Result<(), String> {
    if choice.sticky {
        if choice.provider.is_none() && choice.model.is_none() {
            return Err(format!("sticky bot {bot_id} needs a provider or model pin"));
        }
    } else if choice.provider.is_some() || choice.model.is_some() {
        return Err(format!(
            "bot {bot_id} pins a provider/model without sticky true"
        ));
    }
    if let Some(provider_id) = &choice.provider {
        let record = providers
            .get(provider_id)
            .ok_or_else(|| format!("bot {bot_id} names unknown provider {provider_id}"))?;
        if let Some(model) = &choice.model
            && record.model(model).is_none()
        {
            return Err(format!(
                "bot {bot_id} pins model {model} not declared by {provider_id}"
            ));
        }
    } else if let Some(model) = &choice.model
        && !providers
            .values()
            .any(|record| record.model(model).is_some())
    {
        return Err(format!("bot {bot_id} pins undeclared model {model}"));
    }
    if let Some(variant) = &choice.variant
        && !matches!(variant.as_str(), ":floor" | ":nitro" | ":exacto" | ":free")
    {
        return Err(format!("bot {bot_id} names unknown variant {variant}"));
    }
    if choice.persistent {
        let model = choice
            .provider
            .as_deref()
            .and_then(|provider| providers.get(provider))
            .and_then(|record| choice.model.as_deref().and_then(|id| record.model(id)));
        let Some(model) = model else {
            return Err(format!(
                "bot {bot_id} enables persistent mode without a pinned provider and model"
            ));
        };
        if let Err(reason) = model.persistent_reason() {
            return Err(format!(
                "bot {bot_id} enables persistent mode but model {} is unsupported: {reason}",
                model.id
            ));
        }
    }
    Ok(())
}

pub fn key_limits_json(
    providers: &std::collections::BTreeMap<String, ProviderRecord>,
) -> crate::json::Json {
    use crate::json::Json;
    let mut records = Vec::new();
    let mut zdr = Vec::new();
    for (provider_id, record) in providers {
        for key in &record.bot_keys {
            records.push(Json::object(vec![
                ("provider", Json::string(provider_id)),
                ("bot_id", Json::string(&key.bot_id)),
                ("key_ref", Json::string(&key.key_ref)),
                (
                    "provider_spend_limit_usd",
                    Json::from(key.provider_spend_limit_usd),
                ),
                ("limit_enforced_by", Json::string(&key.limit_enforced_by)),
                ("hutch_cap_usd", Json::from(key.hutch_cap_usd)),
            ]));
        }
        zdr.push(Json::object(vec![
            ("provider", Json::string(provider_id)),
            ("enabled", Json::from(record.zdr.enabled)),
            ("enforcement", Json::string(record.zdr.enforcement.as_str())),
            ("scope", Json::string(&record.zdr.scope)),
            (
                "excludes",
                Json::Array(record.zdr.excludes.iter().map(Json::string).collect()),
            ),
            ("note", Json::string(&record.zdr.note)),
        ]));
    }
    Json::object(vec![
        ("active", Json::from(true)),
        ("records", Json::Array(records)),
        ("zdr", Json::Array(zdr)),
    ])
}
