//! Exa Search backend (`POST /search`).

use crate::json::Json;
use crate::provider::http::HttpTransport;

use super::http::{SearchBackendError, send_json};
use super::{ResolvedSearch, normalize_source, normalize_timestamp, push_result, report};
use crate::websearch::response::SearchReport;

const ENDPOINT: &str = "https://api.exa.ai/search";

pub(super) fn search(
    resolved: &ResolvedSearch<'_>,
    transport: &dyn HttpTransport,
) -> Result<SearchReport, SearchBackendError> {
    let body = search_body(resolved);
    let headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("x-api-key".to_string(), resolved.api_key.to_string()),
    ];
    let (_, _, reply) = send_json(
        transport,
        "POST",
        ENDPOINT,
        headers,
        Some(&body),
        "exa",
        resolved.api_key,
    )?;
    let results = parse_results(&reply);
    let cost = reply
        .get("costDollars")
        .and_then(|cost| cost.get("total"))
        .and_then(Json::as_f64)
        .filter(|value| value.is_finite() && *value >= 0.0);
    let answer = reply
        .get("answer")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    Ok(report(
        "exa",
        resolved.definition,
        results,
        answer,
        cost,
        None,
    ))
}

fn search_body(resolved: &ResolvedSearch<'_>) -> Json {
    let mut fields: Vec<(&str, Json)> = vec![
        ("query", Json::string(resolved.query)),
        ("numResults", Json::from(resolved.max_results)),
        (
            "type",
            Json::string(match resolved.depth.unwrap_or("balanced") {
                "fast" => "keyword",
                "deep" => "neural",
                _ => "auto",
            }),
        ),
        (
            "contents",
            Json::object(vec![
                (
                    "text",
                    Json::object(vec![("maxCharacters", Json::from(1200))]),
                ),
                ("highlights", Json::from(true)),
            ]),
        ),
    ];
    if let Some(freshness) = resolved.freshness {
        let days = match freshness {
            "pd" => 1,
            "pw" => 7,
            "pm" => 30,
            _ => 365,
        };
        if let Some(since) =
            crate::time::subtract_seconds(&crate::time::now_rfc3339(), days * 86_400)
        {
            fields.push(("startPublishedDate", Json::string(since)));
        }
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
            .get("highlights")
            .and_then(Json::as_array)
            .map(|highlights| {
                highlights
                    .iter()
                    .filter_map(Json::as_str)
                    .collect::<Vec<_>>()
                    .join(" … ")
            })
            .filter(|text| !text.is_empty())
            .or_else(|| item.get("text").and_then(Json::as_str).map(str::to_string));
        let published = normalize_timestamp(item.get("publishedDate"));
        let source = item
            .get("author")
            .and_then(Json::as_str)
            .map(str::to_string)
            .or_else(|| normalize_source(url.unwrap_or(""), None));
        let author = item
            .get("author")
            .and_then(Json::as_str)
            .map(str::to_string);
        let score = item.get("score").and_then(Json::as_f64);
        push_result(
            &mut results,
            title,
            url,
            snippet.as_deref(),
            published,
            source,
            author,
            score,
            None,
        );
    }
    results
}
