//! The bot package file: its fields, its limits, and a strict parse.
//!
//! A package holds agent templates, an entry conversation preset, the
//! permission profile those templates need, skill references and a
//! signature. Every object rejects keys it does not list, so memory,
//! credentials, workspace paths, transcripts or standing rules cannot ride
//! along under another name, and the stated permission profile must equal the
//! one the templates imply, so a package cannot show less than it asks for.

use crate::bots::config::{Schedule, parse_schedule, parse_tools, reject_unknown, validate_bot_id};
use crate::json::Json;
use crate::versions::BOT_PACKAGE_FORMAT_VERSION;

use super::PackageError;

pub const FORMAT: &str = "hutch.bot-package";
/// The largest package file accepted, in bytes.
pub const MAX_PACKAGE_BYTES: usize = 256 * 1024;
/// Agent templates one package may hold.
pub const MAX_TEMPLATES: usize = 8;
const MAX_TEXT_BYTES: usize = 8 * 1024;
const MAX_SKILLS: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub publisher_key: String,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    pub template_id: String,
    pub name: String,
    pub face: String,
    pub job_description: String,
    pub persona: String,
    pub tools: Vec<String>,
    pub schedule: Schedule,
    pub delegates: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub kind: String,
    pub title: String,
    pub lead: String,
    pub members: Vec<String>,
    pub mention_rule: String,
    pub opening_message: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Package {
    pub manifest: Manifest,
    pub templates: Vec<Template>,
    pub entry: Entry,
    pub skills: Vec<String>,
    pub raw: Json,
}

impl Package {
    pub fn template(&self, id: &str) -> Option<&Template> {
        self.templates.iter().find(|item| item.template_id == id)
    }
}

pub fn parse(value: &Json) -> Result<Package, PackageError> {
    let invalid = |message: String| PackageError::new(422, "invalid_package", message);
    check_envelope(value)?;
    let manifest = parse_manifest(field(value, "manifest")?).map_err(invalid)?;
    let templates = parse_templates(field(value, "agents")?).map_err(invalid)?;
    let entry = parse_entry(field(value, "entry")?).map_err(invalid)?;
    let skills = parse_tools(Some(field(value, "skills")?))
        .map_err(|_| invalid("skills must be a list of skill ids".to_string()))?;
    if skills.len() > MAX_SKILLS {
        return Err(invalid(format!(
            "a package names at most {MAX_SKILLS} skills"
        )));
    }
    let package = Package {
        manifest,
        templates,
        entry,
        skills,
        raw: value.clone(),
    };
    check_links(&package).map_err(invalid)?;
    let stated = super::canonical::sorted(field(value, "permission_profile")?);
    if stated != super::canonical::sorted(&permission_profile(&package.templates)) {
        return Err(invalid(
            "the stated permission profile does not match what the agents use".to_string(),
        ));
    }
    Ok(package)
}

/// Size, repeated keys, the top-level keys and the format line.
fn check_envelope(value: &Json) -> Result<(), PackageError> {
    let invalid = |message: String| PackageError::new(422, "invalid_package", message);
    if value.to_string().len() > MAX_PACKAGE_BYTES {
        return Err(PackageError::new(
            413,
            "package_too_large",
            format!("a package is at most {} KiB", MAX_PACKAGE_BYTES / 1024),
        ));
    }
    if super::canonical::has_duplicate_keys(value) {
        return Err(invalid("the package repeats a key".to_string()));
    }
    let object = value
        .as_object()
        .ok_or_else(|| invalid("the package must be an object".to_string()))?;
    reject_unknown(
        object,
        &[
            "format",
            "format_version",
            "manifest",
            "agents",
            "entry",
            "permission_profile",
            "skills",
            "signature",
        ],
    )
    .map_err(invalid)?;
    if text(value, "format").as_deref() != Some(FORMAT)
        || text(value, "format_version").as_deref() != Some(BOT_PACKAGE_FORMAT_VERSION)
    {
        return Err(invalid(format!(
            "this is not a {FORMAT} {BOT_PACKAGE_FORMAT_VERSION} file"
        )));
    }
    Ok(())
}

/// What the templates need, in a fixed order: each tool any agent uses, and
/// each delegation one agent may make to another.
pub fn permission_profile(templates: &[Template]) -> Json {
    let mut tools: Vec<String> = templates
        .iter()
        .flat_map(|item| item.tools.clone())
        .collect();
    tools.sort();
    tools.dedup();
    let mut delegation: Vec<(String, String)> = templates
        .iter()
        .flat_map(|item| {
            item.delegates
                .iter()
                .map(|target| (item.template_id.clone(), target.clone()))
        })
        .collect();
    delegation.sort();
    Json::object(vec![
        (
            "tools",
            Json::Array(tools.iter().map(Json::string).collect()),
        ),
        (
            "delegation",
            Json::Array(
                delegation
                    .iter()
                    .map(|(from, to)| {
                        Json::object(vec![("from", Json::string(from)), ("to", Json::string(to))])
                    })
                    .collect(),
            ),
        ),
    ])
}

fn parse_manifest(value: &Json) -> Result<Manifest, String> {
    let object = value.as_object().ok_or("manifest must be an object")?;
    reject_unknown(
        object,
        &["id", "name", "version", "publisher_key", "created_at"],
    )?;
    let manifest = Manifest {
        id: bounded(value, "id")?,
        name: bounded(value, "name")?,
        version: bounded(value, "version")?,
        publisher_key: bounded(value, "publisher_key")?,
        created_at: bounded(value, "created_at")?,
    };
    validate_bot_id(&manifest.id).map_err(|_| "manifest.id must be a short id".to_string())?;
    if parse_version(&manifest.version).is_none() {
        return Err("manifest.version must be MAJOR.MINOR.PATCH".to_string());
    }
    let key = &manifest.publisher_key;
    if key.len() != 64 || !key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("manifest.publisher_key must be a 32-byte hex key".to_string());
    }
    Ok(manifest)
}

fn parse_templates(value: &Json) -> Result<Vec<Template>, String> {
    let items = value.as_array().ok_or("agents must be a list")?;
    if items.is_empty() || items.len() > MAX_TEMPLATES {
        return Err(format!("a package holds 1 to {MAX_TEMPLATES} agents"));
    }
    let mut templates: Vec<Template> = Vec::new();
    for item in items {
        let template = parse_template(item)?;
        if templates
            .iter()
            .any(|seen| seen.template_id == template.template_id)
        {
            return Err(format!("agent {} appears twice", template.template_id));
        }
        templates.push(template);
    }
    Ok(templates)
}

fn parse_template(value: &Json) -> Result<Template, String> {
    let object = value.as_object().ok_or("each agent must be an object")?;
    reject_unknown(
        object,
        &[
            "template_id",
            "name",
            "face",
            "job_description",
            "persona",
            "tools",
            "schedule",
            "delegates",
        ],
    )?;
    let template = Template {
        template_id: bounded(value, "template_id")?,
        name: bounded(value, "name")?,
        face: bounded(value, "face")?,
        job_description: bounded(value, "job_description")?,
        persona: bounded(value, "persona")?,
        tools: parse_tools(value.get("tools"))?,
        schedule: parse_schedule(value.get("schedule"))?,
        delegates: parse_tools(value.get("delegates"))
            .map_err(|_| "delegates must be a list of agent ids".to_string())?,
    };
    validate_bot_id(&template.template_id)?;
    Ok(template)
}

fn parse_entry(value: &Json) -> Result<Entry, String> {
    let object = value.as_object().ok_or("entry must be an object")?;
    reject_unknown(
        object,
        &[
            "kind",
            "title",
            "lead",
            "members",
            "mention_rule",
            "opening_message",
        ],
    )?;
    let opening_message = match value.get("opening_message") {
        None | Some(Json::Null) => None,
        Some(Json::String(text)) if text.len() <= MAX_TEXT_BYTES => Some(text.clone()),
        Some(_) => return Err("entry.opening_message must be text up to 8 KiB".to_string()),
    };
    let entry = Entry {
        kind: bounded(value, "kind")?,
        title: bounded(value, "title")?,
        lead: bounded(value, "lead")?,
        members: parse_tools(value.get("members"))
            .map_err(|_| "entry.members must be a list of agent ids".to_string())?,
        mention_rule: bounded(value, "mention_rule")?,
        opening_message,
    };
    if entry.kind != "dm" && entry.kind != "group" {
        return Err("entry.kind must be dm or group".to_string());
    }
    if entry.mention_rule != "lead" && entry.mention_rule != "mentions_only" {
        return Err("entry.mention_rule must be lead or mentions_only".to_string());
    }
    Ok(entry)
}

/// Delegates and the entry name agents of this package; a delegate is never
/// wider than the agent that lists it; a dm has one agent and a group 2 to 8.
fn check_links(package: &Package) -> Result<(), String> {
    for template in &package.templates {
        if let Some(skill) = template
            .tools
            .iter()
            .filter_map(|tool| tool.strip_prefix("skill."))
            .find(|skill| !package.skills.iter().any(|listed| listed == skill))
        {
            return Err(format!(
                "{} uses skill {skill}, which skills does not list",
                template.template_id
            ));
        }
        if template.delegates.len() > crate::bots::delegates::MAX_DELEGATES {
            return Err(format!("{} lists too many delegates", template.template_id));
        }
        for target in &template.delegates {
            let delegate = package
                .template(target)
                .filter(|delegate| delegate.template_id != template.template_id)
                .ok_or_else(|| {
                    format!(
                        "{} delegates to unknown agent {target}",
                        template.template_id
                    )
                })?;
            if let Some(tool) = delegate
                .tools
                .iter()
                .find(|tool| !template.tools.contains(tool))
            {
                return Err(format!(
                    "{target} can use {tool}, which {} cannot",
                    template.template_id
                ));
            }
        }
    }
    let entry = &package.entry;
    let mut roster = vec![entry.lead.clone()];
    roster.extend(entry.members.iter().cloned());
    if roster.iter().any(|id| package.template(id).is_none()) {
        return Err("the entry names an agent the package does not hold".to_string());
    }
    let size = roster.len();
    match entry.kind.as_str() {
        "dm" if size != 1 => Err("a dm entry has one agent and no members".to_string()),
        "group" if !(2..=crate::conversations::MAX_GROUP_AGENTS).contains(&size) => {
            Err("a group entry has 2 to 8 agents".to_string())
        }
        _ => Ok(()),
    }
}

/// `MAJOR.MINOR.PATCH` as numbers, for comparing an update with what is
/// installed.
pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.split('.').map(|part| part.parse::<u64>().ok());
    let version = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(version)
}

fn field<'a>(value: &'a Json, key: &str) -> Result<&'a Json, PackageError> {
    value.get(key).ok_or_else(|| {
        PackageError::new(422, "invalid_package", format!("the package has no {key}"))
    })
}

fn text(value: &Json, key: &str) -> Option<String> {
    value.get(key).and_then(Json::as_str).map(str::to_string)
}

fn bounded(value: &Json, key: &str) -> Result<String, String> {
    match value.get(key) {
        Some(Json::String(text)) if !text.trim().is_empty() && text.len() <= MAX_TEXT_BYTES => {
            Ok(text.clone())
        }
        _ => Err(format!("{key} must be non-empty text up to 8 KiB")),
    }
}
