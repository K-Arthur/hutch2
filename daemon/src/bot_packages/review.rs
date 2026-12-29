//! Review: what installing a package would do, in plain words, before
//! anything is created. The install route takes the digest shown here and
//! refuses a file that no longer matches it.

use std::path::Path;

use crate::bots::config::Schedule;
use crate::json::Json;
use crate::provider::CredentialStore;

use super::format::{Package, Template, parse_version, skill_id_of_tool};
use super::{PackageError, agent_id, registry, signing};

/// What installing this file would be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Install,
    Update,
    AlreadyInstalled,
    OlderVersion,
    PublisherChanged,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Update => "update",
            Self::AlreadyInstalled => "already_installed",
            Self::OlderVersion => "older_version",
            Self::PublisherChanged => "publisher_changed",
        }
    }
}

pub fn action(app_data: &Path, package: &Package) -> Result<Action, PackageError> {
    let manifest = &package.manifest;
    let Some(installed) = registry::read(app_data, &manifest.id)? else {
        return Ok(Action::Install);
    };
    if installed.publisher_key != manifest.publisher_key {
        return Ok(Action::PublisherChanged);
    }
    let have = parse_version(&installed.version);
    let offered = parse_version(&manifest.version);
    Ok(match offered.cmp(&have) {
        std::cmp::Ordering::Greater => Action::Update,
        std::cmp::Ordering::Equal => Action::AlreadyInstalled,
        std::cmp::Ordering::Less => Action::OlderVersion,
    })
}

/// Verifies the file and describes it. A file whose signature fails is an
/// error, never a review.
pub fn review(
    app_data: &Path,
    credentials: &dyn CredentialStore,
    value: &Json,
) -> Result<Json, PackageError> {
    let package = super::verified(value)?;
    let action = action(app_data, &package)?;
    let own = signing::own_public_key(credentials).map_err(PackageError::internal)?;
    let manifest = &package.manifest;
    let (missing, taken) = gaps(app_data, &package, action);
    Ok(Json::object(vec![
        ("package_id", Json::string(&manifest.id)),
        ("name", Json::string(&manifest.name)),
        ("version", Json::string(&manifest.version)),
        ("digest", Json::string(super::canonical::digest(value))),
        ("action", Json::string(action.as_str())),
        (
            "publisher",
            publisher(manifest.publisher_key.as_str(), own.as_deref()),
        ),
        (
            "agents",
            Json::Array(
                package
                    .templates
                    .iter()
                    .map(|item| agent_json(&manifest.id, item))
                    .collect(),
            ),
        ),
        ("entry", entry_json(&package)),
        (
            "permission_profile",
            value
                .get("permission_profile")
                .cloned()
                .unwrap_or(Json::Null),
        ),
        (
            "permission_words",
            Json::Array(words(&package).into_iter().map(Json::string).collect()),
        ),
        (
            "missing_skills",
            Json::Array(missing.into_iter().map(Json::string).collect()),
        ),
        (
            "conflicts",
            Json::Array(taken.into_iter().map(Json::string).collect()),
        ),
    ]))
}

/// Skills the package names that are not installed, and agent ids it would
/// make that already exist.
fn gaps(app_data: &Path, package: &Package, action: Action) -> (Vec<String>, Vec<String>) {
    let missing = package
        .skills
        .iter()
        .filter(|skill| !crate::skills::skill_exists(app_data, skill))
        .cloned()
        .collect();
    let taken = package
        .templates
        .iter()
        .map(|template| agent_id(&package.manifest.id, &template.template_id))
        .filter(|id| {
            action == Action::Install
                && crate::bots::config::bot_path(app_data, id).exists()
                && !super::agents::restorable(app_data, &package.manifest.id, id)
        })
        .collect();
    (missing, taken)
}

fn publisher(key: &str, own: Option<&str>) -> Json {
    Json::object(vec![
        ("key", Json::string(key)),
        ("fingerprint", Json::string(signing::fingerprint(key))),
        ("yours", Json::from(own == Some(key))),
    ])
}

fn agent_json(package_id: &str, template: &Template) -> Json {
    let list = |items: &[String]| Json::Array(items.iter().map(Json::string).collect());
    Json::object(vec![
        ("template_id", Json::string(&template.template_id)),
        (
            "agent_id",
            Json::string(agent_id(package_id, &template.template_id)),
        ),
        ("name", Json::string(&template.name)),
        ("face", Json::string(&template.face)),
        ("job_description", Json::string(&template.job_description)),
        ("persona", Json::string(&template.persona)),
        ("tools", list(&template.tools)),
        (
            "schedule",
            crate::bots::config::schedule_json(&template.schedule),
        ),
        (
            "starts_paused",
            Json::from(template.schedule != Schedule::Manual),
        ),
        (
            "delegates",
            Json::Array(
                template
                    .delegates
                    .iter()
                    .map(|target| Json::string(agent_id(package_id, target)))
                    .collect(),
            ),
        ),
    ])
}

fn entry_json(package: &Package) -> Json {
    let entry = &package.entry;
    let id = |template: &str| Json::string(agent_id(&package.manifest.id, template));
    Json::object(vec![
        ("kind", Json::string(&entry.kind)),
        ("title", Json::string(&entry.title)),
        ("lead", id(&entry.lead)),
        (
            "members",
            Json::Array(entry.members.iter().map(|item| id(item)).collect()),
        ),
        ("mention_rule", Json::string(&entry.mention_rule)),
        ("opening_message", Json::from(entry.opening_message.clone())),
    ])
}

/// One sentence per thing the package asks for, then what never changes.
pub fn words(package: &Package) -> Vec<String> {
    let mut lines = Vec::new();
    for template in &package.templates {
        let tools = if template.tools.is_empty() {
            "no tools".to_string()
        } else {
            template
                .tools
                .iter()
                .map(|tool| tool_words(tool))
                .collect::<Vec<_>>()
                .join(", ")
        };
        lines.push(format!("{} can {tools}.", template.name));
        if let Schedule::Cron {
            expression,
            timezone,
        } = &template.schedule
        {
            lines.push(format!(
                "{} runs on its own on the schedule {expression} ({timezone}); it is added paused until you start it.",
                template.name
            ));
        }
        for target in &template.delegates {
            let name = package
                .template(target)
                .map_or(target.as_str(), |item| item.name.as_str());
            lines.push(format!("{} can hand a sub-task to {name}.", template.name));
        }
    }
    lines.push("Each agent gets its own new workspace folder and empty memory.".to_string());
    lines.push("Every action still goes through your own rules and approvals; installing cannot loosen them.".to_string());
    lines
}

fn tool_words(tool: &str) -> String {
    if let Some(skill) = skill_id_of_tool(tool) {
        return format!("use the {skill} skill");
    }
    match tool {
        "read_file" | "list_dir" | "glob" | "grep" => "read files in its workspace".to_string(),
        "write_file" | "edit_file" | "create_file" => "change files in its workspace".to_string(),
        "shell" => "run commands in its workspace".to_string(),
        "web_fetch" | "fetch" => "read web pages".to_string(),
        "web_search" => "search the web".to_string(),
        "http_request" => "send web requests".to_string(),
        "delegate" => "hand sub-tasks to other agents".to_string(),
        other => format!("use the {other} tool"),
    }
}
