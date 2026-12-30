use crate::json::Json;

use super::ENGINE;

#[derive(Clone, Debug)]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
    pub published_at: Option<String>,
    pub source: Option<String>,
    pub author: Option<String>,
    pub score: Option<f64>,
    pub language: Option<String>,
}

impl SearchResult {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("title", Json::string(&self.title)),
            ("url", Json::string(&self.url)),
            ("snippet", Json::string(&self.snippet)),
            ("published_at", Json::from(self.published_at.clone())),
            ("source", Json::from(self.source.clone())),
            ("author", Json::from(self.author.clone())),
            ("score", Json::from(self.score)),
            ("language", Json::from(self.language.clone())),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct SearchReport {
    pub provider: String,
    pub answer: String,
    pub results: Vec<SearchResult>,
    pub searches: Option<u64>,
    pub result_count: u64,
    pub per_result_cost_usd: Option<f64>,
    pub search_cost_usd: Option<f64>,
    pub pricing_available: bool,
    pub generation_id: Option<String>,
    pub serving_endpoint: Option<String>,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub cached_input_tokens: u64,
    pub credits: Option<u64>,
}

pub fn parse_response(body: &str) -> Result<SearchReport, String> {
    let value = crate::json::parse(body)
        .map_err(|error| format!("OpenRouter web search response is not JSON: {error}"))?;
    let choice = value
        .get("choices")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .ok_or_else(|| "OpenRouter web search response has no choices".to_string())?;
    let message = choice.get("message").unwrap_or(&Json::Null);
    let answer = message_content(message);
    let results = annotations(message);
    let usage = parse_usage(
        value.get("usage").unwrap_or(&Json::Null),
        results.len() as u64,
    );
    let (per_result_cost_usd, search_cost_usd, pricing_available) = resolve_cost(
        usage.explicit_per_result,
        usage.explicit_total,
        usage.searches,
        usage.result_count,
    );
    Ok(SearchReport {
        provider: "openrouter".to_string(),
        answer,
        results,
        searches: usage.searches,
        result_count: usage.result_count,
        per_result_cost_usd,
        search_cost_usd,
        pricing_available,
        generation_id: value.get("id").and_then(Json::as_str).map(str::to_string),
        serving_endpoint: value
            .get("provider")
            .and_then(Json::as_str)
            .map(str::to_string),
        prompt_tokens: usage.prompt_tokens,
        completion_tokens: usage.completion_tokens,
        cached_input_tokens: usage.cached_input_tokens,
        credits: None,
    })
}

struct UsageFacts {
    searches: Option<u64>,
    result_count: u64,
    explicit_per_result: Option<f64>,
    explicit_total: Option<f64>,
    prompt_tokens: u64,
    completion_tokens: u64,
    cached_input_tokens: u64,
}

fn parse_usage(usage: &Json, annotation_count: u64) -> UsageFacts {
    let details = usage.get("server_tool_use_details").unwrap_or(&Json::Null);
    let searches = details
        .get("web_search_requests")
        .and_then(Json::as_u64)
        .or_else(|| {
            usage
                .get("server_tool_use")
                .and_then(|value| value.get("web_search_requests"))
                .and_then(Json::as_u64)
        });
    let explicit_results = details
        .get("web_search_results")
        .and_then(Json::as_u64)
        .or_else(|| usage.get("web_search_results").and_then(Json::as_u64));
    let explicit_per_result = details
        .get("per_result_cost_usd")
        .and_then(Json::as_f64)
        .or_else(|| usage.get("per_result_cost_usd").and_then(Json::as_f64));
    let explicit_total = details
        .get("web_search_cost_usd")
        .and_then(Json::as_f64)
        .or_else(|| usage.get("web_search_cost_usd").and_then(Json::as_f64))
        .or_else(|| {
            usage
                .get("cost_details")
                .and_then(|value| value.get("web_search"))
                .and_then(Json::as_f64)
        });
    UsageFacts {
        searches,
        result_count: explicit_results.unwrap_or(annotation_count),
        explicit_per_result,
        explicit_total,
        prompt_tokens: usage
            .get("prompt_tokens")
            .and_then(Json::as_u64)
            .or_else(|| usage.get("input_tokens").and_then(Json::as_u64))
            .unwrap_or(0),
        completion_tokens: usage
            .get("completion_tokens")
            .and_then(Json::as_u64)
            .or_else(|| usage.get("output_tokens").and_then(Json::as_u64))
            .unwrap_or(0),
        cached_input_tokens: usage
            .get("prompt_tokens_details")
            .and_then(|value| value.get("cached_tokens"))
            .and_then(Json::as_u64)
            .unwrap_or(0),
    }
}

fn resolve_cost(
    explicit_per_result: Option<f64>,
    explicit_total: Option<f64>,
    searches: Option<u64>,
    result_count: u64,
) -> (Option<f64>, Option<f64>, bool) {
    let per_result = explicit_per_result.and_then(finite_non_negative);
    let total = explicit_total.and_then(finite_non_negative);
    if let Some(total) = total {
        let per = per_result.or_else(|| (result_count > 0).then(|| total / result_count as f64));
        return (per, Some(total), true);
    }
    if let Some(per) = per_result {
        return (Some(per), Some(per * result_count as f64), true);
    }
    let Some(searches) = searches else {
        return (None, None, false);
    };
    if ENGINE != "exa" {
        return (None, None, false);
    }
    let base = 0.007 * searches as f64;
    let included = searches.saturating_mul(10);
    let extra = result_count.saturating_sub(included) as f64 * 0.001;
    let total = base + extra;
    let per = (result_count > 0).then(|| total / result_count as f64);
    (per, Some(total), true)
}

fn finite_non_negative(value: f64) -> Option<f64> {
    (value.is_finite() && value >= 0.0).then_some(value)
}

fn message_content(message: &Json) -> String {
    if let Some(text) = message.get("content").and_then(Json::as_str) {
        return text.to_string();
    }
    message
        .get("content")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("text").and_then(Json::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

fn annotations(message: &Json) -> Vec<SearchResult> {
    let Some(items) = message.get("annotations").and_then(Json::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            if item.get("type").and_then(Json::as_str) != Some("url_citation") {
                return None;
            }
            let citation = item.get("url_citation").unwrap_or(item);
            Some(SearchResult {
                title: citation
                    .get("title")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_string(),
                url: citation
                    .get("url")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_string(),
                snippet: citation
                    .get("content")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_string(),
                published_at: None,
                source: None,
                author: None,
                score: None,
                language: None,
            })
        })
        .collect()
}
