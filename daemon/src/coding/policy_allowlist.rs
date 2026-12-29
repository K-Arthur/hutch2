//! Workspace registration writes the workspace path and a conservative set of
//! development commands into the existing `policy.json` allowlists. The policy
//! layer stays authoritative: commands are parked for approval unless the
//! person changes `auto_allow`, and destructive/network tools stay unlisted.

use std::path::Path;

use crate::json::{self, Json};

use super::error::CodingError;

const READ_ONLY_COMMANDS: &[&str] = &[
    "ls", "cat", "head", "tail", "wc", "pwd", "rg", "grep", "find", "stat", "file",
];
const APPROVAL_COMMANDS: &[&str] = &[
    "cargo",
    "rustc",
    "npm",
    "pnpm",
    "yarn",
    "bun",
    "npx",
    "node",
    "deno",
    "pytest",
    "python",
    "python3",
    "go",
    "dotnet",
    "make",
    "cmake",
    "ninja",
    "gcc",
    "g++",
    "clang",
    "clang++",
    "tsc",
    "eslint",
    "prettier",
    "vitest",
    "jest",
    "mocha",
    "ruby",
    "bundle",
    "rake",
    "php",
    "composer",
    "mvn",
    "gradle",
    "./gradlew",
    "just",
    "task",
    "mkdir",
    "touch",
    "cp",
    "mv",
];

pub fn ensure_workspace_entries(
    app_data: &Path,
    entry_id: &str,
    path: &Path,
) -> Result<(), CodingError> {
    let policy_path = app_data.join("policy").join("policy.json");
    let mut document = std::fs::read_to_string(&policy_path)
        .ok()
        .and_then(|text| json::parse(&text).ok())
        .and_then(|value| match value {
            Json::Object(entries) => Some(entries),
            _ => None,
        })
        .unwrap_or_default();
    ensure_base(&mut document);
    let mut allowlists = object_field(&mut document, "allowlists");
    ensure_path(&mut allowlists, entry_id, path);
    ensure_commands(&mut allowlists);
    set_entry(&mut document, "allowlists", Json::Object(allowlists));
    let text = format!("{}\n", Json::Object(document));
    crate::supervisor::paths::write_atomic(&policy_path, &text).map_err(|error| {
        CodingError::new(
            "config_unavailable",
            format!("cannot update {}: {error}", policy_path.display()),
        )
    })
}

fn ensure_base(entries: &mut Vec<(String, Json)>) {
    if !has_key(entries, "policy_version") {
        set_entry(
            entries,
            "policy_version",
            Json::string(hutch_policy::POLICY_CONFIG_VERSION),
        );
    }
    for (key, value) in [
        ("park_ttl_seconds", Json::from(300)),
        ("barred_classes", Json::Array(vec![Json::string("sign")])),
        ("caps", Json::Object(Vec::new())),
        ("profile_by_bot", Json::Object(Vec::new())),
    ] {
        if !has_key(entries, key) {
            set_entry(entries, key, value);
        }
    }
}

fn ensure_path(allowlists: &mut Vec<(String, Json)>, entry_id: &str, path: &Path) {
    let id = format!("coding:{entry_id}");
    let mut paths = array_field(allowlists, "paths");
    let value = path.to_string_lossy().to_string();
    paths.retain(|entry| entry.get("id").and_then(Json::as_str) != Some(id.as_str()));
    paths.push(Json::object(vec![
        ("id", Json::string(id)),
        ("value", Json::string(value)),
        (
            "classes",
            Json::Array(vec![Json::string("read"), Json::string("write")]),
        ),
        ("auto_allow", Json::from(false)),
    ]));
    set_entry(allowlists, "paths", Json::Array(paths));
}

fn ensure_commands(allowlists: &mut Vec<(String, Json)>) {
    let mut commands = array_field(allowlists, "commands");
    for (binary, classes, auto_allow) in command_specs() {
        let id = format!("coding-command-{binary}");
        if commands
            .iter()
            .any(|entry| entry.get("id").and_then(Json::as_str) == Some(id.as_str()))
        {
            continue;
        }
        commands.push(Json::object(vec![
            ("id", Json::string(id)),
            ("value", Json::string(binary)),
            (
                "classes",
                Json::Array(classes.iter().map(|value| Json::string(*value)).collect()),
            ),
            ("auto_allow", Json::from(auto_allow)),
        ]));
    }
    set_entry(allowlists, "commands", Json::Array(commands));
}

fn command_specs() -> Vec<(&'static str, Vec<&'static str>, bool)> {
    let mut specs = Vec::new();
    for binary in READ_ONLY_COMMANDS {
        specs.push((*binary, vec!["read", "execute"], true));
    }
    for binary in APPROVAL_COMMANDS {
        specs.push((*binary, vec!["execute"], false));
    }
    specs.push(("rm", vec!["delete"], false));
    specs.push(("git", vec!["execute"], false));
    specs
}

fn object_field(entries: &mut [(String, Json)], key: &str) -> Vec<(String, Json)> {
    match entries.iter().find(|(name, _)| name == key) {
        Some((_, Json::Object(items))) => items.clone(),
        _ => Vec::new(),
    }
}

fn array_field(entries: &mut [(String, Json)], key: &str) -> Vec<Json> {
    entries
        .iter()
        .find(|(name, _)| name == key)
        .and_then(|(_, value)| value.as_array())
        .map(<[Json]>::to_vec)
        .unwrap_or_default()
}

fn has_key(entries: &[(String, Json)], key: &str) -> bool {
    entries.iter().any(|(name, _)| name == key)
}

fn set_entry(entries: &mut Vec<(String, Json)>, key: &str, value: Json) {
    if let Some(entry) = entries.iter_mut().find(|(name, _)| name == key) {
        entry.1 = value;
    } else {
        entries.push((key.to_string(), value));
    }
}
