use crate::json::Json;
use crate::provider::types::{ModelMetadata, ProviderRecord};

use super::WebSearchInput;
use super::response::SearchReport;
use super::{ENGINE, SERVER_TOOL, ZDR_NOTICE};

pub(super) fn raw_input(skill_id: &str, input: &WebSearchInput, max_results: u32) -> Json {
    Json::object(vec![
        ("skill_id", Json::string(skill_id)),
        ("query", Json::string(&input.query)),
        ("max_results", Json::from(max_results)),
        ("server_tool", Json::string(SERVER_TOOL)),
        ("zdr_notice", Json::string(ZDR_NOTICE)),
        (
            "card",
            Json::object(vec![
                (
                    "title",
                    Json::string(
                        "Web search via OpenRouter (openrouter:web_search) — outside Zero Data Retention routing",
                    ),
                ),
                ("body", Json::string(ZDR_NOTICE)),
                ("server_tool", Json::string(SERVER_TOOL)),
                ("zero_data_retention", Json::from(false)),
            ]),
        ),
    ])
}

pub(super) fn request_body(
    model: &ModelMetadata,
    provider: &ProviderRecord,
    input: &WebSearchInput,
    max_results: u32,
) -> Json {
    Json::object(vec![
        ("model", Json::string(&model.id)),
        (
            "messages",
            Json::Array(vec![Json::object(vec![
                ("role", Json::string("user")),
                ("content", Json::string(&input.query)),
            ])]),
        ),
        ("max_tokens", Json::from(1024)),
        ("usage", Json::object(vec![("include", Json::from(true))])),
        (
            "tools",
            Json::Array(vec![Json::object(vec![
                ("type", Json::string(SERVER_TOOL)),
                (
                    "parameters",
                    Json::object(vec![
                        ("engine", Json::string(ENGINE)),
                        ("max_uses", Json::from(1)),
                        ("max_results", Json::from(max_results)),
                    ]),
                ),
            ])]),
        ),
        ("provider", provider_routing(provider)),
    ])
}

fn provider_routing(provider: &ProviderRecord) -> Json {
    let mut entries = Vec::new();
    for (name, values) in [
        ("order", &provider.routing.order),
        ("only", &provider.routing.only),
        ("ignore", &provider.routing.ignore),
    ] {
        if !values.is_empty() {
            entries.push((
                name.to_string(),
                Json::Array(values.iter().map(Json::string).collect()),
            ));
        }
    }
    entries.push(("sort".to_string(), Json::string(&provider.routing.sort)));
    entries.push(("data_collection".to_string(), Json::string("deny")));
    entries.push(("require_parameters".to_string(), Json::from(true)));
    entries.push((
        "allow_fallbacks".to_string(),
        Json::from(provider.routing.allow_fallbacks),
    ));
    Json::Object(entries)
}

pub(super) fn request_headers(
    provider: &ProviderRecord,
    secret: Option<&str>,
) -> Vec<(String, String)> {
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    headers.extend(crate::provider::metadata::auth_headers(
        &provider.provider,
        secret,
    ));
    headers
}

pub(super) fn format_output(
    skill_id: &str,
    input: &WebSearchInput,
    report: &SearchReport,
) -> String {
    let mut lines = vec![
        format!("Web search for skill {skill_id}: {}", input.query),
        String::new(),
    ];
    if !report.answer.trim().is_empty() {
        lines.push(report.answer.trim().to_string());
        lines.push(String::new());
    }
    if !report.results.is_empty() {
        lines.push("Results:".to_string());
        for (index, result) in report.results.iter().enumerate() {
            lines.push(format!(
                "{}. [{}]({}) {}",
                index + 1,
                result.title,
                result.url,
                result.snippet.trim()
            ));
        }
        lines.push(String::new());
    }
    lines.push(format!(
        "Per-result cost: {}; search cost: {}",
        money_text(report.per_result_cost_usd),
        money_text(report.search_cost_usd)
    ));
    lines.push(ZDR_NOTICE.to_string());
    lines.join("\n")
}

fn money_text(value: Option<f64>) -> String {
    match value {
        Some(amount) => format!("${amount:.8}"),
        None => "unknown".to_string(),
    }
}
