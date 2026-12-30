//! Provider-selectable web search: registry, selection config and
//! credential-reference resolution.
//!
//! Search stays a Hutch tool: the selected provider is operator-configured,
//! credentials live behind the credential-store allowlist, and every call
//! still passes through the skill gate and C2 policy from `websearch::mod`.

use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::provider::credentials::CredentialStore;
use crate::supervisor::paths::write_atomic;

pub const SCHEMA_VERSION: &str = crate::versions::WEBSEARCH_CONFIG_SCHEMA_VERSION;
pub const DEFAULT_PROVIDER: &str = "openrouter";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchProviderDef {
    pub id: &'static str,
    pub display_name: &'static str,
    pub host: &'static str,
    pub docs_url: &'static str,
    pub auth_header: &'static str,
    pub supports_freshness: bool,
    pub supports_depth: bool,
    pub supports_timestamps: bool,
    pub supports_cost_reporting: bool,
    pub max_results_limit: u32,
    pub notes: &'static str,
}

pub const PROVIDERS: &[SearchProviderDef] = &[
    SearchProviderDef {
        id: "openrouter",
        display_name: "OpenRouter web search",
        host: "openrouter.ai",
        docs_url: "https://openrouter.ai/docs/features/web-search",
        auth_header: "Authorization: Bearer <openrouter key>",
        supports_freshness: false,
        supports_depth: false,
        supports_timestamps: false,
        supports_cost_reporting: true,
        max_results_limit: 25,
        notes: "Existing hosted openrouter:web_search server tool (Exa engine). Uses the configured OpenRouter provider account key; result costs are read from the response.",
    },
    SearchProviderDef {
        id: "brave",
        display_name: "Brave Search API",
        host: "api.search.brave.com",
        docs_url: "https://api-dashboard.search.brave.com/app/documentation/web-search",
        auth_header: "X-Subscription-Token: <brave key>",
        supports_freshness: true,
        supports_depth: false,
        supports_timestamps: true,
        supports_cost_reporting: false,
        max_results_limit: 20,
        notes: "Brave Web Search endpoint with freshness (pd/pw/pm/py) and publication timestamps where Brave reports page_age; usage cost is provider-billed and not returned per call.",
    },
    SearchProviderDef {
        id: "exa",
        display_name: "Exa Search",
        host: "api.exa.ai",
        docs_url: "https://docs.exa.ai/reference/search",
        auth_header: "x-api-key: <exa key>",
        supports_freshness: true,
        supports_depth: true,
        supports_timestamps: true,
        supports_cost_reporting: true,
        max_results_limit: 25,
        notes: "Exa /search with depth mapped to search type (fast=keyword, balanced=auto, deep=neural), publication-date freshness, highlights and costDollars when Exa returns it.",
    },
    SearchProviderDef {
        id: "tavily",
        display_name: "Tavily Search",
        host: "api.tavily.com",
        docs_url: "https://docs.tavily.com/documentation/api-reference/endpoint/search",
        auth_header: "Authorization: Bearer <tavily key>",
        supports_freshness: true,
        supports_depth: true,
        supports_timestamps: true,
        supports_cost_reporting: false,
        max_results_limit: 20,
        notes: "Tavily /search with search_depth (basic/advanced), days-based freshness, published_date and score; credits are provider-side and not converted to USD.",
    },
];

pub fn find(id: &str) -> Option<&'static SearchProviderDef> {
    let needle = id.trim();
    PROVIDERS
        .iter()
        .find(|entry| entry.id.eq_ignore_ascii_case(needle))
}

pub fn is_known(id: &str) -> bool {
    find(id).is_some()
}

/// Selection plus optional query defaults stored at `<app-data>/websearch/config.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchConfig {
    pub provider: String,
    pub credential_ref: Option<String>,
    pub max_results: Option<u32>,
    pub freshness: Option<String>,
    pub depth: Option<String>,
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            provider: DEFAULT_PROVIDER.to_string(),
            credential_ref: None,
            max_results: None,
            freshness: None,
            depth: None,
        }
    }
}

impl SearchConfig {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("schema_version", Json::string(SCHEMA_VERSION)),
            ("provider", Json::string(&self.provider)),
            ("credential_ref", Json::from(self.credential_ref.clone())),
            ("max_results", Json::from(self.max_results)),
            ("freshness", Json::from(self.freshness.clone())),
            ("depth", Json::from(self.depth.clone())),
        ])
    }

    pub fn from_json(value: &Json) -> Result<Self, String> {
        let entries = value
            .as_object()
            .ok_or_else(|| "websearch config must be an object".to_string())?;
        for (key, _) in entries {
            if !matches!(
                key.as_str(),
                "schema_version"
                    | "provider"
                    | "credential_ref"
                    | "max_results"
                    | "freshness"
                    | "depth"
            ) {
                return Err(format!("websearch config has unknown field {key}"));
            }
        }
        if let Some(version) = value.get("schema_version").and_then(Json::as_str)
            && version != SCHEMA_VERSION
        {
            return Err(format!(
                "websearch config schema_version must be {SCHEMA_VERSION}"
            ));
        }
        let provider = value
            .get("provider")
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .unwrap_or(DEFAULT_PROVIDER)
            .to_string();
        let definition =
            find(&provider).ok_or_else(|| format!("unknown search provider {provider}"))?;
        let config = Self {
            provider: definition.id.to_string(),
            credential_ref: optional_text(value, "credential_ref")?,
            max_results: optional_count(value, "max_results", definition.max_results_limit)?,
            freshness: optional_text(value, "freshness")?,
            depth: optional_text(value, "depth")?,
        };
        config.validate(definition)?;
        Ok(config)
    }

    pub fn validate(&self, definition: &SearchProviderDef) -> Result<(), String> {
        if let Some(reference) = &self.credential_ref {
            validate_credential_ref(definition, reference)?;
        }
        if let Some(freshness) = &self.freshness {
            validate_freshness(definition, freshness)?;
        }
        if let Some(depth) = &self.depth {
            validate_depth(definition, depth)?;
        }
        Ok(())
    }

    pub fn effective_max_results(&self, requested: u32, definition: &SearchProviderDef) -> u32 {
        let base = self.max_results.unwrap_or(requested);
        base.min(requested.max(1))
            .clamp(1, definition.max_results_limit)
    }
}

fn optional_text(value: &Json, key: &str) -> Result<Option<String>, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("websearch config {key} must be a string or null")),
    }
}

fn optional_count(value: &Json, key: &str, limit: u32) -> Result<Option<u32>, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(item) => item
            .as_u64()
            .filter(|count| (1..=u64::from(limit)).contains(count))
            .map(|count| Some(count as u32))
            .ok_or_else(|| format!("websearch config {key} must be 1..={limit}")),
    }
}

pub fn validate_freshness(definition: &SearchProviderDef, value: &str) -> Result<(), String> {
    if !matches!(value, "pd" | "pw" | "pm" | "py") {
        return Err("search freshness must be pd, pw, pm or py".to_string());
    }
    if !definition.supports_freshness {
        return Err(format!(
            "search provider {} does not support freshness control",
            definition.id
        ));
    }
    Ok(())
}

pub fn validate_depth(definition: &SearchProviderDef, value: &str) -> Result<(), String> {
    if !matches!(value, "fast" | "balanced" | "deep") {
        return Err("search depth must be fast, balanced or deep".to_string());
    }
    if !definition.supports_depth {
        return Err(format!(
            "search provider {} does not support search depth control",
            definition.id
        ));
    }
    Ok(())
}

pub fn config_path(app_data: &Path) -> PathBuf {
    app_data.join("websearch").join("config.json")
}

/// Load the configured search provider; a missing file selects OpenRouter so
/// existing installations keep their exact behaviour.
pub fn load_config(app_data: &Path) -> Result<SearchConfig, String> {
    let path = config_path(app_data);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(SearchConfig::default());
        }
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    let value = json::parse(&text)
        .map_err(|error| format!("websearch config is not valid JSON: {error}"))?;
    SearchConfig::from_json(&value)
}

pub fn save_config(app_data: &Path, value: &Json) -> Result<SearchConfig, String> {
    let config = SearchConfig::from_json(value)?;
    let path = config_path(app_data);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    write_atomic(&path, &format!("{}\n", config.to_json()))
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    Ok(config)
}

/// Default credential reference for a search provider.
pub fn default_credential_ref(provider: &str) -> String {
    format!(
        "keychain:{}/{}",
        crate::setup::catalog::keychain_service(),
        provider
    )
}

/// Search credentials may only use the provider's dedicated keychain slot so a
/// search config can never point at another provider's stored model API key.
pub fn validate_credential_ref(
    definition: &SearchProviderDef,
    reference: &str,
) -> Result<(), String> {
    if reference == default_credential_ref(definition.id) {
        return Ok(());
    }
    Err(format!(
        "websearch credential_ref for {} must be {}",
        definition.id,
        default_credential_ref(definition.id)
    ))
}

/// Resolve only the reference string for one search provider.
pub fn credential_ref_for(config: &SearchConfig, definition: &SearchProviderDef) -> String {
    config
        .credential_ref
        .clone()
        .filter(|reference| reference == &default_credential_ref(definition.id))
        .unwrap_or_else(|| default_credential_ref(definition.id))
}

/// Read the provider key through the allowlisted credential store.
pub fn resolve_search_key(
    app_data: &Path,
    config: &SearchConfig,
    definition: &SearchProviderDef,
    credentials: &dyn CredentialStore,
) -> Result<String, String> {
    let reference = credential_ref_for(config, definition);
    if definition.id == DEFAULT_PROVIDER
        && let Some(secret) = legacy_openrouter_key(app_data, &reference, credentials)?
    {
        return Ok(secret);
    }
    credentials
        .provider_key_resolve(&reference)
        .map_err(|error| {
            format!(
                "search provider {} key is missing or unreadable at {reference}: {error}",
                definition.id
            )
        })
}

fn legacy_openrouter_key(
    app_data: &Path,
    reference: &str,
    credentials: &dyn CredentialStore,
) -> Result<Option<String>, String> {
    if reference != default_credential_ref(DEFAULT_PROVIDER) {
        return Ok(None);
    }
    let config = crate::provider::load_config(app_data)?;
    let Some(provider) = config
        .providers
        .values()
        .find(|record| record.provider.kind == crate::provider::types::ProviderKind::OpenRouter)
    else {
        return Ok(None);
    };
    crate::provider::metadata::resolve_secret(&provider.provider, credentials)
}

/// Provider list with the current selection and credential presence (never a secret).
pub fn providers_view(app_data: &Path, credentials: &dyn CredentialStore) -> Result<Json, String> {
    let config = load_config(app_data)?;
    let items = PROVIDERS
        .iter()
        .map(|definition| {
            let reference = credential_ref_for(&config, definition);
            let key_present = credentials
                .provider_key_present(&reference)
                .unwrap_or(false)
                || (definition.id == DEFAULT_PROVIDER
                    && legacy_openrouter_key(app_data, &reference, credentials)
                        .ok()
                        .flatten()
                        .is_some());
            Json::object(vec![
                ("id", Json::string(definition.id)),
                ("name", Json::string(definition.display_name)),
                ("host", Json::string(definition.host)),
                ("docs_url", Json::string(definition.docs_url)),
                ("auth_header", Json::string(definition.auth_header)),
                ("credential_ref", Json::string(&reference)),
                ("key_present", Json::from(key_present)),
                ("selected", Json::from(config.provider == definition.id)),
                (
                    "supports_freshness",
                    Json::from(definition.supports_freshness),
                ),
                ("supports_depth", Json::from(definition.supports_depth)),
                (
                    "supports_timestamps",
                    Json::from(definition.supports_timestamps),
                ),
                (
                    "supports_cost_reporting",
                    Json::from(definition.supports_cost_reporting),
                ),
                (
                    "max_results_limit",
                    Json::from(definition.max_results_limit),
                ),
                ("notes", Json::string(definition.notes)),
            ])
        })
        .collect();
    Ok(Json::object(vec![
        ("providers", Json::Array(items)),
        ("config", config.to_json()),
        ("default_provider", Json::string(DEFAULT_PROVIDER)),
    ]))
}
