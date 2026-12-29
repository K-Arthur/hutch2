//! Export: selected agents and a conversation preset as a signed package.

use std::path::Path;

use crate::bots::config::{BotConfig, load_optional, schedule_json};
use crate::json::Json;
use crate::provider::CredentialStore;
use crate::versions::BOT_PACKAGE_FORMAT_VERSION;

use super::format::{FORMAT, Template, permission_profile};
use super::{PackageError, signing};

#[derive(Clone, Debug)]
pub struct EntrySpec {
    pub kind: String,
    pub title: String,
    pub lead: String,
    pub members: Vec<String>,
    pub mention_rule: String,
    pub opening_message: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ExportRequest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub agent_ids: Vec<String>,
    pub entry: EntrySpec,
    pub skills: Vec<String>,
}

/// The signed package and its digest. `scrub` is the secret scrubber: a
/// package whose text it would change holds a saved secret and is refused.
pub fn export(
    app_data: &Path,
    credentials: &dyn CredentialStore,
    scrub: &dyn Fn(&Json) -> Json,
    request: &ExportRequest,
) -> Result<(Json, String), PackageError> {
    for skill in &request.skills {
        crate::skills::validate_skill_id(skill).map_err(|_| {
            PackageError::new(400, "invalid_export", "skills must be a list of skill ids")
        })?;
    }
    let configs = load_agents(app_data, &request.agent_ids)?;
    let templates: Vec<Template> = configs
        .iter()
        .map(|config| template_of(config, &request.agent_ids))
        .collect();
    let key = signing::publisher_key(credentials).map_err(PackageError::internal)?;
    let unsigned = Json::object(vec![
        ("format", Json::string(FORMAT)),
        ("format_version", Json::string(BOT_PACKAGE_FORMAT_VERSION)),
        (
            "manifest",
            Json::object(vec![
                ("id", Json::string(&request.id)),
                ("name", Json::string(&request.name)),
                ("version", Json::string(&request.version)),
                ("publisher_key", Json::string(signing::public_hex(&key))),
                ("created_at", Json::string(crate::time::now_rfc3339())),
            ]),
        ),
        (
            "agents",
            Json::Array(templates.iter().map(template_json).collect()),
        ),
        ("entry", entry_json(&request.entry)),
        ("permission_profile", permission_profile(&templates)),
        (
            "skills",
            Json::Array(request.skills.iter().map(Json::string).collect()),
        ),
    ]);
    if scrub(&unsigned) != unsigned {
        return Err(PackageError::new(
            422,
            "package_contains_secret",
            "an agent's text holds a value saved as a secret; remove it before exporting",
        ));
    }
    let signature = signing::sign(&key, &unsigned);
    let Json::Object(mut entries) = unsigned else {
        return Err(PackageError::internal("the package is not an object"));
    };
    entries.push(("signature".to_string(), Json::string(signature)));
    let package = Json::Object(entries);
    super::parse(&package)?;
    let digest = super::canonical::digest(&package);
    Ok((package, digest))
}

fn load_agents(app_data: &Path, ids: &[String]) -> Result<Vec<BotConfig>, PackageError> {
    if ids.is_empty() || ids.len() > super::format::MAX_TEMPLATES {
        return Err(PackageError::new(
            400,
            "invalid_export",
            "export 1 to 8 agents",
        ));
    }
    let mut configs = Vec::new();
    for id in ids {
        let config = load_optional(app_data, id)
            .map_err(PackageError::internal)?
            .ok_or_else(|| PackageError::new(404, "unknown_bot", format!("unknown agent {id}")))?;
        if crate::bots::lifecycle::is_archived(app_data, id).map_err(PackageError::internal)? {
            return Err(PackageError::new(
                409,
                "agent_archived",
                format!("agent {id} is archived"),
            ));
        }
        configs.push(config);
    }
    Ok(configs)
}

/// Only the spec travels: no workspace, memory, grants, triggers or model
/// choice. Delegates outside the export are left off.
fn template_of(config: &BotConfig, exported: &[String]) -> Template {
    Template {
        template_id: config.id.clone(),
        name: config.name.clone(),
        face: config.face.clone(),
        job_description: config.job_description.clone(),
        persona: config.persona.clone(),
        tools: config.tools.clone(),
        schedule: config.schedule.clone(),
        delegates: config
            .delegates
            .iter()
            .filter(|id| exported.contains(id))
            .cloned()
            .collect(),
    }
}

pub(super) fn template_json(template: &Template) -> Json {
    let list = |items: &[String]| Json::Array(items.iter().map(Json::string).collect());
    Json::object(vec![
        ("template_id", Json::string(&template.template_id)),
        ("name", Json::string(&template.name)),
        ("face", Json::string(&template.face)),
        ("job_description", Json::string(&template.job_description)),
        ("persona", Json::string(&template.persona)),
        ("tools", list(&template.tools)),
        ("schedule", schedule_json(&template.schedule)),
        ("delegates", list(&template.delegates)),
    ])
}

fn entry_json(entry: &EntrySpec) -> Json {
    Json::object(vec![
        ("kind", Json::string(&entry.kind)),
        ("title", Json::string(&entry.title)),
        ("lead", Json::string(&entry.lead)),
        (
            "members",
            Json::Array(entry.members.iter().map(Json::string).collect()),
        ),
        ("mention_rule", Json::string(&entry.mention_rule)),
        ("opening_message", Json::from(entry.opening_message.clone())),
    ])
}

impl ExportRequest {
    /// `{id, name, version, agent_ids, entry, skills?}`; unknown keys refused.
    pub fn from_json(body: &Json) -> Result<Self, PackageError> {
        let invalid = |message: String| PackageError::new(400, "invalid_export", message);
        let object = body
            .as_object()
            .ok_or_else(|| invalid("the body must be an object".to_string()))?;
        crate::bots::config::reject_unknown(
            object,
            &["id", "name", "version", "agent_ids", "entry", "skills"],
        )
        .map_err(invalid)?;
        let entry = body
            .get("entry")
            .ok_or_else(|| invalid("entry is required".to_string()))?;
        let entry_object = entry
            .as_object()
            .ok_or_else(|| invalid("entry must be an object".to_string()))?;
        crate::bots::config::reject_unknown(
            entry_object,
            &[
                "kind",
                "title",
                "lead",
                "members",
                "mention_rule",
                "opening_message",
            ],
        )
        .map_err(invalid)?;
        Ok(Self {
            id: text(body, "id").map_err(invalid)?,
            name: text(body, "name").map_err(invalid)?,
            version: text(body, "version").map_err(invalid)?,
            agent_ids: list(body, "agent_ids").map_err(invalid)?,
            entry: EntrySpec {
                kind: text(entry, "kind").map_err(invalid)?,
                title: text(entry, "title").map_err(invalid)?,
                lead: text(entry, "lead").map_err(invalid)?,
                members: list(entry, "members").map_err(invalid)?,
                mention_rule: match entry.get("mention_rule") {
                    None => "lead".to_string(),
                    Some(_) => text(entry, "mention_rule").map_err(invalid)?,
                },
                opening_message: entry
                    .get("opening_message")
                    .and_then(Json::as_str)
                    .map(str::to_string),
            },
            skills: list(body, "skills").map_err(invalid)?,
        })
    }
}

fn text(value: &Json, key: &str) -> Result<String, String> {
    value
        .get(key)
        .and_then(Json::as_str)
        .filter(|text| !text.trim().is_empty())
        .map(str::to_string)
        .ok_or_else(|| format!("{key} must be non-empty text"))
}

fn list(value: &Json, key: &str) -> Result<Vec<String>, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(Vec::new()),
        Some(items) => crate::bots::config::parse_tools(Some(items))
            .map_err(|_| format!("{key} must be a list of ids")),
    }
}
