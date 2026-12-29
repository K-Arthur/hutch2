//! Hook tokens: one per (assistant, webhook path), shown to the person once
//! and stored only as a SHA-256 digest in `<app-data>/hooks/tokens.json`
//! (mode 0600). Issuing again replaces the old token at once.

use std::path::{Path, PathBuf};

use crate::bots::triggers::EventTrigger;
use crate::json::{self, Json};

use crate::versions::HOOK_TOKENS_VERSION as FILE_VERSION;
const TOKEN_BYTES: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookToken {
    pub bot_id: String,
    pub path: String,
    pub sha256: String,
    pub created_at: String,
}

fn tokens_path(app_data: &Path) -> PathBuf {
    app_data.join("hooks").join("tokens.json")
}

/// The path as triggers and `/hooks/<path>` both name it: one leading slash.
pub fn normalize(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    }
}

pub fn list(app_data: &Path) -> Result<Vec<HookToken>, String> {
    let path = tokens_path(app_data);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    let value = json::parse(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    if value.get("schema_version").and_then(Json::as_str) != Some(FILE_VERSION) {
        return Err(format!("{} has an unknown schema_version", path.display()));
    }
    let items = value.get("tokens").and_then(Json::as_array).unwrap_or(&[]);
    items
        .iter()
        .map(|item| {
            let text = |key: &str| {
                item.get(key)
                    .and_then(Json::as_str)
                    .map(str::to_string)
                    .ok_or_else(|| format!("{}: a token entry has no {key}", path.display()))
            };
            Ok(HookToken {
                bot_id: text("bot_id")?,
                path: text("path")?,
                sha256: text("sha256")?,
                created_at: text("created_at")?,
            })
        })
        .collect()
}

fn write(app_data: &Path, tokens: &[HookToken]) -> Result<(), String> {
    let path = tokens_path(app_data);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let entries = tokens
        .iter()
        .map(|token| {
            Json::object(vec![
                ("bot_id", Json::string(&token.bot_id)),
                ("path", Json::string(&token.path)),
                ("sha256", Json::string(&token.sha256)),
                ("created_at", Json::string(&token.created_at)),
            ])
        })
        .collect();
    let document = Json::object(vec![
        ("schema_version", Json::string(FILE_VERSION)),
        ("tokens", Json::Array(entries)),
    ]);
    crate::supervisor::paths::write_atomic(&path, &format!("{document}\n"))
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    restrict(&path)
}

#[cfg(unix)]
fn restrict(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .map_err(|error| format!("cannot restrict {}: {error}", path.display()))
}

#[cfg(not(unix))]
fn restrict(_path: &Path) -> Result<(), String> {
    Ok(())
}

/// Whether the assistant has a webhook trigger on `path`.
pub fn trigger_exists(app_data: &Path, bot_id: &str, path: &str) -> Result<bool, String> {
    let wanted = normalize(path);
    Ok(crate::bots::config::load_optional(app_data, bot_id)?.is_some_and(|bot| {
        bot.triggers.iter().any(
            |trigger| matches!(trigger, EventTrigger::Webhook { path } if normalize(path) == wanted),
        )
    }))
}

/// Mints a token from the system's random source; fails closed without one.
fn mint() -> Result<String, String> {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes)
        .map_err(|_| "the system random source is unavailable".to_string())?;
    Ok(format!(
        "hk_{}",
        bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    ))
}

/// Issues (or replaces) the token for one trigger and returns it. The caller
/// shows it once; it is never stored or logged in the clear.
pub fn issue(app_data: &Path, bot_id: &str, path: &str, now: &str) -> Result<String, String> {
    let path = normalize(path);
    let token = mint()?;
    let mut tokens = list(app_data)?;
    tokens.retain(|entry| !(entry.bot_id == bot_id && entry.path == path));
    tokens.push(HookToken {
        bot_id: bot_id.to_string(),
        path,
        sha256: crate::sha256::sha256_hex(token.as_bytes()),
        created_at: now.to_string(),
    });
    write(app_data, &tokens)?;
    Ok(token)
}

/// Removes a trigger's token; `false` when it had none.
pub fn revoke(app_data: &Path, bot_id: &str, path: &str) -> Result<bool, String> {
    let path = normalize(path);
    let mut tokens = list(app_data)?;
    let before = tokens.len();
    tokens.retain(|entry| !(entry.bot_id == bot_id && entry.path == path));
    if tokens.len() == before {
        return Ok(false);
    }
    write(app_data, &tokens)?;
    Ok(true)
}

/// The assistants whose token for `path` is `candidate`. Every stored
/// digest for the path is compared in full, in constant time.
pub fn holders(app_data: &Path, path: &str, candidate: &str) -> Result<Vec<String>, String> {
    let path = normalize(path);
    let digest = crate::sha256::sha256_hex(candidate.as_bytes());
    let mut bots = Vec::new();
    for entry in list(app_data)? {
        if entry.path == path && constant_time_eq(&entry.sha256, &digest) {
            bots.push(entry.bot_id);
        }
    }
    Ok(bots)
}

fn constant_time_eq(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}
