//! Install, update and remove.
//!
//! Install takes the file and the digest the person reviewed: a file that
//! fails its signature, or no longer matches that digest, creates nothing.
//! The first install trusts the publisher key for that package id; a later
//! file for the same id must carry the same key. A newer version is only
//! offered (`bot.updated` with state `offered`): existing agents keep their
//! spec until the person accepts it through `apply_update`.

use std::path::Path;

use crate::conversations::{ConversationError, Conversations, CreateRequest};
use crate::json::Json;
use crate::store::{EventType, Store};

use super::agents::{Made, create, link};
use super::format::Package;
use super::registry::{self, Installed};
use super::review::{Action, action};
use super::{PackageError, agent_id};

#[derive(Debug)]
pub enum Outcome {
    Installed(Installed),
    UpdateOffered {
        installed: Installed,
        version: String,
    },
}

pub fn install(
    conversations: &Conversations,
    value: &Json,
    accepted_digest: &str,
) -> Result<Outcome, PackageError> {
    let app_data = conversations.app_data();
    let package = super::verified(value)?;
    let digest = super::canonical::digest(value);
    if digest != accepted_digest {
        return Err(PackageError::new(
            409,
            "digest_mismatch",
            "this file is not the one that was reviewed; review it again",
        ));
    }
    match action(app_data, &package)? {
        Action::Install => fresh(conversations, &package, &digest).map(Outcome::Installed),
        Action::Update => offer(conversations.store(), app_data, &package, value, &digest),
        Action::AlreadyInstalled => Err(conflict(
            "already_installed",
            "this version is already installed",
        )),
        Action::OlderVersion => Err(conflict(
            "older_version",
            "a newer version is already installed",
        )),
        Action::PublisherChanged => Err(conflict(
            "publisher_changed",
            "this package id is installed from a different publisher key",
        )),
    }
}

fn fresh(
    conversations: &Conversations,
    package: &Package,
    digest: &str,
) -> Result<Installed, PackageError> {
    let app_data = conversations.app_data();
    require_skills(app_data, package)?;
    let mut made = Made::default();
    let created = make_all(conversations, package, &mut made);
    let conversation_id = match created {
        Ok(id) => id,
        Err(error) => {
            made.undo(app_data);
            return Err(error);
        }
    };
    let now = crate::time::now_rfc3339();
    let manifest = &package.manifest;
    let ids: Vec<String> = package
        .templates
        .iter()
        .map(|template| agent_id(&manifest.id, &template.template_id))
        .collect();
    let restored: Vec<String> = made.restored.iter().map(|(_, id)| id.clone()).collect();
    let installed = Installed {
        package_id: manifest.id.clone(),
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        publisher_key: manifest.publisher_key.clone(),
        digest: digest.to_string(),
        agent_ids: ids,
        conversation_id: Some(conversation_id.clone()),
        installed_at: now.clone(),
        updated_at: now.clone(),
    };
    registry::write(app_data, &installed)?;
    record_agents(
        conversations.store(),
        &made.agents,
        EventType::AgentCreated,
        &now,
    )?;
    record_agents(
        conversations.store(),
        &restored,
        EventType::AgentUpdated,
        &now,
    )?;
    record(
        conversations.store(),
        EventType::BotInstalled,
        &installed,
        vec![
            ("publisher_key", Json::string(&installed.publisher_key)),
            ("digest", Json::string(digest)),
            ("conversation_id", Json::string(&conversation_id)),
        ],
    )?;
    Ok(installed)
}

/// Agents, links, then the entry conversation and its opening note.
fn make_all(
    conversations: &Conversations,
    package: &Package,
    made: &mut Made,
) -> Result<String, PackageError> {
    let app_data = conversations.app_data();
    for template in &package.templates {
        create(app_data, package, template, made)?;
    }
    link(app_data, package)?;
    let entry = &package.entry;
    let id = |template: &str| agent_id(&package.manifest.id, template);
    let meta = conversations
        .create(CreateRequest {
            kind: entry.kind.clone(),
            agent_id: id(&entry.lead),
            title: Some(entry.title.clone()),
            key: Some(format!("bot:{}", package.manifest.id)),
            peer: None,
            members: entry.members.iter().map(|member| id(member)).collect(),
            mention_rule: Some(entry.mention_rule.clone()),
        })
        .map_err(conversation_error)?;
    super::update::update_entry(conversations, Some(&meta.id), package)?;
    if meta.archived {
        conversations
            .set_archived(&meta.id, false)
            .map_err(conversation_error)?;
    }
    if let Some(text) = &entry.opening_message
        && meta.message_count == 0
    {
        conversations
            .note(&meta.id, None, text)
            .map_err(conversation_error)?;
    }
    Ok(meta.id)
}

fn offer(
    store: &Store,
    app_data: &Path,
    package: &Package,
    value: &Json,
    digest: &str,
) -> Result<Outcome, PackageError> {
    let installed = registry::read(app_data, &package.manifest.id)?
        .ok_or_else(|| PackageError::internal("the installed package disappeared"))?;
    registry::set_pending(app_data, &installed.package_id, value)?;
    let version = package.manifest.version.clone();
    record_update(store, &installed, &version, digest, "offered")?;
    Ok(Outcome::UpdateOffered { installed, version })
}

/// Forgets the package and returns its agents for the caller to archive
/// and stop; the entry conversation is archived here.
pub fn remove(conversations: &Conversations, package_id: &str) -> Result<Installed, PackageError> {
    let app_data = conversations.app_data();
    let installed = registry::read(app_data, package_id)?.ok_or_else(|| {
        PackageError::new(404, "unknown_package", "this package is not installed")
    })?;
    if let Some(id) = &installed.conversation_id {
        match conversations.set_archived(id, true) {
            Ok(_) => {}
            Err(error) if error.status == 404 => {}
            Err(error) => return Err(conversation_error(error)),
        }
    }
    registry::delete(app_data, package_id)?;
    record(
        conversations.store(),
        EventType::BotRemoved,
        &installed,
        Vec::new(),
    )?;
    Ok(installed)
}

pub(super) fn require_skills(app_data: &Path, package: &Package) -> Result<(), PackageError> {
    let missing: Vec<&str> = package
        .skills
        .iter()
        .filter(|skill| !crate::skills::skill_exists(app_data, skill))
        .map(String::as_str)
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(conflict(
        "skills_missing",
        &format!("add these skills first: {}", missing.join(", ")),
    ))
}

pub(super) fn record_update(
    store: &Store,
    installed: &Installed,
    version: &str,
    digest: &str,
    state: &str,
) -> Result<(), PackageError> {
    let mut next = installed.clone();
    next.version = version.to_string();
    record(
        store,
        EventType::BotUpdated,
        &next,
        vec![
            ("from_version", Json::string(&installed.version)),
            ("digest", Json::string(digest)),
            ("state", Json::string(state)),
        ],
    )
}

fn record(
    store: &Store,
    event_type: EventType,
    installed: &Installed,
    extra: Vec<(&str, Json)>,
) -> Result<(), PackageError> {
    let mut entries = vec![
        ("package_id", Json::string(&installed.package_id)),
        ("version", Json::string(&installed.version)),
        (
            "agent_ids",
            Json::Array(installed.agent_ids.iter().map(Json::string).collect()),
        ),
    ];
    entries.extend(extra);
    store
        .append_bot_package(
            event_type,
            &crate::time::now_rfc3339(),
            Json::object(entries),
        )
        .map(|_| ())
        .map_err(transcript)
}

pub(super) fn record_agents(
    store: &Store,
    ids: &[String],
    event_type: EventType,
    now: &str,
) -> Result<(), PackageError> {
    for id in ids {
        let entries = match event_type {
            EventType::AgentCreated => vec![(
                "origin",
                Json::object(vec![("kind", Json::string("package"))]),
            )],
            _ => vec![("changed", Json::Array(vec![Json::string("spec")]))],
        };
        store
            .append_agent(event_type, id, now, entries)
            .map_err(transcript)?;
    }
    Ok(())
}

fn transcript(error: crate::store::StoreError) -> PackageError {
    PackageError::new(
        503,
        "transcript_unavailable",
        format!("the change was saved but its transcript record failed: {error}"),
    )
}

pub(super) fn conflict(code: &'static str, message: &str) -> PackageError {
    PackageError::new(409, code, message)
}

fn conversation_error(error: ConversationError) -> PackageError {
    PackageError::new(error.status, error.code, error.message)
}
