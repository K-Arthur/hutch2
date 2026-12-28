//! What a server config would do, shown before the user agrees to it. For a
//! local command that is the exact program (resolved on `PATH` and hashed),
//! its arguments, its working folder and the names of the variables it gets;
//! for a remote server it is the origin, where its name resolves and how it
//! signs in. The preview is hashed into a consent digest: installing requires
//! the digest the user saw, so a config that changed after review is refused.

use std::path::{Path, PathBuf};

use crate::json::Json;
use crate::sha256::{sha256_file, sha256_hex};

use super::config::{McpServerConfig, server_path};
use super::net_guard::{admit, parse_target};
use super::secret_shape::{looks_like_secret, secret_args};
use super::stdio_env::{PASSED, base_env};

const LAUNCHERS: &[&str] = &["npx", "bunx", "pnpx", "uvx"];
const QUERY_SECRETS: &[&str] = &[
    "token",
    "key",
    "apikey",
    "api_key",
    "secret",
    "password",
    "sig",
    "auth",
    "access_token",
];

pub struct Preview {
    pub json: Json,
    pub digest: String,
    pub refusals: Vec<String>,
}

pub fn inspect(app_data: &Path, config: &McpServerConfig) -> Preview {
    let mut refusals = Vec::new();
    let mut warnings = Vec::new();
    let mut fields = vec![
        ("name", Json::string(&config.name)),
        ("transport", Json::string(&config.transport)),
        (
            "name_taken",
            Json::from(server_path(app_data, &config.name).exists()),
        ),
    ];
    if config.is_http() {
        fields.extend(remote_fields(config, &mut refusals, &mut warnings));
    } else {
        fields.extend(local_fields(config, &mut refusals, &mut warnings));
    }
    fields.push(("tools_allowed", strings(&config.allowlist)));
    fields.push(("warnings", strings(&warnings)));
    fields.push(("refusals", strings(&refusals)));
    let body = Json::object(fields.clone());
    let digest = sha256_hex(body.to_string().as_bytes());
    fields.push(("consent_digest", Json::string(&digest)));
    Preview {
        json: Json::object(fields),
        digest,
        refusals,
    }
}

fn strings(items: &[String]) -> Json {
    Json::Array(items.iter().map(Json::string).collect())
}

fn local_fields(
    config: &McpServerConfig,
    refusals: &mut Vec<String>,
    warnings: &mut Vec<String>,
) -> Vec<(&'static str, Json)> {
    let resolved = resolve_program(&config.command, config.cwd.as_deref());
    let hash = resolved.as_ref().and_then(|path| sha256_file(path).ok());
    if resolved.is_none() {
        refusals.push("program_not_found".to_string());
    }
    for index in secret_args(&config.args) {
        refusals.push(format!("credential_in_argument:{index}"));
    }
    for (name, value) in &config.env {
        if looks_like_secret(value) {
            refusals.push(format!("credential_in_env:{name}"));
        }
    }
    if let Some(note) = launcher_note(&config.command, &config.args) {
        warnings.push(note);
    }
    if let Some(cwd) = &config.cwd
        && !Path::new(cwd).is_dir()
    {
        refusals.push("working_folder_missing".to_string());
    }
    let shown_path = resolved.as_ref().map(|p| p.to_string_lossy().to_string());
    vec![
        ("kind", Json::string("local_command")),
        ("command", Json::string(&config.command)),
        ("program", Json::from(shown_path)),
        ("program_sha256", Json::from(hash)),
        ("args", strings(&config.args)),
        ("cwd", Json::from(config.cwd.clone())),
        ("env", env_names(config)),
    ]
}

fn env_names(config: &McpServerConfig) -> Json {
    let mut rows = Vec::new();
    let present = base_env();
    for name in PASSED.iter().filter(|name| present.contains_key(**name)) {
        rows.push(env_row(name, "passed_from_hutch"));
    }
    rows.push(env_row("HUTCH_WORKSPACE", "hutch"));
    for name in config.env.keys() {
        rows.push(env_row(name, "config"));
    }
    for name in config.env_refs.keys() {
        rows.push(env_row(name, "credential_store"));
    }
    Json::Array(rows)
}

fn env_row(name: &str, source: &str) -> Json {
    Json::object(vec![
        ("name", Json::string(name)),
        ("source", Json::string(source)),
    ])
}

/// The file the OS would run for `command`: a path is taken as given (relative
/// to `cwd`), a bare name is searched on the `PATH` the server will get.
pub fn resolve_program(command: &str, cwd: Option<&str>) -> Option<PathBuf> {
    if command.contains('/') || command.contains('\\') {
        let path = match cwd {
            Some(dir) if Path::new(command).is_relative() => Path::new(dir).join(command),
            _ => PathBuf::from(command),
        };
        return path.is_file().then(|| path.canonicalize().unwrap_or(path));
    }
    let search = base_env().get("PATH").cloned().unwrap_or_default();
    let extensions: Vec<String> = match base_env().get("PATHEXT") {
        Some(list) => list.split(';').map(str::to_ascii_lowercase).collect(),
        None => vec![String::new()],
    };
    for dir in std::env::split_paths(&search) {
        for extension in &extensions {
            let candidate = dir.join(format!("{command}{extension}"));
            if candidate.is_file() {
                return Some(candidate.canonicalize().unwrap_or(candidate));
            }
        }
    }
    None
}

/// A package launcher downloads and runs code at every start, so the version
/// it fetches matters. `None` when the command is not a known launcher.
pub fn launcher_note(command: &str, args: &[String]) -> Option<String> {
    let base = Path::new(command)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(command);
    let rest: &[String] = match base {
        name if LAUNCHERS.contains(&name) => args,
        "pnpm" | "yarn" if args.first().map(String::as_str) == Some("dlx") => &args[1..],
        "pipx" if args.first().map(String::as_str) == Some("run") => &args[1..],
        _ => return None,
    };
    let package = rest.iter().find(|arg| !arg.starts_with('-'))?;
    if is_pinned(package) {
        Some(format!("package_download:{package}"))
    } else {
        Some(format!("unpinned_package:{package}"))
    }
}

fn is_pinned(package: &str) -> bool {
    if let Some((_, version)) = package.split_once("==") {
        return !version.is_empty();
    }
    let version = match package.rfind('@') {
        Some(index) if index > 0 => &package[index + 1..],
        _ => return false,
    };
    !version.is_empty()
        && !matches!(version, "latest" | "next" | "*")
        && version.starts_with(|c: char| c.is_ascii_digit())
}

fn remote_fields(
    config: &McpServerConfig,
    refusals: &mut Vec<String>,
    warnings: &mut Vec<String>,
) -> Vec<(&'static str, Json)> {
    let url = config.url.clone().unwrap_or_default();
    let target = match parse_target(&url) {
        Ok(target) => target,
        Err(_) => {
            refusals.push("url_malformed".to_string());
            return vec![("kind", Json::string("remote_endpoint"))];
        }
    };
    if query_carries_secret(&target.path) {
        refusals.push("credential_in_url".to_string());
    }
    let address = match admit(&target, config.allow_private_network) {
        Ok(admitted) => Json::string(admitted.address.ip().to_string()),
        Err(error) => {
            refusals.push(format!("address_refused:{error}"));
            Json::Null
        }
    };
    if config.allow_private_network {
        warnings.push("private_network_allowed".to_string());
    }
    let mut headers: Vec<String> = config.header_refs.keys().cloned().collect();
    if config.oauth_ref.is_some() {
        headers.push("Authorization".to_string());
    }
    let sign_in = match (&config.oauth_ref, config.header_refs.is_empty()) {
        (Some(_), _) => "oauth",
        (None, false) => "credential_headers",
        (None, true) => "none",
    };
    let path_only = target.path.split('?').next().unwrap_or("/").to_string();
    vec![
        ("kind", Json::string("remote_endpoint")),
        ("origin", Json::string(target.origin.display())),
        ("path", Json::string(path_only)),
        ("address", address),
        ("sign_in", Json::string(sign_in)),
        ("headers", strings(&headers)),
    ]
}

fn query_carries_secret(path: &str) -> bool {
    let Some((_, query)) = path.split_once('?') else {
        return false;
    };
    query.split('&').any(|pair| {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = name.to_ascii_lowercase();
        QUERY_SECRETS.iter().any(|word| name.contains(word)) || looks_like_secret(value)
    })
}

#[cfg(test)]
#[path = "inspect_tests.rs"]
mod tests;
