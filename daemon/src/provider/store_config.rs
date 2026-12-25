use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::supervisor::paths;

use super::config_cache::invalidate_config;
use super::encode::provider_record_to_json;
use super::off_peak::OffPeakPolicy;
use super::parse::parse_provider_record;
use super::roles::RoleRouting;
use super::router_config::{parse_router_config, router_config_to_json};
use super::types::{ProviderRecord, RouterConfig};
use super::validate::validate_provider_record;
use super::validate_router::validate_router_config;

#[derive(Clone, Debug)]
pub struct LoadedConfig {
    pub app_data: PathBuf,
    pub providers: BTreeMap<String, ProviderRecord>,
    pub router: RouterConfig,
    pub roles: RoleRouting,
    pub off_peak: OffPeakPolicy,
}

pub fn providers_dir(app_data: &Path) -> PathBuf {
    app_data.join("providers")
}

pub fn provider_path(app_data: &Path, provider_id: &str) -> PathBuf {
    providers_dir(app_data).join(format!("{provider_id}.json"))
}

pub fn router_path(app_data: &Path) -> PathBuf {
    app_data.join("router.json")
}

pub fn load_providers(app_data: &Path) -> Result<BTreeMap<String, ProviderRecord>, String> {
    let directory = providers_dir(app_data);
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(BTreeMap::new());
        }
        Err(error) => return Err(format!("cannot read {}: {error}", directory.display())),
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|value| value.to_str()) == Some("json"))
        .collect();
    paths.sort();
    let mut providers = BTreeMap::new();
    for path in paths {
        let record = load_provider_file(&path)?;
        let stem = path
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("");
        if stem != record.provider.id {
            return Err(format!(
                "provider file {} must be named after provider id {}",
                path.display(),
                record.provider.id
            ));
        }
        if providers
            .insert(record.provider.id.clone(), record)
            .is_some()
        {
            return Err(format!("duplicate provider file for {stem}"));
        }
    }
    Ok(providers)
}

pub fn load_provider_file(path: &Path) -> Result<ProviderRecord, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let value = json::parse(&text)
        .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))?;
    if !super::migrate::is_current(&value) {
        return migrate_provider_file(path);
    }
    let record = parse_provider_record(&value)?;
    validate_provider_record(&record)?;
    Ok(record)
}

fn migrate_provider_file(path: &Path) -> Result<ProviderRecord, String> {
    let _guard = super::migrate::lock();
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let mut value = json::parse(&text)
        .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))?;
    let upgraded = super::migrate::upgrade_contract_version(&mut value, "provider record")?;
    let record = parse_provider_record(&value)?;
    validate_provider_record(&record)?;
    if upgraded {
        write_back(path, &value);
    }
    Ok(record)
}

/// Save an upgraded config file. If it cannot be written (a read-only config
/// folder), the upgraded copy in memory is still correct, so the load goes on
/// with it, and the daemon says so once per file instead of refusing to start.
fn write_back(path: &Path, value: &json::Json) {
    match paths::write_atomic(path, &format!("{value}\n")) {
        Ok(()) => invalidate_config(),
        Err(error) => super::migrate::warn_unwritten(path, &error.to_string()),
    }
}

pub fn load_router_config(app_data: &Path) -> Result<RouterConfig, String> {
    let path = router_path(app_data);
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let value = json::parse(&text)
        .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))?;
    if super::migrate::is_current(&value) {
        return parse_router_config(&value);
    }
    migrate_router_config(&path)
}

fn migrate_router_config(path: &Path) -> Result<RouterConfig, String> {
    let _guard = super::migrate::lock();
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let mut value = json::parse(&text)
        .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))?;
    let upgraded = super::migrate::upgrade_contract_version(&mut value, "router config")?;
    let config = parse_router_config(&value)?;
    if upgraded {
        write_back(path, &value);
    }
    Ok(config)
}

pub fn load_config(app_data: &Path) -> Result<LoadedConfig, String> {
    let providers = load_providers(app_data)?;
    if providers.is_empty() {
        return Err(format!(
            "no provider configuration in {}; run `hutch-daemon provider fetch` first",
            providers_dir(app_data).display()
        ));
    }
    let router = load_router_config(app_data)?;
    let (roles, off_peak) = load_routing_extensions(app_data)?;
    validate_router_config(&router, &providers)?;
    roles.validate(&providers)?;
    Ok(LoadedConfig {
        app_data: app_data.to_path_buf(),
        providers,
        router,
        roles,
        off_peak,
    })
}

/// Load optional role routing overrides and off-peak scheduling policy from
/// `router.json`. Both are additive fields on the existing router config.
pub fn load_routing_extensions(app_data: &Path) -> Result<(RoleRouting, OffPeakPolicy), String> {
    let path = router_path(app_data);
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let value = json::parse(&text)
        .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))?;
    let roles = RoleRouting::parse(value.get("roles"))?;
    let off_peak = OffPeakPolicy::parse(value.get("off_peak"))?;
    Ok((roles, off_peak))
}

pub fn write_provider_record(app_data: &Path, record: &ProviderRecord) -> Result<PathBuf, String> {
    let mut record = record.clone();
    record.contract_version =
        super::migrate::normalize_contract_version(&record.contract_version, "provider record")?;
    validate_provider_record(&record)?;
    let directory = providers_dir(app_data);
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
    let path = provider_path(app_data, &record.provider.id);
    let text = format!("{}\n", provider_record_to_json(&record));
    // A migration reads, upgrades and writes a file back under this lock. A
    // save made in between would be overwritten by the older upgraded copy.
    let _guard = super::migrate::lock();
    paths::write_atomic(&path, &text)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    invalidate_config();
    Ok(path)
}

pub fn write_router_config(app_data: &Path, router: &RouterConfig) -> Result<PathBuf, String> {
    let mut router = router.clone();
    router.contract_version =
        super::migrate::normalize_contract_version(&router.contract_version, "router config")?;
    let providers = load_providers(app_data)?;
    validate_router_config(&router, &providers)?;
    let path = router_path(app_data);
    // Taken after `load_providers`, which takes it too. It covers the read of
    // the old `context_management` as well as the write, so a migration cannot
    // slip between them.
    let _guard = super::migrate::lock();
    let value = with_preserved_fields(&path, router_config_to_json(&router));
    let text = format!("{value}\n");
    paths::write_atomic(&path, &text)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    invalidate_config();
    Ok(path)
}

fn with_preserved_fields(path: &Path, value: Json) -> Json {
    let existing = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| json::parse(&text).ok());
    let Json::Object(mut entries) = value else {
        return value;
    };
    for key in ["context_management", "roles", "off_peak"] {
        let Some(item) = existing.as_ref().and_then(|old| old.get(key)).cloned() else {
            continue;
        };
        entries.retain(|(name, _)| name != key);
        entries.push((key.to_string(), item));
    }
    Json::Object(entries)
}

pub fn provider_json(app_data: &Path, provider_id: &str) -> Result<Json, String> {
    load_provider_file(&provider_path(app_data, provider_id))
        .map(|record| provider_record_to_json(&record))
}
