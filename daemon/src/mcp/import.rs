//! Import servers from another app's config (`mcpServers` as Claude Desktop,
//! Cursor and others write it, or VS Code's `servers`). An import is all or
//! nothing: every entry is converted and checked first, and one bad entry
//! writes nothing. Values that look like credentials (by variable or header
//! name, or by shape) go to the credential store and the config gets a
//! reference instead. Imported servers start `needs_consent` with an empty
//! allowlist: each must be reviewed before it can run, and its tools granted.

use std::path::Path;

use crate::json::Json;
use crate::provider::credentials::CredentialStore;

use super::config::{server_path, validate_server_name};
use super::config_parse::parse_server;
use super::lifecycle::{self, Record};
use super::secret_shape::looks_like_secret;

const SECRET_WORDS: &[&str] = &[
    "TOKEN",
    "KEY",
    "SECRET",
    "PASSWORD",
    "PASSWD",
    "AUTH",
    "CREDENTIAL",
    "PAT",
    "COOKIE",
];
/// VS Code's `${input:…}` placeholder (written escaped for the size checker).
const INPUT_MARK: &str = "$\x7b";
const IGNORED: &[&str] = &[
    "autoApprove",
    "alwaysAllow",
    "disabled",
    "timeout",
    "description",
];

pub struct Entry {
    pub name: String,
    pub config: Json,
    pub secrets: Vec<(String, String)>,
    pub notes: Vec<String>,
}

pub struct Plan {
    pub entries: Vec<Entry>,
    pub errors: Vec<(String, String)>,
}

/// A variable or header whose name says it holds a credential. Whole words
/// only, so `PATH` is not taken for `PAT`.
fn secret_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    upper
        .split(['_', '-', '.'])
        .any(|part| SECRET_WORDS.contains(&part) || part == "APIKEY" || part == "CREDENTIALS")
        || ["TOKEN", "SECRET", "PASSWORD"]
            .iter()
            .any(|w| upper.contains(w))
}

pub fn plan(app_data: &Path, document: &Json) -> Plan {
    let servers = document
        .get("mcpServers")
        .or_else(|| document.get("servers"))
        .and_then(Json::as_object);
    let mut plan = Plan {
        entries: Vec::new(),
        errors: Vec::new(),
    };
    let Some(servers) = servers else {
        let error = "expected an object with mcpServers or servers".to_string();
        plan.errors.push((String::new(), error));
        return plan;
    };
    for (name, entry) in servers {
        let converted =
            validate_server_name(name).and_then(|()| match server_path(app_data, name).exists() {
                true => Err(format!("a server named {name} already exists")),
                false => convert(name, entry),
            });
        match converted {
            Ok(entry) => plan.entries.push(entry),
            Err(error) => plan.errors.push((name.clone(), error)),
        }
    }
    plan
}

fn reference(server: &str, key: &str) -> String {
    let key: String = key
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("keychain:hutch/mcp/{server}.{key}")
}

fn convert(name: &str, entry: &Json) -> Result<Entry, String> {
    let object = entry.as_object().ok_or("entry must be an object")?;
    let mut out = Entry {
        name: name.to_string(),
        config: Json::Null,
        secrets: Vec::new(),
        notes: Vec::new(),
    };
    for (key, _) in object {
        if IGNORED.contains(&key.as_str()) {
            out.notes.push(format!(
                "{key} was not imported; Hutch asks through its own policy"
            ));
        }
    }
    let text = |key: &str| entry.get(key).and_then(Json::as_str);
    let mut fields = vec![
        (
            "schema_version",
            Json::string(crate::versions::MCP_CONFIG_VERSION),
        ),
        ("name", Json::string(name)),
        ("allowlist", Json::Array(Vec::new())),
    ];
    if let Some(url) = text("url") {
        remote_fields(name, entry, url, &mut fields, &mut out)?;
    } else {
        let command = text("command").ok_or("entry has neither command nor url")?;
        local_fields(name, entry, command, &mut fields, &mut out)?;
    }
    out.config = Json::object(fields);
    parse_server(&out.config)?;
    Ok(out)
}

fn strings(entry: &Json, key: &str) -> Result<Vec<(String, String)>, String> {
    match entry.get(key) {
        None => Ok(Vec::new()),
        Some(Json::Object(items)) => items
            .iter()
            .map(|(k, v)| {
                let value = v
                    .as_str()
                    .ok_or_else(|| format!("{key}.{k} must be a string"))?;
                if value.contains(INPUT_MARK) {
                    return Err(format!("{key}.{k} asks for an input Hutch cannot fill"));
                }
                Ok((k.clone(), value.to_string()))
            })
            .collect(),
        Some(_) => Err(format!("{key} must be an object")),
    }
}

fn local_fields(
    name: &str,
    entry: &Json,
    command: &str,
    fields: &mut Vec<(&'static str, Json)>,
    out: &mut Entry,
) -> Result<(), String> {
    let args = match entry.get("args") {
        None => Vec::new(),
        Some(Json::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(Json::string)
                    .ok_or("args must be strings")
            })
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err("args must be an array".to_string()),
    };
    let plain: Vec<String> = args
        .iter()
        .filter_map(Json::as_str)
        .map(str::to_string)
        .collect();
    if let Some(index) = super::secret_shape::secret_args(&plain).first() {
        return Err(format!(
            "argument {index} looks like a credential; move it to an environment variable"
        ));
    }
    let mut env = Vec::new();
    let mut refs = Vec::new();
    for (key, value) in strings(entry, "env")? {
        if secret_name(&key) || looks_like_secret(&value) {
            let reference = reference(name, &key);
            out.secrets.push((reference.clone(), value));
            refs.push((key, Json::string(&reference)));
        } else {
            env.push((key, Json::string(value)));
        }
    }
    fields.push(("transport", Json::string("stdio")));
    fields.push(("command", Json::string(command)));
    fields.push(("args", Json::Array(args)));
    fields.push(("env", Json::Object(env)));
    fields.push(("env_refs", Json::Object(refs)));
    if let Some(cwd) = entry.get("cwd").and_then(Json::as_str) {
        fields.push(("cwd", Json::string(cwd)));
    }
    Ok(())
}

fn remote_fields(
    name: &str,
    entry: &Json,
    url: &str,
    fields: &mut Vec<(&'static str, Json)>,
    out: &mut Entry,
) -> Result<(), String> {
    let transport = match entry.get("type").and_then(Json::as_str) {
        Some("sse") => "sse",
        None | Some("http" | "streamable-http" | "streamableHttp" | "streamable_http") => {
            "streamable_http"
        }
        Some(other) => return Err(format!("transport type {other} is not supported")),
    };
    let mut refs = Vec::new();
    for (key, value) in strings(entry, "headers")? {
        let reference = reference(name, &key);
        out.secrets.push((reference.clone(), value));
        refs.push((key, Json::string(&reference)));
    }
    let local = super::net_guard::parse_target(url)
        .map(|t| {
            t.origin.host == "127.0.0.1" || t.origin.host == "localhost" || t.origin.host == "::1"
        })
        .unwrap_or(false);
    fields.push(("transport", Json::string(transport)));
    fields.push(("url", Json::string(url)));
    fields.push(("allow_remote", Json::from(!local)));
    fields.push(("header_refs", Json::Object(refs)));
    Ok(())
}

/// Write a plan. Credentials are stored first; any failure removes what this
/// import already wrote, so the result is all or nothing.
pub fn commit(
    app_data: &Path,
    credentials: &dyn CredentialStore,
    plan: &Plan,
) -> Result<(), String> {
    if !plan.errors.is_empty() {
        return Err("the import has errors; nothing was written".to_string());
    }
    let mut stored = Vec::new();
    let mut written = Vec::new();
    let result = (|| -> Result<(), String> {
        for entry in &plan.entries {
            for (reference, value) in &entry.secrets {
                credentials.mcp_credential_store(reference, value)?;
                stored.push(reference.clone());
            }
        }
        for entry in &plan.entries {
            let path = server_path(app_data, &entry.name);
            crate::supervisor::paths::write_atomic(&path, &entry.config.to_string())
                .map_err(|e| format!("cannot write {}: {e}", entry.name))?;
            written.push(entry.name.clone());
            let record = Record {
                consent_digest: Some(String::new()),
                ..Record::default()
            };
            lifecycle::save(app_data, &entry.name, &record)?;
        }
        Ok(())
    })();
    if result.is_err() {
        for name in &written {
            let _ = std::fs::remove_file(server_path(app_data, name));
            let _ = lifecycle::remove(app_data, name);
        }
        for reference in &stored {
            let _ = credentials.mcp_credential_remove(reference);
        }
    }
    result
}

/// What the user sees before committing: configs (which hold only
/// references), the names of the values moved to the credential store, notes
/// and errors.
pub fn plan_json(plan: &Plan) -> Json {
    let entries = plan.entries.iter().map(|entry| {
        Json::object(vec![
            ("name", Json::string(&entry.name)),
            ("config", entry.config.clone()),
            (
                "moved_to_credential_store",
                Json::Array(entry.secrets.iter().map(|(r, _)| Json::string(r)).collect()),
            ),
            (
                "notes",
                Json::Array(entry.notes.iter().map(Json::string).collect()),
            ),
        ])
    });
    let errors = plan.errors.iter().map(|(name, error)| {
        Json::object(vec![
            ("name", Json::string(name)),
            ("error", Json::string(error)),
        ])
    });
    Json::object(vec![
        ("entries", Json::Array(entries.collect())),
        ("errors", Json::Array(errors.collect())),
    ])
}

#[cfg(test)]
#[path = "import_tests.rs"]
mod tests;
