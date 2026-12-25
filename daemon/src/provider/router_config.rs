use std::collections::BTreeMap;

use crate::json::Json;

use super::parse_json::{
    check_keys, optional_bool, optional_str, required_object, required_str, string_array,
};
use super::types::*;

pub fn parse_router_config(value: &Json) -> Result<RouterConfig, String> {
    check_keys(
        value,
        &[
            "contract_version",
            "provider_order",
            "difficulty_rules",
            "bots",
            "pinned_notes",
            "intent_checker",
            "context_management",
            "housekeeping",
            "roles",
            "off_peak",
        ],
        "router config",
    )?;
    super::context::validate_config(value.get("context_management"))?;
    validate_housekeeping(value.get("housekeeping"))?;
    Ok(RouterConfig {
        contract_version: required_str(value, "contract_version", "router config")?.to_string(),
        provider_order: string_array(value, "provider_order", "router config")?,
        difficulty_rules: parse_rules(required_object(
            value,
            "difficulty_rules",
            "router config",
        )?)?,
        bots: parse_bots(required_object(value, "bots", "router config")?)?,
        pinned_notes: parse_notes(required_object(value, "pinned_notes", "router config")?)?,
        intent_checker: parse_intent_checker(value.get("intent_checker"))?,
    })
}

fn validate_housekeeping(value: Option<&Json>) -> Result<(), String> {
    let Some(value) = value else {
        return Ok(());
    };
    if matches!(value, Json::Null) {
        return Ok(());
    }
    let entries = value
        .as_object()
        .ok_or_else(|| "router config: housekeeping must be an object".to_string())?;
    for (key, item) in entries {
        if is_pin_key(key) {
            return Err(pin_reason("housekeeping", key));
        }
        let Some(step) = item.as_object() else {
            return Err(format!(
                "router config: housekeeping has unknown field {key}"
            ));
        };
        if let Some((inner, _)) = step.iter().next() {
            if is_pin_key(inner) {
                return Err(pin_reason(&format!("housekeeping.{key}"), inner));
            }
            return Err(format!(
                "router config: housekeeping.{key} has unknown field {inner}"
            ));
        }
    }
    Ok(())
}

fn is_pin_key(key: &str) -> bool {
    matches!(key, "provider" | "model" | "provider_id" | "model_id")
}

fn pin_reason(path: &str, key: &str) -> String {
    format!(
        "router config: {path} may not pin {key} independently of the run's budget policy; housekeeping shares the run's budget and routes to the cheapest available tier"
    )
}

fn parse_intent_checker(value: Option<&Json>) -> Result<Option<IntentCheckerChoice>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    if matches!(value, Json::Null) {
        return Ok(None);
    }
    check_keys(value, &["provider", "model"], "intent_checker")?;
    let provider = required_str(value, "provider", "intent_checker")?;
    let model = required_str(value, "model", "intent_checker")?;
    if provider.is_empty() || model.is_empty() {
        return Err("intent_checker provider and model must not be empty".to_string());
    }
    Ok(Some(IntentCheckerChoice {
        provider: provider.to_string(),
        model: model.to_string(),
    }))
}

fn parse_rules(value: &Json) -> Result<Vec<DifficultyRule>, String> {
    let items = value
        .as_array()
        .ok_or_else(|| "difficulty_rules must be an array".to_string())?;
    items.iter().map(parse_rule).collect()
}

fn parse_rule(value: &Json) -> Result<DifficultyRule, String> {
    check_keys(
        value,
        &["id", "difficulty", "tier", "provider", "model", "reason"],
        "difficulty rule",
    )?;
    Ok(DifficultyRule {
        id: required_str(value, "id", "difficulty rule")?.to_string(),
        difficulty: required_str(value, "difficulty", "difficulty rule").and_then(|text| {
            Difficulty::parse(text).map_err(|error| format!("difficulty rule: {error}"))
        })?,
        tier: required_str(value, "tier", "difficulty rule").and_then(|text| {
            Tier::parse(text).map_err(|error| format!("difficulty rule: {error}"))
        })?,
        provider: optional_str(value, "provider", "difficulty rule")?.map(str::to_string),
        model: optional_str(value, "model", "difficulty rule")?.map(str::to_string),
        reason: required_str(value, "reason", "difficulty rule")?.to_string(),
    })
}

fn parse_bots(value: &Json) -> Result<BTreeMap<String, BotChoice>, String> {
    let entries = value
        .as_object()
        .ok_or_else(|| "bots must be an object".to_string())?;
    let mut bots = BTreeMap::new();
    for (bot_id, choice) in entries {
        if bot_id.is_empty() {
            return Err("bots: bot ids must not be empty".to_string());
        }
        bots.insert(bot_id.clone(), parse_bot_choice(choice)?);
    }
    Ok(bots)
}

fn parse_bot_choice(value: &Json) -> Result<BotChoice, String> {
    check_keys(
        value,
        &[
            "sticky",
            "provider",
            "model",
            "variant",
            "zdr",
            "persistent",
        ],
        "bot choice",
    )?;
    Ok(BotChoice {
        sticky: optional_bool(value, "sticky", "bot choice")?.unwrap_or(false),
        provider: optional_str(value, "provider", "bot choice")?.map(str::to_string),
        model: optional_str(value, "model", "bot choice")?.map(str::to_string),
        variant: optional_str(value, "variant", "bot choice")?.map(str::to_string),
        zdr: optional_bool(value, "zdr", "bot choice")?,
        persistent: optional_bool(value, "persistent", "bot choice")?.unwrap_or(false),
    })
}

fn parse_notes(value: &Json) -> Result<BTreeMap<String, String>, String> {
    let entries = value
        .as_object()
        .ok_or_else(|| "pinned_notes must be an object".to_string())?;
    let mut notes = BTreeMap::new();
    for (provider, note) in entries {
        let note = note
            .as_str()
            .ok_or_else(|| format!("pinned_notes.{provider} must be a string"))?;
        if note.is_empty() {
            return Err(format!("pinned_notes.{provider} must not be empty"));
        }
        notes.insert(provider.clone(), note.to_string());
    }
    Ok(notes)
}

fn rule_json(rule: &DifficultyRule) -> Json {
    Json::object(vec![
        ("id", Json::string(&rule.id)),
        ("difficulty", Json::string(rule.difficulty.as_str())),
        ("tier", Json::string(rule.tier.as_str())),
        ("provider", Json::from(rule.provider.clone())),
        ("model", Json::from(rule.model.clone())),
        ("reason", Json::string(&rule.reason)),
    ])
}

fn bot_choice_json(choice: &BotChoice) -> Json {
    Json::object(vec![
        ("sticky", Json::from(choice.sticky)),
        ("provider", Json::from(choice.provider.clone())),
        ("model", Json::from(choice.model.clone())),
        ("variant", Json::from(choice.variant.clone())),
        ("zdr", Json::from(choice.zdr)),
        ("persistent", Json::from(choice.persistent)),
    ])
}

pub fn router_config_to_json(config: &RouterConfig) -> Json {
    let rules = config.difficulty_rules.iter().map(rule_json).collect();
    let bots = config
        .bots
        .iter()
        .map(|(bot_id, choice)| (bot_id.clone(), bot_choice_json(choice)))
        .collect();
    let notes = config
        .pinned_notes
        .iter()
        .map(|(provider, note)| (provider.clone(), Json::string(note)))
        .collect();
    let mut entries: Vec<(String, Json)> = vec![
        (
            "contract_version".to_string(),
            Json::string(&config.contract_version),
        ),
        (
            "provider_order".to_string(),
            Json::Array(config.provider_order.iter().map(Json::string).collect()),
        ),
        ("difficulty_rules".to_string(), Json::Array(rules)),
        ("bots".to_string(), Json::Object(bots)),
        ("pinned_notes".to_string(), Json::Object(notes)),
    ];
    if let Some(checker) = &config.intent_checker {
        entries.push((
            "intent_checker".to_string(),
            Json::object(vec![
                ("provider", Json::string(&checker.provider)),
                ("model", Json::string(&checker.model)),
            ]),
        ));
    }
    Json::Object(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[test]
    fn housekeeping_pin_is_refused_at_parse_with_the_reason_named() {
        let base = r#"{"contract_version":"1.0.0","provider_order":[],"difficulty_rules":[],"bots":{},"pinned_notes":{}}"#;
        parse_router_config(&json::parse(base).expect("json")).expect("valid base");
        for (shape, field) in [
            (
                r#""housekeeping":{"condenser":{"provider":"p","model":"m"}}"#,
                "housekeeping.condenser",
            ),
            (
                r#""housekeeping":{"provider":"p","model":"m"}"#,
                "housekeeping",
            ),
        ] {
            let text = format!(
                "{{\"contract_version\":\"1.0.0\",\"provider_order\":[],\"difficulty_rules\":[],\"bots\":{{}},\"pinned_notes\":{{}},{shape}}}"
            );
            let error = parse_router_config(&json::parse(&text).expect("json"))
                .expect_err("independent housekeeping pin must be refused");
            assert!(error.contains(field), "{error}");
            assert!(
                error.contains("independently of the run's budget policy"),
                "{error}"
            );
        }
    }
}
