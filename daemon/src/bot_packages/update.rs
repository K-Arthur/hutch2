//! Accepting an offered package version.

use std::path::Path;

use crate::bots::config::BotConfig;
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
    } = respec(app_data, &installed, &package)?;
    let digest = super::canonical::digest(&pending);
    let from = std::mem::replace(&mut installed.version, package.manifest.version.clone());
    installed.digest = digest.clone();
    installed.agent_ids.retain(|id| !gone.contains(id));
    installed.agent_ids.extend(created.iter().cloned());
    installed.updated_at = crate::time::now_rfc3339();
    registry::write(app_data, &installed)?;
    registry::clear_pending(app_data, package_id)?;
    let store = conversations.store();
    record_agents(
        store,
        &created,
        EventType::AgentCreated,
        &installed.updated_at,
    )?;
    record_agents(
        store,
        &changed,
        EventType::AgentUpdated,
        &installed.updated_at,
    )?;
    let mut previous = installed.clone();
    previous.version = from;
    record_update(store, &previous, &installed.version, &digest, "applied")?;
    Ok((installed, gone))
}

/// What accepting an update did to the package's agents.
struct Respec {
    changed: Vec<String>,
    created: Vec<String>,
    gone: Vec<String>,
}

/// Updates or creates each template's agent. On any failure the agents it
/// changed get their earlier configs back and the ones it made are removed.
fn respec(
    app_data: &Path,
    installed: &Installed,
    package: &Package,
) -> Result<Respec, PackageError> {
    let earlier: Vec<BotConfig> = installed
        .agent_ids
        .iter()
        .filter_map(|id| {
            crate::bots::config::load_optional(app_data, id)
                .ok()
                .flatten()
        })
        .collect();
    let (mut changed, mut made) = (Vec::new(), Made::default());
    for template in &package.templates {
        let id = agent_id(&package.manifest.id, &template.template_id);
        let result = if installed.agent_ids.contains(&id) {
            update_spec(app_data, &id, template).map(|did| did.then(|| changed.push(id)))
        } else {
            create(app_data, package, template, &mut made).map(|_| None)
        };
        if let Err(error) = result {
            return Err(restore(app_data, &made, &earlier, error));
        }
    }
    if let Err(error) = link(app_data, package) {
        return Err(restore(app_data, &made, &earlier, error));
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
        created: made.agents,
        gone,
    })
}

fn restore(
    app_data: &Path,
    made: &Made,
    earlier: &[BotConfig],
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
    error
}
