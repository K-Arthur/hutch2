//! Reading a ZeroClaw plugin registry (`registry.json`) that the person names.
//! The registry is a list of packages: name, version, capabilities, the
//! package URL and its SHA-256. Signatures live in each package's manifest,
//! which only ZeroClaw's host reads, so every entry here is `unverified`.
//! An entry that does not parse is left out and reported, never guessed at.

use crate::json::Json;

use super::host::HostStatus;
use super::policy;

pub const MAX_ENTRIES: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub capabilities: Vec<String>,
    pub provides: String,
    pub package_url: String,
    pub sha256: String,
}

fn text(value: &Json, key: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        && name.as_bytes()[0].is_ascii_alphanumeric()
}

fn valid_version(version: &str) -> bool {
    let core = version.split(['-', '+']).next().unwrap_or("");
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// One registry entry, or why it was left out.
pub fn entry(value: &Json) -> Result<Entry, String> {
    let name = text(value, "name");
    if !valid_name(&name) {
        return Err("the name is missing or not a package name".to_string());
    }
    let version = text(value, "version");
    if !valid_version(&version) {
        return Err(format!("{name}: the version is not a semantic version"));
    }
    let sha256 = text(value, "sha256");
    if !valid_sha256(&sha256) {
        return Err(format!("{name} {version}: no SHA-256 for the package"));
    }
    let package_url = text(value, "url");
    let target = crate::mcp::net_guard::parse_target(&package_url)
        .map_err(|_| format!("{name} {version}: the package URL is not a valid URL"))?;
    if target.origin.scheme != "https" {
        return Err(format!("{name} {version}: the package URL is not https"));
    }
    let capabilities: Vec<String> = value
        .get("capabilities")
        .and_then(Json::as_array)
        .unwrap_or(&[])
        .iter()
        .filter_map(|c| c.as_str().map(str::to_string))
        .collect();
    if capabilities.is_empty() {
        return Err(format!("{name} {version}: no capabilities"));
    }
    Ok(Entry {
        description: text(value, "description").chars().take(500).collect(),
        author: text(value, "author").chars().take(120).collect(),
        provides: text(value, "provides").chars().take(120).collect(),
        name,
        version,
        capabilities,
        package_url,
        sha256,
    })
}

/// Every entry of a registry document, and the reasons for those left out.
pub fn parse(document: &Json) -> Result<(Vec<Entry>, Vec<String>), String> {
    let list = document
        .get("plugins")
        .and_then(Json::as_array)
        .ok_or("the registry has no plugins list")?;
    if list.len() > MAX_ENTRIES {
        return Err(format!(
            "the registry lists more than {MAX_ENTRIES} packages"
        ));
    }
    let mut entries = Vec::new();
    let mut issues = Vec::new();
    for item in list {
        match entry(item) {
            Ok(entry) => entries.push(entry),
            Err(reason) => issues.push(reason),
        }
    }
    entries.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    Ok((entries, issues))
}

fn strings(items: &[String]) -> Json {
    Json::array(items.iter().map(Json::string).collect())
}

/// One entry as the catalog shows it, with what it would need and whether
/// it can be installed now.
pub fn entry_json(entry: &Entry, host: &HostStatus) -> Json {
    let (classes, unsupported) = policy::needs(&entry.capabilities);
    let supported = unsupported.is_empty();
    let blocked_by = if !host.available {
        Json::string("plugin_host_unavailable")
    } else if !supported {
        Json::string("unsupported_capability")
    } else {
        Json::Null
    };
    let installable = host.available && supported;
    let needs: Vec<String> = classes.iter().map(|c| c.as_str().to_string()).collect();
    Json::object(vec![
        ("name", Json::string(&entry.name)),
        ("version", Json::string(&entry.version)),
        ("description", Json::string(&entry.description)),
        ("author", Json::string(&entry.author)),
        ("capabilities", strings(&entry.capabilities)),
        ("provides", Json::string(&entry.provides)),
        ("package_url", Json::string(&entry.package_url)),
        ("sha256", Json::string(&entry.sha256)),
        ("trust", Json::string("unverified")),
        ("needs", strings(&needs)),
        ("unsupported_capabilities", strings(&unsupported)),
        ("installable", Json::Bool(installable)),
        ("digest", Json::string(super::ops::digest(entry))),
        ("blocked_by", blocked_by),
    ])
}

/// Fetches a registry. The URL goes through `net_guard` like any remote
/// address: https, no private or metadata addresses, no redirects.
pub fn fetch(registry_url: &str) -> Result<(Vec<Entry>, Vec<String>), String> {
    let target = crate::mcp::net_guard::parse_target(registry_url)?;
    if target.origin.scheme != "https" {
        return Err("the registry URL must be https".to_string());
    }
    let reply = crate::mcp::oauth::fetch::get_json(registry_url, false)?;
    if reply.status != 200 {
        return Err(format!("the registry answered HTTP {}", reply.status));
    }
    parse(&reply.json)
}

/// The entry for exactly `name` and `version`, read from the registry now.
pub fn find(registry_url: &str, name: &str, version: &str) -> Result<Option<Entry>, String> {
    let (entries, _) = fetch(registry_url)?;
    Ok(entries
        .into_iter()
        .find(|entry| entry.name == name && entry.version == version))
}

/// Lists a registry with what each package needs and whether it can be
/// installed now.
pub fn browse(registry_url: &str, host: &HostStatus) -> Result<Json, String> {
    let (entries, issues) = fetch(registry_url)?;
    Ok(Json::object(vec![
        ("registry", Json::string(registry_url)),
        ("host", host.to_json()),
        (
            "plugins",
            Json::array(entries.iter().map(|e| entry_json(e, host)).collect()),
        ),
        ("issues", strings(&issues)),
    ]))
}

#[cfg(test)]
mod tests;
