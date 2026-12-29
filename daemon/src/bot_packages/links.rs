//! Package link rules: skills, delegates and the entry roster.

use super::format::{Package, Template, skill_id_of_tool};

/// Delegates and the entry name agents of this package; a delegate is never
/// wider than the agent that lists it; a dm has one agent and a group 2 to 8.
pub(super) fn check_links(package: &Package) -> Result<(), String> {
    for template in &package.templates {
        check_template_skills(package, template)?;
        check_template_delegates(package, template)?;
    }
    check_entry_roster(package)
}

fn check_template_skills(package: &Package, template: &Template) -> Result<(), String> {
    for tool in &template.tools {
        if !tool.starts_with("skill.") {
            continue;
        }
        let Some(skill) = skill_id_of_tool(tool) else {
            return Err(format!(
                "{} has a malformed skill tool {tool}",
                template.template_id
            ));
        };
        if !package.skills.iter().any(|listed| listed == skill) {
            return Err(format!(
                "{} uses skill {skill}, which skills does not list",
                template.template_id
            ));
        }
    }
    Ok(())
}

fn check_template_delegates(package: &Package, template: &Template) -> Result<(), String> {
    if template.delegates.len() > crate::bots::delegates::MAX_DELEGATES {
        return Err(format!("{} lists too many delegates", template.template_id));
    }
    let mut delegates = template.delegates.clone();
    delegates.sort();
    delegates.dedup();
    if delegates.len() != template.delegates.len() {
        return Err(format!("{} lists a delegate twice", template.template_id));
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
    Ok(())
}

fn check_entry_roster(package: &Package) -> Result<(), String> {
    let entry = &package.entry;
    let mut roster = vec![entry.lead.clone()];
    for member in &entry.members {
        if member == &entry.lead || roster.contains(member) {
            return Err("the entry lists an agent twice".to_string());
        }
        roster.push(member.clone());
    }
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
