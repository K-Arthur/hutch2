//! Accepting an offered package version.

use std::path::Path;

use crate::bots::config::BotConfig;
use crate::bots::lifecycle::AgentState;
use crate::conversations::Conversations;
use crate::store::EventType;

use super::agents::{Made, create, link, update_spec};
use super::format::Package;
use super::install::{conflict, record_agents, record_update, require_skills};
use super::registry::{self, Installed};
use super::review::{Action, action};
use super::{PackageError, agent_id};

/// Accepts the offered version: existing agents take the new spec, new
/// templates become agents, and agents whose template is gone are returned
/// for the caller to archive and stop.
pub fn apply_update(
    conversations: &Conversations,
    package_id: &str,
) -> Result<(Installed, Vec<String>), PackageError> {
    let app_data = conversations.app_data();
    let pending = registry::pending(app_data, package_id)?.ok_or_else(|| {
        PackageError::new(404, "no_update", "no update is waiting for this package")
    })?;
    let package = super::verified(&pending)?;
    if action(app_data, &package)? != Action::Update {
        registry::clear_pending(app_data, package_id)?;
        return Err(conflict(
            "update_stale",
            "the waiting update no longer applies",
        ));
    }
    require_skills(app_data, &package)?;
    let mut installed = registry::read(app_data, package_id)?.ok_or_else(|| {
        PackageError::new(404, "unknown_package", "this package is not installed")
    })?;
    let Respec {
        changed,
        created,
        gone,
        earlier,
        made,
        restored,
    } = respec(app_data, &installed, &package)?;
    if let Err(error) = update_entry(
        conversations,
        installed.conversation_id.as_deref(),
        &package,
    ) {
        return Err(restore(app_data, &made, &earlier, &restored, error));
    }
    let digest = super::canonical::digest(&pending);
    let from = std::mem::replace(&mut installed.version, package.manifest.version.clone());
    installed.digest = digest.clone();
    installed.agent_ids.retain(|id| !gone.contains(id));
    installed.agent_ids.extend(created.iter().cloned());
    installed.updated_at = crate::time::now_rfc3339();
    registry::write(app_data, &installed)?;
    registry::clear_pending(app_data, package_id)?;
    record_applied(conversations, &installed, &changed, &created, from, &digest)?;
    Ok((installed, gone))
}

fn record_applied(
    conversations: &Conversations,
    installed: &Installed,
    changed: &[String],
    created: &[String],
    from: String,
    digest: &str,
) -> Result<(), PackageError> {
    let store = conversations.store();
    record_agents(
        store,
        created,
        EventType::AgentCreated,
        &installed.updated_at,
    )?;
    record_agents(
        store,
        changed,
        EventType::AgentUpdated,
        &installed.updated_at,
    )?;
    let mut previous = installed.clone();
    previous.version = from;
    record_update(store, &previous, &installed.version, digest, "applied")
}

/// What accepting an update did to the package's agents.
struct Respec {
    changed: Vec<String>,
    created: Vec<String>,
    gone: Vec<String>,
    earlier: Vec<BotConfig>,
    made: Made,
    restored: Vec<String>,
}

/// Updates or creates each template's agent. On any failure the agents it
/// changed get their earlier configs back and the ones it made are removed.
fn respec(
    app_data: &Path,
    installed: &Installed,
    package: &Package,
) -> Result<Respec, PackageError> {
    let earlier = earlier_configs(app_data, installed, package);
    let (mut changed, mut made, mut restored) = (Vec::new(), Made::default(), Vec::new());
    for template in &package.templates {
        match respec_one(
            app_data,
            installed,
            package,
            template,
            &mut made,
            &mut restored,
        ) {
            Ok(Some(id)) => changed.push(id),
            Ok(None) => {}
            Err(error) => return Err(restore(app_data, &made, &earlier, &restored, error)),
        }
    }
    if let Err(error) = link(app_data, package) {
        return Err(restore(app_data, &made, &earlier, &restored, error));
    }
    let kept = |id: &&String| {
        package
            .templates
            .iter()
            .any(|item| &agent_id(&package.manifest.id, &item.template_id) == *id)
    };
    let gone = installed
        .agent_ids
        .iter()
        .filter(|id| !kept(id))
        .cloned()
        .collect();
    Ok(Respec {
        changed,
        created: made.agents.clone(),
        gone,
        earlier,
        made,
        restored,
    })
}

fn earlier_configs(app_data: &Path, installed: &Installed, package: &Package) -> Vec<BotConfig> {
    let mut ids = installed.agent_ids.clone();
    for template in &package.templates {
        let id = agent_id(&package.manifest.id, &template.template_id);
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids.iter()
        .filter_map(|id| {
            crate::bots::config::load_optional(app_data, id)
                .ok()
                .flatten()
        })
        .collect()
}

fn respec_one(
    app_data: &Path,
    installed: &Installed,
    package: &Package,
    template: &super::format::Template,
    made: &mut Made,
    restored: &mut Vec<String>,
) -> Result<Option<String>, PackageError> {
    let id = agent_id(&package.manifest.id, &template.template_id);
    let existing =
        crate::bots::config::load_optional(app_data, &id).map_err(PackageError::internal)?;
    if !installed.agent_ids.contains(&id) && existing.is_none() {
        create(app_data, package, template, made)?;
        return Ok(None);
    }
    if !installed.agent_ids.contains(&id)
        && existing.is_some()
        && crate::bots::lifecycle::is_archived(app_data, &id).map_err(PackageError::internal)?
    {
        crate::agents::set_state(app_data, &id, AgentState::Active)
            .map_err(|error| PackageError::internal(error.message))?;
        restored.push(id.clone());
    }
    let did = update_spec(app_data, &id, template)?;
    Ok((did || restored.contains(&id)).then_some(id))
}

/// Brings the package's entry conversation to the new preset: title, lead,
/// mention rule and members. A conversation whose kind changed cannot be
/// rewritten in place, so the person removes and reinstalls the package.
pub(super) fn update_entry(
    conversations: &Conversations,
    conversation_id: Option<&str>,
    package: &Package,
) -> Result<(), PackageError> {
    let Some(id) = conversation_id else {
        return Ok(());
    };
    let meta = match conversations.get(id) {
        Ok(meta) => meta,
        Err(error) if error.status == 404 => return Ok(()),
        Err(error) => return Err(conversation_error(error)),
    };
    let entry = &package.entry;
    if meta.kind != entry.kind {
        return Err(conflict(
            "entry_kind_changed",
            "the package's entry conversation kind changed; remove and reinstall it",
        ));
    }
    let lead = agent_id(&package.manifest.id, &entry.lead);
    let members: Vec<String> = entry
        .members
        .iter()
        .map(|member| agent_id(&package.manifest.id, member))
        .collect();
    if meta.title != entry.title {
        conversations
            .rename(id, &entry.title)
            .map_err(conversation_error)?;
    }
    if meta.kind == "group" {
        return update_group_entry(conversations, id, &meta, &lead, &members, entry);
    }
    if meta.lead_agent_id.as_deref() != Some(lead.as_str()) {
        return Err(conflict(
            "entry_lead_changed",
            "the package's direct conversation lead changed; remove and reinstall it",
        ));
    }
    Ok(())
}

fn update_group_entry(
    conversations: &Conversations,
    id: &str,
    meta: &crate::store::ConversationMeta,
    lead: &str,
    members: &[String],
    entry: &super::format::Entry,
) -> Result<(), PackageError> {
    if meta.mention_rule != entry.mention_rule {
        conversations
            .set_mention_rule(id, &entry.mention_rule)
            .map_err(conversation_error)?;
    }
    for member in members {
        if !meta.agents().iter().any(|agent| agent == member) {
            conversations
                .add_agent(id, member)
                .map_err(conversation_error)?;
        }
    }
    if meta.lead_agent_id.as_deref() != Some(lead) {
        conversations
            .set_lead(id, lead)
            .map_err(conversation_error)?;
    }
    let desired: Vec<String> = std::iter::once(lead.to_string())
        .chain(members.iter().cloned())
        .collect();
    for agent in meta.agents() {
        if !desired.contains(&agent) && agent != lead {
            conversations
                .remove_agent(id, &agent)
                .map_err(conversation_error)?;
        }
    }
    Ok(())
}

fn conversation_error(error: crate::conversations::ConversationError) -> PackageError {
    PackageError::new(error.status, error.code, error.message)
}

fn restore(
    app_data: &Path,
    made: &Made,
    earlier: &[BotConfig],
    restored: &[String],
    error: PackageError,
) -> PackageError {
    made.undo(app_data);
    for config in earlier {
        if let Err(problem) = crate::bots::config::save(app_data, config) {
            return PackageError::internal(format!(
                "{}; restoring agent {} also failed: {problem}",
                error.message, config.id
            ));
        }
    }
    for id in restored {
        if let Err(problem) = crate::agents::set_state(app_data, id, AgentState::Archived) {
            return PackageError::internal(format!(
                "{}; re-archiving agent {id} also failed: {}",
                error.message, problem.message
            ));
        }
    }
    error
}
