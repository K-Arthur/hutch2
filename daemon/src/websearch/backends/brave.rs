//! Brave Search API backend (`GET /res/v1/web/search`).

use crate::json::Json;
use crate::provider::http::HttpTransport;

use super::http::{SearchBackendError, encode_query, send_json};
use super::{ResolvedSearch, normalize_source, normalize_timestamp, push_result, report};
use crate::websearch::response::SearchReport;

const ENDPOINT: &str = "https://api.search.brave.com/res/v1/web/search";

pub(super) fn search(
    resolved: &ResolvedSearch<'_>,
    transport: &dyn HttpTransport,
) -> Result<SearchReport, SearchBackendError> {
    let mut url = format!(
        "{ENDPOINT}?q={}&count={}&text_decorations=false&extra_snippets=true",
        encode_query(resolved.query),
        resolved.max_results
    );
    if let Some(freshness) = resolved.freshness {
        url.push_str("&freshness=");
        url.push_str(freshness);
    }
    let headers = vec![
        ("Accept".to_string(), "application/json".to_string()),
        (
            "X-Subscription-Token".to_string(),
            resolved.api_key.to_string(),
        ),
    ];
    let (_, _, body) = send_json(
        transport,
        "GET",
        &url,
        headers,
        None,
        "brave",
        resolved.api_key,
    )?;
    let results = parse_results(&body);
    Ok(report(
        "brave",
        resolved.definition,
        results,
        String::new(),
        None,
        None,
    ))
}

fn parse_results(body: &Json) -> Vec<crate::websearch::response::SearchResult> {
    let mut results = Vec::new();
    let Some(items) = body
        .get("web")
        .and_then(|web| web.get("results"))
        .and_then(Json::as_array)
    else {
        return results;
    };
    for item in items {
        let title = item.get("title").and_then(Json::as_str);
        let url = item.get("url").and_then(Json::as_str);
        let snippet = snippet(item);
        let published = normalize_timestamp(item.get("page_age").or_else(|| item.get("age")));
        let source = item
            .get("profile")
            .and_then(|profile| profile.get("name"))
            .and_then(Json::as_str)
            .map(str::to_string)
            .or_else(|| {
                item.get("meta_url")
                    .and_then(|meta| meta.get("hostname"))
                    .and_then(Json::as_str)
                    .map(str::to_string)
            })
            .or_else(|| normalize_source(url.unwrap_or(""), None));
        let language = item
            .get("language")
            .and_then(Json::as_str)
            .map(str::to_string);
        push_result(
            &mut results,
            title,
            url,
            snippet.as_deref(),
            published,
            source,
            None,
            None,
            language,
        );
    }
    results
}

fn snippet(item: &Json) -> Option<String> {
    if let Some(description) = item.get("description").and_then(Json::as_str) {
        return Some(description.to_string());
    }
    let extra = item.get("extra_snippets").and_then(Json::as_array)?;
    let joined = extra
        .iter()
        .filter_map(Json::as_str)
        .collect::<Vec<_>>()
        .join(" … ");
    (!joined.is_empty()).then_some(joined)
}
