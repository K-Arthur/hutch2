use crate::json::Json;
use crate::provider::types::{ModelMetadata, ProviderRecord};

use super::WebSearchInput;
use super::response::SearchReport;
use super::{ENGINE, SERVER_TOOL};

pub(super) fn raw_input(
    skill_id: &str,
    input: &WebSearchInput,
    max_results: u32,
    definition: &super::providers::SearchProviderDef,
    notice: &str,
) -> Json {
    let is_openrouter = definition.id == super::providers::DEFAULT_PROVIDER;
    let server_tool = if is_openrouter {
        Json::string(SERVER_TOOL)
    } else {
        Json::Null
    };
    let card_title = if is_openrouter {
        format!("Web search via OpenRouter ({SERVER_TOOL}) — outside Zero Data Retention routing")
    } else {
        format!(
            "Web search via {} — outside Zero Data Retention routing",
            definition.display_name
        )
    };
    Json::object(vec![
        ("skill_id", Json::string(skill_id)),
        ("search_provider", Json::string(definition.id)),
        ("search_host", Json::string(definition.host)),
        ("query", Json::string(&input.query)),
        ("max_results", Json::from(max_results)),
        ("freshness", Json::from(input.freshness.clone())),
        ("depth", Json::from(input.depth.clone())),
        ("server_tool", server_tool.clone()),
        ("zdr_notice", Json::string(notice)),
        (
            "card",
            Json::object(vec![
                ("title", Json::string(card_title)),
                ("body", Json::string(notice)),
                ("server_tool", server_tool),
                ("search_provider", Json::string(definition.id)),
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
    notice: &str,
) -> String {
    let mut lines = vec![
        format!(
            "Web search via {} for skill {skill_id}: {}",
            report.provider, input.query
        ),
        String::new(),
    ];
    if !report.answer.trim().is_empty() {
        lines.push(report.answer.trim().to_string());
        lines.push(String::new());
    }
    if !report.results.is_empty() {
        lines.push("Results:".to_string());
        for (index, result) in report.results.iter().enumerate() {
            let mut line = format!(
                "{}. [{}]({}) {}",
                index + 1,
                result.title,
                result.url,
                result.snippet.trim()
            );
            if let Some(published) = &result.published_at {
                line.push_str(&format!(" · published {published}"));
            }
            if let Some(source) = &result.source {
                line.push_str(&format!(" · source {source}"));
            }
            lines.push(line);
        }
        lines.push(String::new());
    }
    lines.push(format!(
        "Per-result cost: {}; search cost: {}",
        money_text(report.per_result_cost_usd),
        money_text(report.search_cost_usd)
    ));
    lines.push(notice.to_string());
    lines.join("\n")
}

fn money_text(value: Option<f64>) -> String {
    match value {
        Some(amount) => format!("${amount:.8}"),
        None => "unknown".to_string(),
    }
}
