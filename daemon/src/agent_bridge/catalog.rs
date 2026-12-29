//! Which Hutch tools an agent may be offered, and how each is classed for policy.

use std::collections::BTreeSet;
use std::path::Path;

use hutch_policy::ActionClass;

use crate::json::Json;
use crate::store::Store;

/// Decisions that belong to the person. They are never offered to an agent and
/// are refused if one asks anyway, whatever a skill declares.
pub const PERSON_ONLY: &[&str] = &[
    "edit_plan_approve",
    "studio_item_approve",
    "studio_item_submit",
    "studio_item_schedule",
    "studio_item_reschedule",
    "studio_item_publish",
    "studio_plan_delete",
    "studio_workflow_run",
    "studio_account_connect",
    "studio_account_remove",
    "studio_account_refresh",
    "studio_videogen_draft",
    "studio_videogen_promote",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Media,
    Studio,
    Skills,
    /// Browser use through `computer/`.
    Computer,
}

pub const SKILL_TOOL_NAMES: &[&str] = &["skill_catalog", "skill_use", "skill_read"];

#[derive(Clone, Debug)]
pub struct BridgeTool {
    pub name: String,
    pub description: String,
    pub class: ActionClass,
    pub input_schema: Json,
    pub origin: Origin,
}

/// The policy class for a catalog `action_class`. Tools that send or pay map to
/// nothing, so they can never be offered.
pub fn policy_class(declared: &str) -> Option<ActionClass> {
    match declared {
        "read" => Some(ActionClass::Read),
        "workspace_write" | "write" | "render" => Some(ActionClass::Write),
        _ => None,
    }
}

pub fn is_person_only(name: &str) -> bool {
    PERSON_ONLY.contains(&name)
}

/// Every tool an agent could ever be offered, from the two service catalogs.
pub fn parse_catalog(media: &Json, studio: &Json) -> Vec<BridgeTool> {
    let mut tools = Vec::new();
    for (list, origin) in [(media, Origin::Media), (studio, Origin::Studio)] {
        for entry in list.as_array().unwrap_or(&[]) {
            if let Some(tool) = parse_entry(entry, origin) {
                tools.push(tool);
            }
        }
    }
    tools
}

fn parse_entry(entry: &Json, origin: Origin) -> Option<BridgeTool> {
    let name = entry.get("name").and_then(Json::as_str)?;
    if is_person_only(name) {
        return None;
    }
    let class = policy_class(entry.get("action_class").and_then(Json::as_str)?)?;
    Some(BridgeTool {
        name: name.to_string(),
        description: entry
            .get("description")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string(),
        class,
        input_schema: entry.get("input_schema")?.clone(),
        origin,
    })
}

/// The tool names an assistant may be offered for one run: what its allowed
/// skills declare, that the assistant was granted, that exist and are offerable.
pub fn offered_for_bot(
    app_data: &Path,
    store: &Store,
    catalog: &[BridgeTool],
    bot_id: &str,
) -> Result<Vec<String>, String> {
    let Some(bot) = crate::bots::config::load_optional(app_data, bot_id)
        .map_err(|error| format!("bot config: {error}"))?
    else {
        return Ok(Vec::new());
    };
    let mut offered = BTreeSet::new();
    for skill in crate::skills::available_skills(app_data, store, bot_id)? {
        for declared in &skill.declared_tools {
            let known = catalog.iter().any(|tool| &tool.name == declared);
            let granted = bot.tools.iter().any(|tool| *tool == action_tool(declared));
            if known && granted {
                offered.insert(declared.clone());
            }
        }
    }
    let direct = SKILL_TOOL_NAMES
        .iter()
        .chain(crate::computer::catalog::NAMES.iter());
    for name in direct {
        let granted = bot.tools.iter().any(|tool| *tool == action_tool(name));
        if granted && catalog.iter().any(|tool| tool.name == *name) {
            offered.insert((*name).to_string());
        }
    }
    Ok(offered.into_iter().collect())
}

/// Progressive-disclosure skill tools offered through the bridge when granted.
pub fn skill_tools() -> Vec<BridgeTool> {
    let schema = |properties: Vec<(&str, &str)>, required: Vec<&str>| {
        Json::object(vec![
            ("type", Json::string("object")),
            (
                "properties",
                Json::Object(
                    properties
                        .into_iter()
                        .map(|(key, kind)| {
                            (
                                key.to_string(),
                                Json::object(vec![("type", Json::string(kind))]),
                            )
                        })
                        .collect(),
                ),
            ),
            (
                "required",
                Json::Array(required.into_iter().map(Json::string).collect()),
            ),
        ])
    };
    vec![
        BridgeTool {
            name: "skill_catalog".to_string(),
            description: "List available skill summaries (ids, descriptions, triggers, MCPs, capabilities). No instructions are loaded.".to_string(),
            class: ActionClass::Read,
            input_schema: schema(vec![], vec![]),
            origin: Origin::Skills,
        },
        BridgeTool {
            name: "skill_use".to_string(),
            description: "Activate one skill by id and return its SKILL.md instructions (digest and first-use gate verified).".to_string(),
            class: ActionClass::Read,
            input_schema: schema(vec![("id", "string")], vec!["id"]),
            origin: Origin::Skills,
        },
        BridgeTool {
            name: "skill_read".to_string(),
            description: "Read one references/ or assets/ text file of a gated skill on demand (bounded).".to_string(),
            class: ActionClass::Read,
            input_schema: schema(vec![("id", "string"), ("path", "string")], vec!["id", "path"]),
            origin: Origin::Skills,
        },
    ]
}

/// The name the policy layer and the bot's tool list know a bridge tool by.
pub fn action_tool(name: &str) -> String {
    format!("{}{name}", super::ACTION_PREFIX)
}
