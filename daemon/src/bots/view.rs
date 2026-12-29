//! The JSON shape clients read for an assistant: its configuration, its model
//! choice from the router, and whether it is paused.

use std::collections::BTreeMap;
use std::path::Path;

use crate::json::Json;
use crate::provider::RouterConfig;

use super::config::{
    self, BotConfig, BotError, MAIN_BOT_ID, allowed_domains_json, load_optional, schedule_json,
};
use super::pause::{self, Pause};
use super::{model_json, router_model, triggers};

pub fn view_json(app_data: &Path, config: &BotConfig) -> Result<Json, String> {
    let pause = pause::read(app_data, &config.id)?;
    view_json_with(app_data, config, &pause)
}

fn view_json_with(app_data: &Path, config: &BotConfig, pause: &Pause) -> Result<Json, String> {
    let model = router_model(app_data, &config.id)?;
    Ok(view_json_parts(config, model.unwrap_or(Json::Null), pause))
}

fn model_for_router(router: Option<&RouterConfig>, bot_id: &str) -> Json {
    router
        .and_then(|router| router.bots.get(bot_id))
        .map(model_json)
        .unwrap_or(Json::Null)
}

fn view_json_parts(config: &BotConfig, model: Json, pause: &Pause) -> Json {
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
        ("paused", Json::from(pause.paused)),
        (
            "paused_since",
            Json::from(pause.since().map(str::to_string)),
        ),
        (
            "allowed_domains",
            allowed_domains_json(&config.allowed_domains),
        ),
    ])
}

fn view_json_cached(config: &BotConfig, router: Option<&RouterConfig>, pause: &Pause) -> Json {
    view_json_parts(config, model_for_router(router, &config.id), pause)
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
        ("paused", Json::from(false)),
        ("paused_since", Json::Null),
        ("allowed_domains", Json::Null),
    ])
}

fn implicit_main_view(app_data: &Path) -> Result<Json, String> {
    let model = router_model(app_data, MAIN_BOT_ID)?.unwrap_or(Json::Null);
    Ok(implicit_main_parts(model))
}

fn pause_of(pauses: &BTreeMap<String, Pause>, bot_id: &str) -> Pause {
    pauses.get(bot_id).cloned().unwrap_or_else(Pause::active)
}

fn pauses_for(app_data: &Path, configs: &[BotConfig]) -> BTreeMap<String, Pause> {
    let ids: Vec<String> = configs.iter().map(|config| config.id.clone()).collect();
    pause::read_for(app_data, &ids)
}

pub fn list_views(app_data: &Path) -> Result<Vec<Json>, String> {
    let configs = config::list(app_data)?;
    let pauses = pauses_for(app_data, &configs);
    let mut views: BTreeMap<String, Json> = BTreeMap::new();
    for config in &configs {
        let pause = pause_of(&pauses, &config.id);
        views.insert(config.id.clone(), view_json_with(app_data, config, &pause)?);
    }
    if !views.contains_key(MAIN_BOT_ID) {
        views.insert(MAIN_BOT_ID.to_string(), implicit_main_view(app_data)?);
    }
    Ok(views.into_values().collect())
}

pub(crate) fn list_views_cached(
    app_data: &Path,
    router: Option<&RouterConfig>,
) -> Result<Vec<Json>, String> {
    let configs = config::list(app_data)?;
    let pauses = pauses_for(app_data, &configs);
    let mut views: BTreeMap<String, Json> = BTreeMap::new();
    for config in &configs {
        let pause = pause_of(&pauses, &config.id);
        views.insert(config.id.clone(), view_json_cached(config, router, &pause));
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
    router: Option<&RouterConfig>,
) -> Result<Json, BotError> {
    if let Some(config) = load_optional(app_data, bot_id).map_err(BotError::invalid)? {
        let pause = pause::read(app_data, bot_id)
            .map_err(|error| BotError::new("internal_error", error))?;
        return Ok(view_json_cached(&config, router, &pause));
    }
    if bot_id == MAIN_BOT_ID {
        return Ok(implicit_main_parts(model_for_router(router, MAIN_BOT_ID)));
    }
    Err(BotError::new(
        "unknown_bot",
        format!("unknown bot {bot_id}"),
    ))
}
