//! Named bots: configuration, private memory files, and job-chat hand-offs.

pub mod config;
pub mod handoff;
pub mod memory;
pub mod triggers;

use std::collections::BTreeMap;
use std::path::Path;

use crate::json::Json;
use crate::provider::types::BotChoice;
use crate::provider::{
    RouterConfig, load_router_config, router_path, validate_router_config, write_router_config,
};

use config::{
    BotConfig, BotError, MAIN_BOT_ID, MemoryConfig, Schedule, bot_path, load_optional,
    parse_memory, parse_schedule, parse_tools, reject_unknown, required_string, schedule_json,
    validate_bot_id, validate_config,
};
pub use triggers::EventTrigger;

pub fn model_json(choice: &BotChoice) -> Json {
    Json::object(vec![
        ("sticky", Json::from(choice.sticky)),
        ("provider", Json::from(choice.provider.clone())),
        ("model", Json::from(choice.model.clone())),
        ("variant", Json::from(choice.variant.clone())),
        ("zdr", Json::from(choice.zdr)),
    ])
}

pub fn parse_model(value: &Json) -> Result<BotChoice, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "model must be an object".to_string())?;
    reject_unknown(object, &["sticky", "provider", "model", "variant", "zdr"])?;
    let sticky = match value.get("sticky") {
        None | Some(Json::Null) => false,
        Some(Json::Bool(flag)) => *flag,
        Some(_) => return Err("model.sticky must be a boolean".to_string()),
    };
    let optional = |key: &str| -> Result<Option<String>, String> {
        match value.get(key) {
            None | Some(Json::Null) => Ok(None),
            Some(Json::String(text)) => Ok(Some(text.clone())),
            Some(_) => Err(format!("model.{key} must be a string or null")),
        }
    };
    let zdr = match value.get("zdr") {
        None | Some(Json::Null) => None,
        Some(Json::Bool(flag)) => Some(*flag),
        Some(_) => return Err("model.zdr must be a boolean or null".to_string()),
    };
    Ok(BotChoice {
        sticky,
        provider: optional("provider")?,
        model: optional("model")?,
        variant: optional("variant")?,
        zdr,
    })
}

pub fn router_model(app_data: &Path, bot_id: &str) -> Result<Option<Json>, String> {
    if !router_path(app_data).exists() {
        return Ok(None);
    }
    let router = load_router_config(app_data)?;
    Ok(router.bots.get(bot_id).map(model_json))
}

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

enum ModelEdit {
    Set(Json),
    Remove,
}

struct Fields {
    name: Option<String>,
    face: Option<String>,
    job_description: Option<String>,
    persona: Option<String>,
    tools: Option<Vec<String>>,
    workspace: Option<String>,
    schedule: Option<Schedule>,
    triggers: Option<Vec<EventTrigger>>,
    memory: Option<MemoryConfig>,
    model: Option<ModelEdit>,
}

pub fn create_from_json(app_data: &Path, body: &Json) -> Result<Json, BotError> {
    reject_body(body, true)?;
    let id = required_string(body, "id").map_err(BotError::invalid)?;
    validate_bot_id(&id).map_err(BotError::invalid)?;
    let fields = parse_fields(body)?;
    let router = prepare_router(app_data, &id, &fields)?;
    let config = BotConfig {
        id: id.clone(),
        name: fields
            .name
            .ok_or_else(|| BotError::invalid("name is required"))?,
        face: fields
            .face
            .ok_or_else(|| BotError::invalid("face is required"))?,
        job_description: fields
            .job_description
            .ok_or_else(|| BotError::invalid("job_description is required"))?,
        persona: fields
            .persona
            .ok_or_else(|| BotError::invalid("persona is required"))?,
        tools: fields
            .tools
            .ok_or_else(|| BotError::invalid("tools is required"))?,
        workspace: fields
            .workspace
            .ok_or_else(|| BotError::invalid("workspace is required"))?,
        schedule: fields
            .schedule
            .ok_or_else(|| BotError::invalid("schedule is required"))?,
        triggers: fields.triggers.unwrap_or_default(),
        memory: fields.memory.unwrap_or_default(),
    };
    validate_config(&config).map_err(BotError::invalid)?;
    if bot_path(app_data, &id).exists() {
        return Err(BotError::new(
            "bot_exists",
            format!("bot {id} already exists"),
        ));
    }
    config::save(app_data, &config).map_err(BotError::invalid)?;
    finish_router(app_data, router)?;
    view_json(app_data, &config).map_err(BotError::invalid)
}

pub fn patch_from_json(app_data: &Path, id: &str, body: &Json) -> Result<Json, BotError> {
    if validate_bot_id(id).is_err() {
        return Err(BotError::new("unknown_bot", format!("unknown bot {id}")));
    }
    let existing = load_optional(app_data, id)
        .map_err(BotError::invalid)?
        .ok_or_else(|| BotError::new("unknown_bot", format!("unknown bot {id}")))?;
    reject_body(body, false)?;
    let fields = parse_fields(body)?;
    let router = prepare_router(app_data, id, &fields)?;
    let config = BotConfig {
        id: existing.id.clone(),
        name: fields.name.unwrap_or(existing.name),
        face: fields.face.unwrap_or(existing.face),
        job_description: fields.job_description.unwrap_or(existing.job_description),
        persona: fields.persona.unwrap_or(existing.persona),
        tools: fields.tools.unwrap_or(existing.tools),
        workspace: fields.workspace.unwrap_or(existing.workspace),
        schedule: fields.schedule.unwrap_or(existing.schedule),
        triggers: fields.triggers.unwrap_or(existing.triggers),
        memory: fields.memory.unwrap_or(existing.memory),
    };
    validate_config(&config).map_err(BotError::invalid)?;
    config::save(app_data, &config).map_err(BotError::invalid)?;
    finish_router(app_data, router)?;
    view_json(app_data, &config).map_err(BotError::invalid)
}

fn reject_body(body: &Json, create: bool) -> Result<(), BotError> {
    let value = body
        .as_object()
        .ok_or_else(|| BotError::invalid("the body must be an object"))?;
    let mut allowed = vec![
        "name",
        "face",
        "job_description",
        "persona",
        "tools",
        "workspace",
        "schedule",
        "triggers",
        "memory",
        "model",
    ];
    if create {
        allowed.push("id");
    }
    reject_unknown(value, &allowed).map_err(BotError::invalid)?;
    if !create && value.is_empty() {
        return Err(BotError::new("empty_patch", "nothing to edit"));
    }
    Ok(())
}

fn parse_fields(body: &Json) -> Result<Fields, BotError> {
    let string_field = |key: &str| -> Result<Option<String>, BotError> {
        match body.get(key) {
            None => Ok(None),
            Some(Json::String(text)) => Ok(Some(text.clone())),
            Some(_) => Err(BotError::invalid(format!("{key} must be a string"))),
        }
    };
    let tools = match body.get("tools") {
        None => None,
        Some(value) => Some(parse_tools(Some(value)).map_err(BotError::invalid)?),
    };
    let schedule = match body.get("schedule") {
        None => None,
        Some(value) => Some(parse_schedule(Some(value)).map_err(BotError::invalid)?),
    };
    let triggers = match body.get("triggers") {
        None => None,
        Some(value) => Some(triggers::parse_list(Some(value)).map_err(BotError::invalid)?),
    };
    let memory = match body.get("memory") {
        None => None,
        Some(value) => Some(parse_memory(Some(value)).map_err(BotError::invalid)?),
    };
    let model = match body.get("model") {
        None => None,
        Some(Json::Null) => Some(ModelEdit::Remove),
        Some(value) => Some(ModelEdit::Set(value.clone())),
    };
    Ok(Fields {
        name: string_field("name")?,
        face: string_field("face")?,
        job_description: string_field("job_description")?,
        persona: string_field("persona")?,
        tools,
        workspace: string_field("workspace")?,
        schedule,
        triggers,
        memory,
        model,
    })
}

fn prepare_router(
    app_data: &Path,
    bot_id: &str,
    fields: &Fields,
) -> Result<Option<RouterConfig>, BotError> {
    let Some(edit) = &fields.model else {
        return Ok(None);
    };
    if !router_path(app_data).exists() {
        return Err(BotError::new(
            "router_config_unavailable",
            "router.json is missing; configure a provider first",
        ));
    }
    let mut router = load_router_config(app_data).map_err(BotError::invalid)?;
    match edit {
        ModelEdit::Set(value) => {
            let choice = parse_model(value).map_err(BotError::invalid)?;
            router.bots.insert(bot_id.to_string(), choice);
        }
        ModelEdit::Remove => {
            router.bots.remove(bot_id);
        }
    }
    let providers = crate::provider::load_providers(app_data).map_err(BotError::invalid)?;
    validate_router_config(&router, &providers)
        .map_err(|error| BotError::new("invalid_model", error))?;
    Ok(Some(router))
}

fn finish_router(app_data: &Path, router: Option<RouterConfig>) -> Result<(), BotError> {
    match router {
        Some(router) => write_router_config(app_data, &router)
            .map(|_| ())
            .map_err(|error| BotError::new("invalid_model", error)),
        None => Ok(()),
    }
}
