//! The JSON shape clients read for an assistant: its configuration and its
//! model choice from the router.

use std::collections::BTreeMap;
use std::path::Path;

use crate::json::Json;

use super::config::{self, BotConfig, BotError, MAIN_BOT_ID, load_optional, schedule_json};
use super::{model_json, router_model, triggers};

pub fn view_json(app_data: &Path, config: &BotConfig) -> Result<Json, String> {
    let model = router_model(app_data, &config.id)?;
    Ok(view_json_parts(config, model.unwrap_or(Json::Null)))
}

fn model_for_router(router: Option<&crate::provider::RouterConfig>, bot_id: &str) -> Json {
    router
        .and_then(|router| router.bots.get(bot_id))
        .map(model_json)
        .unwrap_or(Json::Null)
}

fn view_json_parts(config: &BotConfig, model: Json) -> Json {
    Json::object(vec![
        ("id", Json::string(&config.id)),
        ("configured", Json::from(true)),
        ("name", Json::string(&config.name)),
        ("face", Json::string(&config.face)),
        ("job_description", Json::string(&config.job_description)),
        ("persona", Json::string(&config.persona)),
        (
            "tools",
            Json::Array(config.tools.iter().map(Json::string).collect()),
        ),
        ("workspace", Json::string(&config.workspace)),
        ("schedule", schedule_json(&config.schedule)),
        ("triggers", triggers::list_json(&config.triggers)),
        (
            "memory",
            Json::object(vec![(
                "shared_with",
                Json::Array(config.memory.shared_with.iter().map(Json::string).collect()),
            )]),
        ),
        ("model", model),
    ])
}

pub(crate) fn view_json_cached(
    config: &BotConfig,
    router: Option<&crate::provider::RouterConfig>,
) -> Json {
    view_json_parts(config, model_for_router(router, &config.id))
}

fn implicit_main_parts(model: Json) -> Json {
    Json::object(vec![
        ("id", Json::string(MAIN_BOT_ID)),
        ("configured", Json::from(false)),
        ("name", Json::string("Hutch")),
        ("face", Json::string("hutch")),
        ("job_description", Json::string("Hutch's main assistant")),
        ("persona", Json::Null),
        ("tools", Json::Null),
        ("workspace", Json::Null),
        ("schedule", Json::Null),
        ("triggers", Json::Null),
        ("memory", Json::Null),
        ("model", model),
    ])
}

fn implicit_main_view(app_data: &Path) -> Result<Json, String> {
    let model = router_model(app_data, MAIN_BOT_ID)?.unwrap_or(Json::Null);
    Ok(implicit_main_parts(model))
}

pub fn list_views(app_data: &Path) -> Result<Vec<Json>, String> {
    let mut views: BTreeMap<String, Json> = BTreeMap::new();
    for config in config::list(app_data)? {
        views.insert(config.id.clone(), view_json(app_data, &config)?);
    }
    if !views.contains_key(MAIN_BOT_ID) {
        views.insert(MAIN_BOT_ID.to_string(), implicit_main_view(app_data)?);
    }
    Ok(views.into_values().collect())
}

pub(crate) fn list_views_cached(
    app_data: &Path,
    router: Option<&crate::provider::RouterConfig>,
) -> Result<Vec<Json>, String> {
    let mut views: BTreeMap<String, Json> = BTreeMap::new();
    for config in config::list(app_data)? {
        views.insert(config.id.clone(), view_json_cached(&config, router));
    }
    if !views.contains_key(MAIN_BOT_ID) {
        views.insert(
            MAIN_BOT_ID.to_string(),
            implicit_main_parts(model_for_router(router, MAIN_BOT_ID)),
        );
    }
    Ok(views.into_values().collect())
}

pub fn get_view(app_data: &Path, bot_id: &str) -> Result<Json, BotError> {
    if let Some(config) = load_optional(app_data, bot_id).map_err(BotError::invalid)? {
        return view_json(app_data, &config).map_err(BotError::invalid);
    }
    if bot_id == MAIN_BOT_ID {
        return implicit_main_view(app_data).map_err(BotError::invalid);
    }
    Err(BotError::new(
        "unknown_bot",
        format!("unknown bot {bot_id}"),
    ))
}

pub(crate) fn get_view_cached(
    app_data: &Path,
    bot_id: &str,
    router: Option<&crate::provider::RouterConfig>,
) -> Result<Json, BotError> {
    if let Some(config) = load_optional(app_data, bot_id).map_err(BotError::invalid)? {
        return Ok(view_json_cached(&config, router));
    }
    if bot_id == MAIN_BOT_ID {
        return Ok(implicit_main_parts(model_for_router(router, MAIN_BOT_ID)));
    }
    Err(BotError::new(
        "unknown_bot",
        format!("unknown bot {bot_id}"),
    ))
}
