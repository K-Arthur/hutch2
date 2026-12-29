//! Provider-specific search requests and result normalization.
//!
//! Each backend validates only the controls its provider supports, sends one
//! authenticated request through `HttpTransport`, normalizes results to the
//! shared `SearchResult` shape and reports errors without ever echoing keys.

mod brave;
mod exa;
mod http;
mod tavily;

use crate::json::Json;
use crate::provider::credentials::CredentialStore;
use crate::provider::http::HttpTransport;

use super::WebSearchInput;
use super::providers::{self, SearchConfig, SearchProviderDef};
use super::response::SearchReport;

pub use http::SearchBackendError;

/// Effective per-call controls after merging the stored defaults with the
/// call's explicit request.
pub struct ResolvedSearch<'a> {
    pub definition: &'static SearchProviderDef,
    pub config: &'a SearchConfig,
    pub query: &'a str,
    pub max_results: u32,
    pub freshness: Option<&'a str>,
    pub depth: Option<&'a str>,
    pub api_key: &'a str,
}

/// Execute one search call on the configured non-OpenRouter backend.
pub fn execute(
    app_data: &std::path::Path,
    config: &SearchConfig,
    definition: &'static SearchProviderDef,
    credentials: &dyn CredentialStore,
    transport: &dyn HttpTransport,
    input: &WebSearchInput,
    max_results: u32,
) -> Result<SearchReport, SearchBackendError> {
    let freshness = input.freshness.as_deref().or(config.freshness.as_deref());
    let depth = input.depth.as_deref().or(config.depth.as_deref());
    if let Some(value) = freshness {
        providers::validate_freshness(definition, value)
            .map_err(|message| SearchBackendError::invalid("search_invalid_freshness", message))?;
    }
    if let Some(value) = depth {
        providers::validate_depth(definition, value)
            .map_err(|message| SearchBackendError::invalid("search_invalid_depth", message))?;
    }
    if definition.id == providers::DEFAULT_PROVIDER {
        return Err(SearchBackendError::invalid(
            "search_backend_internal",
            "OpenRouter search is handled by the hosted web_search path",
        ));
    }
    let key = providers::resolve_search_key(app_data, config, definition, credentials)
        .map_err(|message| SearchBackendError::auth("search_key_missing", message))?;
    let resolved = ResolvedSearch {
        definition,
        config,
        query: input.query.trim(),
        max_results: config.effective_max_results(max_results, definition),
        freshness,
        depth,
        api_key: &key,
    };
    match definition.id {
        "brave" => brave::search(&resolved, transport),
        "exa" => exa::search(&resolved, transport),
        "tavily" => tavily::search(&resolved, transport),
        other => Err(SearchBackendError::invalid(
            "search_provider_unknown",
            format!("search provider {other} has no wired backend"),
        )),
    }
}

fn report(
    provider: &str,
    definition: &SearchProviderDef,
    results: Vec<super::response::SearchResult>,
    answer: String,
    cost: Option<f64>,
    credits: Option<u64>,
) -> SearchReport {
    let count = results.len() as u64;
    SearchReport {
        provider: provider.to_string(),
        answer,
        results,
        searches: Some(1),
        result_count: count,
        per_result_cost_usd: cost.map(|total| {
            if count > 0 {
                total / count as f64
            } else {
                total
            }
        }),
        search_cost_usd: cost,
        pricing_available: cost.is_some(),
        generation_id: None,
        serving_endpoint: Some(definition.host.to_string()),
        prompt_tokens: 0,
        completion_tokens: 0,
        cached_input_tokens: 0,
        credits,
    }
}

fn normalize_timestamp(value: Option<&Json>) -> Option<String> {
    let text = match value {
        Some(Json::String(text)) => text.trim(),
        _ => return None,
    };
    if text.is_empty() || text.len() > 64 {
        return None;
    }
    if text.chars().any(|ch| ch.is_control()) {
        return None;
    }
    Some(text.to_string())
}

fn normalize_source(url: &str, fallback: Option<&str>) -> Option<String> {
    if let Some(source) = fallback.map(str::trim).filter(|value| !value.is_empty()) {
        return Some(source.chars().take(120).collect());
    }
    let rest = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    (!host.is_empty()).then(|| host.chars().take(120).collect())
}

#[cfg(test)]
mod tests;

#[allow(clippy::too_many_arguments)]
fn push_result(
    out: &mut Vec<super::response::SearchResult>,
    title: Option<&str>,
    url: Option<&str>,
    snippet: Option<&str>,
    published: Option<String>,
    source: Option<String>,
    author: Option<String>,
    score: Option<f64>,
    language: Option<String>,
) {
    let Some(url) = url.map(str::trim).filter(|item| !item.is_empty()) else {
        return;
    };
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return;
    }
    let title = title
        .unwrap_or("")
        .trim()
        .chars()
        .take(300)
        .collect::<String>();
    let snippet = snippet
        .unwrap_or("")
        .trim()
        .chars()
        .take(2000)
        .collect::<String>();
    out.push(super::response::SearchResult {
        title,
        url: url.to_string(),
        snippet,
        published_at: published,
        source: source.or_else(|| normalize_source(url, None)),
        author,
        score: score.filter(|value| value.is_finite()),
        language,
    });
}
