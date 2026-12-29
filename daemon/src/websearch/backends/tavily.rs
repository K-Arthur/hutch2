//! Tavily Search backend (`POST /search`).

use crate::json::Json;
use crate::provider::http::HttpTransport;

use super::http::{SearchBackendError, send_json};
use super::{ResolvedSearch, normalize_source, normalize_timestamp, push_result, report};
use crate::websearch::response::SearchReport;

const ENDPOINT: &str = "https://api.tavily.com/search";

pub(super) fn search(
    resolved: &ResolvedSearch<'_>,
    transport: &dyn HttpTransport,
) -> Result<SearchReport, SearchBackendError> {
    let body = search_body(resolved);
    let headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        (
            "Authorization".to_string(),
            format!("Bearer {}", resolved.api_key),
        ),
    ];
    let (_, _, reply) = send_json(
        transport,
        "POST",
        ENDPOINT,
        headers,
        Some(&body),
        "tavily",
        resolved.api_key,
    )?;
    let results = parse_results(&reply);
    let credits = reply
        .get("usage")
        .and_then(|usage| usage.get("credits"))
        .and_then(Json::as_u64);
    let answer = reply
        .get("answer")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    Ok(report(
        "tavily",
        resolved.definition,
        results,
        answer,
        None,
        credits,
    ))
}

fn search_body(resolved: &ResolvedSearch<'_>) -> Json {
    let mut fields: Vec<(&str, Json)> = vec![
        ("query", Json::string(resolved.query)),
        ("max_results", Json::from(resolved.max_results)),
        (
            "search_depth",
            Json::string(if resolved.depth == Some("deep") {
                "advanced"
            } else {
                "basic"
            }),
        ),
        ("include_answer", Json::from(false)),
        ("include_raw_content", Json::from(false)),
    ];
    if let Some(freshness) = resolved.freshness {
        let days = match freshness {
            "pd" => 1,
            "pw" => 7,
            "pm" => 30,
            _ => 365,
        };
        fields.push(("days", Json::from(days)));
    }
    Json::object(fields)
}

fn parse_results(body: &Json) -> Vec<crate::websearch::response::SearchResult> {
    let mut results = Vec::new();
    let Some(items) = body.get("results").and_then(Json::as_array) else {
        return results;
    };
    for item in items {
        let title = item.get("title").and_then(Json::as_str);
        let url = item.get("url").and_then(Json::as_str);
        let snippet = item
            .get("content")
            .or_else(|| item.get("raw_content"))
            .and_then(Json::as_str);
        let published = normalize_timestamp(item.get("published_date"));
        let source = normalize_source(url.unwrap_or(""), None);
        let score = item.get("score").and_then(Json::as_f64);
        push_result(
            &mut results,
            title,
            url,
            snippet,
            published,
            source,
            None,
            score,
            None,
        );
    }
    results
}
