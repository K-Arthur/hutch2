//! Named bots: configuration, private memory files, and job-chat hand-offs.

pub mod config;
mod config_version;
pub mod delegates;
pub mod domains;
pub mod handoff;
pub mod lifecycle;
pub mod memory;
pub mod origin;
pub mod pause;
pub mod triggers;
mod view;

use std::path::Path;

use crate::json::Json;
use crate::provider::types::BotChoice;
use crate::provider::{
    RouterConfig, load_router_config, router_path, validate_router_config, write_router_config,
};

use config::{
    AllowedDomain, BotConfig, BotError, MemoryConfig, Schedule, bot_path, load_optional,
    parse_allowed_domains, parse_memory, parse_schedule, parse_tools, reject_unknown,
    required_string, validate_bot_id, validate_config,
};
pub use triggers::EventTrigger;
pub use view::{get_view, list_views, view_json};
pub(crate) use view::{get_view_cached, list_views_cached};

pub fn model_json(choice: &BotChoice) -> Json {
    Json::object(vec![
        ("sticky", Json::from(choice.sticky)),
        ("provider", Json::from(choice.provider.clone())),
        ("model", Json::from(choice.model.clone())),
        ("variant", Json::from(choice.variant.clone())),
        ("zdr", Json::from(choice.zdr)),
        ("persistent", Json::from(choice.persistent)),
    ])
}

pub fn parse_model(value: &Json) -> Result<BotChoice, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "model must be an object".to_string())?;
    reject_unknown(
        object,
        &[
            "sticky",
            "provider",
            "model",
            "variant",
            "zdr",
            "persistent",
        ],
    )?;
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
    let persistent = match value.get("persistent") {
        None | Some(Json::Null) => false,
        Some(Json::Bool(flag)) => *flag,
        Some(_) => return Err("model.persistent must be a boolean".to_string()),
    };
    Ok(BotChoice {
        sticky,
        provider: optional("provider")?,
        model: optional("model")?,
        variant: optional("variant")?,
        zdr,
        persistent,
    })
}

pub fn router_model(app_data: &Path, bot_id: &str) -> Result<Option<Json>, String> {
    if !router_path(app_data).exists() {
        return Ok(None);
    }
    let router = load_router_config(app_data)?;
    Ok(router.bots.get(bot_id).map(model_json))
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
    paused: Option<bool>,
    delegates: Option<Vec<String>>,
    allowed_domains: Option<Vec<AllowedDomain>>,
}

impl Fields {
    /// True when the request changes the pause and nothing else.
    fn only_pause(&self) -> bool {
        self.paused.is_some()
            && self.name.is_none()
            && self.face.is_none()
            && self.job_description.is_none()
            && self.persona.is_none()
            && self.tools.is_none()
            && self.workspace.is_none()
            && self.schedule.is_none()
            && self.triggers.is_none()
            && self.memory.is_none()
            && self.model.is_none()
            && self.delegates.is_none()
            && self.allowed_domains.is_none()
    }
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
        origin: Default::default(),
        delegates: fields.delegates.unwrap_or_default(),
        allowed_domains: fields.allowed_domains.unwrap_or_default(),
    };
    validate_config(&config).map_err(BotError::invalid)?;
    delegates::check(app_data, &config)?;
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
    if let Some(paused) = fields.paused.filter(|_| fields.only_pause()) {
        // A pause is runtime state: it must work even if the config would no
        // longer validate, and it does not rewrite the config file.
        set_pause(app_data, id, paused, false)?;
        return view_json(app_data, &existing).map_err(BotError::invalid);
    }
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
        origin: existing.origin,
        delegates: fields.delegates.unwrap_or(existing.delegates),
        allowed_domains: fields.allowed_domains.unwrap_or(existing.allowed_domains),
    };
    validate_config(&config).map_err(BotError::invalid)?;
    delegates::check(app_data, &config)?;
    config::save(app_data, &config).map_err(BotError::invalid)?;
    finish_router(app_data, router)?;
    if let Some(paused) = fields.paused {
        set_pause(app_data, id, paused, true)?;
    }
    view_json(app_data, &config).map_err(BotError::invalid)
}

/// Writes the pause state. `others_saved` says the request's other edits are
/// already on disk, so a failure must not read as "nothing happened".
fn set_pause(app_data: &Path, id: &str, paused: bool, others_saved: bool) -> Result<(), BotError> {
    pause::set(app_data, id, paused, &crate::time::now_rfc3339())
        .map(|_| ())
        .map_err(|error| {
            let note = if others_saved {
                "the other changes were saved, but the pause could not be written: "
            } else {
                ""
            };
            BotError::new("internal_error", format!("{note}{error}"))
        })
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
        "delegates",
        "allowed_domains",
    ];
    if create {
        allowed.push("id");
    } else {
        allowed.push("paused");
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
    let delegates = match body.get("delegates") {
        None => None,
        Some(value) => Some(
            parse_tools(Some(value))
                .map_err(|_| BotError::invalid("delegates must be an array of agent ids"))?,
        ),
    };
    let paused = match body.get("paused") {
        None => None,
        Some(Json::Bool(flag)) => Some(*flag),
        Some(_) => return Err(BotError::invalid("paused must be a boolean")),
    };
    let allowed_domains = parse_domain_field(body)?;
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
        paused,
        delegates,
        allowed_domains,
    })
}

fn parse_domain_field(body: &Json) -> Result<Option<Vec<AllowedDomain>>, BotError> {
    match body.get("allowed_domains") {
        None => Ok(None),
        Some(value) => parse_allowed_domains(Some(value))
            .map(Some)
            .map_err(BotError::invalid),
    }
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
