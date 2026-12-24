use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use hutch_policy::{
    ActionClass, AllowEntry, Allowlists, Caps, DomainEntry, PermissionProfile, PolicyConfig,
    ProfileLookup, Tiers,
};

use crate::json::{self, Json};

pub struct PolicyFiles {
    pub config: PolicyConfig,
    pub workspace: PathBuf,
    pub profile_by_bot: BTreeMap<String, String>,
    pub profiles: BTreeMap<String, PermissionProfile>,
    pub profile_errors: BTreeMap<String, String>,
    pub notes: Vec<String>,
}

impl PolicyFiles {
    pub fn load(app_data: &Path) -> Self {
        let path = app_data.join("policy").join("policy.json");
        let mut notes = Vec::new();
        let parsed = match std::fs::read_to_string(&path) {
            Ok(text) => match json::parse(&text) {
                Ok(value) => parse_document(&value, app_data),
                Err(error) => Err(format!("policy.json is malformed: {error}")),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Err(format!("policy.json is missing at {}", path.display()))
            }
            Err(error) => Err(format!("cannot read policy.json: {error}")),
        };
        match parsed {
            Ok((config, workspace, profile_by_bot)) => {
                let (profiles, profile_errors) =
                    load_profiles(&app_data.join("policy").join("profiles"), &mut notes);
                Self {
                    config,
                    workspace,
                    profile_by_bot,
                    profiles,
                    profile_errors,
                    notes,
                }
            }
            Err(reason) => {
                notes.push(reason.clone());
                Self {
                    config: PolicyConfig::fail_closed(reason),
                    workspace: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
                    profile_by_bot: BTreeMap::new(),
                    profiles: BTreeMap::new(),
                    profile_errors: BTreeMap::new(),
                    notes,
                }
            }
        }
    }

    pub fn profile_for_bot(&self, bot_id: &str) -> ProfileLookup {
        let Some(profile_id) = self.profile_by_bot.get(bot_id) else {
            return ProfileLookup::Absent;
        };
        if let Some(profile) = self.profiles.get(profile_id) {
            return ProfileLookup::Present(profile.clone());
        }
        if let Some(error) = self.profile_errors.get(profile_id) {
            return ProfileLookup::invalid(error.clone());
        }
        ProfileLookup::invalid(format!(
            "bot {bot_id} references missing profile {profile_id}"
        ))
    }
}

fn parse_document(
    value: &Json,
    app_data: &Path,
) -> Result<(PolicyConfig, PathBuf, BTreeMap<String, String>), String> {
    let policy_version = optional_text(value, "policy_version")?
        .unwrap_or(hutch_policy::POLICY_CONFIG_LEGACY_VERSION);
    let park_ttl_seconds = optional_u32(value, "park_ttl_seconds")?.unwrap_or(300);
    let barred_classes = match value.get("barred_classes") {
        Some(value) => parse_classes(value, "barred_classes")?
            .into_iter()
            .collect(),
        None => BTreeSet::from([ActionClass::Sign]),
    };
    let caps = parse_caps(value.get("caps"))?;
    let allowlists = parse_allowlists(value.get("allowlists"))?;
    let workspace = parse_workspace(value, app_data)?;
    let profile_by_bot = parse_profile_map(value.get("profile_by_bot"))?;
    let config = PolicyConfig {
        available: true,
        unavailable_reason: None,
        version: policy_version.to_string(),
        park_ttl_seconds,
        allowlists,
        caps,
        barred_classes,
    };
    config.validate()?;
    Ok((config, workspace, profile_by_bot))
}

fn parse_workspace(value: &Json, app_data: &Path) -> Result<PathBuf, String> {
    let Some(workspace) = optional_text(value, "workspace")? else {
        return std::env::current_dir().map_err(|error| format!("no workspace: {error}"));
    };
    let path = Path::new(workspace);
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        app_data.join(path)
    };
    std::fs::canonicalize(&path)
        .map_err(|error| format!("workspace {} is not accessible: {error}", path.display()))
}

fn parse_allowlists(value: Option<&Json>) -> Result<Allowlists, String> {
    let Some(value) = value else {
        return Ok(Allowlists::empty());
    };
    Ok(Allowlists {
        apps: parse_entries(value.get("apps"), "apps")?,
        paths: parse_entries(value.get("paths"), "paths")?,
        domains: parse_domains(value.get("domains"))?,
        commands: parse_entries(value.get("commands"), "commands")?,
    })
}

fn parse_entries(value: Option<&Json>, name: &str) -> Result<Vec<AllowEntry>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let items = value
        .as_array()
        .ok_or_else(|| format!("allowlists.{name} must be an array"))?;
    items
        .iter()
        .map(|item| {
            Ok(AllowEntry {
                id: required_text(item, "id", name)?,
                value: required_text(item, "value", name)?,
                classes: match item.get("classes") {
                    Some(classes) => parse_classes(classes, name)?,
                    None => Vec::new(),
                },
                auto_allow: optional_bool(item, "auto_allow")?.unwrap_or(false),
            })
        })
        .collect()
}

fn parse_domains(value: Option<&Json>) -> Result<Vec<DomainEntry>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let items = value
        .as_array()
        .ok_or_else(|| "allowlists.domains must be an array".to_string())?;
    items
        .iter()
        .map(|item| {
            Ok(DomainEntry {
                id: required_text(item, "id", "domains")?,
                value: required_text(item, "value", "domains")?,
                classes: match item.get("classes") {
                    Some(classes) => parse_classes(classes, "domains")?,
                    None => Vec::new(),
                },
                auto_allow: optional_bool(item, "auto_allow")?.unwrap_or(false),
                private: optional_bool(item, "private")?.unwrap_or(false),
                include_subdomains: optional_bool(item, "include_subdomains")?.unwrap_or(false),
            })
        })
        .collect()
}

fn parse_classes(value: &Json, context: &str) -> Result<Vec<ActionClass>, String> {
    let items = value
        .as_array()
        .ok_or_else(|| format!("{context}.classes must be an array"))?;
    items
        .iter()
        .map(|item| {
            let text = item
                .as_str()
                .ok_or_else(|| format!("{context}.classes items must be strings"))?;
            ActionClass::parse(text)
                .ok_or_else(|| format!("{context}.classes has unknown class {text}"))
        })
        .collect()
}

fn parse_caps(value: Option<&Json>) -> Result<Caps, String> {
    let mut caps = Caps::none();
    let Some(value) = value else {
        return Ok(caps);
    };
    caps.per_run_usd = optional_f64(value, "per_run_usd")?;
    caps.per_day_usd = optional_f64(value, "per_day_usd")?;
    if let Some(classes) = value.get("per_action_class_usd") {
        for (name, amount) in classes
            .as_object()
            .ok_or_else(|| "caps.per_action_class_usd must be an object".to_string())?
        {
            let class =
                ActionClass::parse(name).ok_or_else(|| format!("caps has unknown class {name}"))?;
            let amount = amount
                .as_f64()
                .ok_or_else(|| format!("cap for {name} must be a number"))?;
            caps.per_action_class_usd.insert(class, amount);
        }
    }
    caps.validate()?;
    Ok(caps)
}

fn parse_profile_map(value: Option<&Json>) -> Result<BTreeMap<String, String>, String> {
    let Some(value) = value else {
        return Ok(BTreeMap::new());
    };
    let entries = value
        .as_object()
        .ok_or_else(|| "profile_by_bot must be an object".to_string())?;
    let mut map = BTreeMap::new();
    for (bot, profile) in entries {
        let profile = profile
            .as_str()
            .ok_or_else(|| format!("profile_by_bot.{bot} must be a string"))?;
        map.insert(bot.clone(), profile.to_string());
    }
    Ok(map)
}

fn load_profiles(
    directory: &Path,
    notes: &mut Vec<String>,
) -> (
    BTreeMap<String, PermissionProfile>,
    BTreeMap<String, String>,
) {
    let mut profiles = BTreeMap::new();
    let mut errors = BTreeMap::new();
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (profiles, errors);
        }
        Err(error) => {
            notes.push(format!("cannot read profiles directory: {error}"));
            return (profiles, errors);
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) != Some("json") {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("unknown")
            .to_string();
        let parsed = std::fs::read_to_string(&path)
            .map_err(|error| format!("cannot read profile: {error}"))
            .and_then(|text| json::parse(&text).map_err(|error| format!("malformed JSON: {error}")))
            .and_then(|value| parse_profile(&value));
        match parsed {
            Ok(profile) => {
                if profiles.insert(profile.id.clone(), profile).is_some() {
                    errors.insert(stem, "duplicate profile id".to_string());
                }
            }
            Err(error) => {
                errors.insert(stem.clone(), error.clone());
                errors.insert(format!("file:{stem}"), error);
            }
        }
    }
    (profiles, errors)
}

fn parse_profile(value: &Json) -> Result<PermissionProfile, String> {
    let id = required_text(value, "id", "profile")?;
    let bot_id = required_text(value, "bot_id", "profile")?;
    let narrows_only = optional_bool(value, "narrows_only")?.unwrap_or(false);
    if !narrows_only {
        return Err(format!("profile {id} must declare narrows_only true"));
    }
    let tiers = value
        .get("tiers")
        .ok_or_else(|| format!("profile {id} has no tiers"))?;
    let profile = PermissionProfile {
        id: id.clone(),
        bot_id,
        tiers: Tiers {
            reads_freely: required_classes(tiers, "reads_freely")?,
            writes_with_approval: required_classes(tiers, "writes_with_approval")?,
            always_parked: required_classes(tiers, "always_parked")?,
            never_allowed: required_classes(tiers, "never_allowed")?,
        },
        narrows_only,
        source: required_text(value, "source", "profile")?,
        approved_at: required_text(value, "approved_at", "profile")?,
    };
    profile.validate()?;
    Ok(profile)
}

fn required_classes(value: &Json, key: &str) -> Result<Vec<ActionClass>, String> {
    let classes = value
        .get(key)
        .ok_or_else(|| format!("profile tiers are missing {key}"))?;
    parse_classes(classes, key)
}

fn required_text(value: &Json, key: &str, context: &str) -> Result<String, String> {
    match value.get(key).and_then(Json::as_str) {
        Some(text) if !text.is_empty() => Ok(text.to_string()),
        Some(_) => Err(format!("{context}: {key} must not be empty")),
        None => Err(format!("{context}: missing {key}")),
    }
}

fn optional_text<'a>(value: &'a Json, key: &str) -> Result<Option<&'a str>, String> {
    match value.get(key) {
        None => Ok(None),
        Some(Json::String(text)) => Ok(Some(text)),
        Some(_) => Err(format!("{key} must be a string")),
    }
}

fn optional_bool(value: &Json, key: &str) -> Result<Option<bool>, String> {
    match value.get(key) {
        None => Ok(None),
        Some(Json::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(format!("{key} must be a boolean")),
    }
}

fn optional_u32(value: &Json, key: &str) -> Result<Option<u32>, String> {
    match value.get(key) {
        None => Ok(None),
        Some(Json::Int(value)) if *value >= 0 => Ok(Some(*value as u32)),
        Some(_) => Err(format!("{key} must be a non-negative integer")),
    }
}

fn optional_f64(value: &Json, key: &str) -> Result<Option<f64>, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .map(Some)
            .ok_or_else(|| format!("{key} must be a number")),
    }
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod config_tests;
