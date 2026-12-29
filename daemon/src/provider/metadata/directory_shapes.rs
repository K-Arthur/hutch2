//! Provider-specific live model list shapes (OpenAI data, Gemini, Ollama tags).

use crate::json::Json;
use crate::provider::directory::HostedEntry;
use crate::provider::http::HttpTransport;
use crate::provider::matrix::{self, ModelsShape};
use crate::provider::types::ProviderInfo;

use super::{get_json, join_url};

pub(super) fn served(
    provider: &ProviderInfo,
    entry: &HostedEntry,
    secret: Option<&str>,
    transport: &dyn HttpTransport,
) -> Result<Vec<Json>, String> {
    let url = entry
        .models_url
        .map(str::to_string)
        .unwrap_or_else(|| join_url(&provider.api_base, "models"));
    let payload = get_json(transport, provider, secret, &url)?;
    let shape = matrix::find(entry.id)
        .map(|integration| integration.models_shape)
        .unwrap_or(ModelsShape::OpenAiData);
    match shape {
        ModelsShape::GeminiNative => gemini_models(&payload),
        ModelsShape::OllamaTags => ollama_models(&payload),
        _ => payload
            .get("data")
            .and_then(Json::as_array)
            .or_else(|| payload.as_array())
            .or_else(|| payload.get("models").and_then(Json::as_array))
            .map(<[Json]>::to_vec)
            .ok_or_else(|| "models response has no data array".to_string()),
    }
}

/// Normalize the native Gemini `models` array while keeping exact ids.
pub(super) fn gemini_models(payload: &Json) -> Result<Vec<Json>, String> {
    let items = payload
        .get("models")
        .and_then(Json::as_array)
        .ok_or_else(|| "Gemini models response has no models array".to_string())?;
    Ok(items
        .iter()
        .filter_map(|item| {
            let raw = item.get("name").and_then(Json::as_str)?;
            let id = raw.strip_prefix("models/").unwrap_or(raw);
            let methods: Vec<Json> = item
                .get("supportedGenerationMethods")
                .and_then(Json::as_array)
                .map(<[Json]>::to_vec)
                .unwrap_or_default();
            Some(Json::object(vec![
                ("id", Json::string(id)),
                (
                    "name",
                    Json::from(
                        item.get("displayName")
                            .and_then(Json::as_str)
                            .map(str::to_string),
                    ),
                ),
                ("gemini_methods", Json::Array(methods)),
            ]))
        })
        .collect())
}

pub(super) fn ollama_models(payload: &Json) -> Result<Vec<Json>, String> {
    let items = payload
        .get("models")
        .and_then(Json::as_array)
        .ok_or_else(|| "Ollama tags response has no models array".to_string())?;
    Ok(items
        .iter()
        .filter_map(|item| {
            let id = item
                .get("name")
                .and_then(Json::as_str)
                .or_else(|| item.get("model").and_then(Json::as_str))?;
            Some(Json::object(vec![
                ("id", Json::string(id)),
                ("name", Json::string(id)),
            ]))
        })
        .collect())
}

/// Gemini's list names models `models/<id>`; requests use `<id>`.
pub(super) fn find_served<'a>(served: &'a [Json], model: &str) -> Option<&'a Json> {
    served.iter().find(|entry| {
        entry
            .get("id")
            .and_then(Json::as_str)
            .is_some_and(|id| id == model || id.strip_prefix("models/") == Some(model))
    })
}

/// Hutch speaks chat completions to these providers. A list that names the
/// routes a model is served on must include that route.
pub(super) fn chat_capable(model: &str, listed: &Json) -> Result<(), String> {
    if let Some(methods) = listed.get("gemini_methods").and_then(Json::as_array) {
        let generate = methods
            .iter()
            .filter_map(Json::as_str)
            .any(|method| method == "generateContent");
        if generate {
            return Ok(());
        }
        return Err(format!(
            "model {model} is not served on generateContent, which is the route Hutch speaks"
        ));
    }
    let Some(routes) = listed.get("supported_endpoints").and_then(Json::as_array) else {
        return Ok(());
    };
    let chat = routes.iter().filter_map(Json::as_str).any(|route| {
        route.contains("chat/completions") || route == "chat.completions" || route == "chat"
    });
    if chat {
        Ok(())
    } else {
        Err(format!(
            "model {model} is not served on chat completions, which is the route Hutch speaks"
        ))
    }
}
