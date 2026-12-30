//! Native Google Gemini API request and response adapter. Kept separate from
//! the OpenAI-compatible path so the provider protocol is truthful.

use crate::json::Json;

use super::multimodal::{ContentBlock, ToolResultMessage};
use super::prompt::PromptAssembly;
use super::request::ProviderAnswer;
use super::routing::RunRequest;
use super::types::ProviderInfo;

pub fn request_body(
    _model_id: &str,
    request: &RunRequest,
    assembly: &PromptAssembly,
    max_tokens: u32,
) -> Json {
    let mut entries = vec![("contents".to_string(), contents(request, assembly))];
    if !assembly.prefix.is_empty() {
        entries.push((
            "systemInstruction".to_string(),
            Json::object(vec![(
                "parts",
                Json::Array(vec![Json::object(vec![(
                    "text",
                    Json::string(&assembly.prefix),
                )])]),
            )]),
        ));
    }
    let mut config = vec![("maxOutputTokens".to_string(), Json::from(max_tokens))];
    if let Some(temperature) = request_temperature() {
        config.push(("temperature".to_string(), Json::from(temperature)));
    }
    entries.push(("generationConfig".to_string(), Json::Object(config)));
    Json::Object(entries)
}

fn request_temperature() -> Option<f64> {
    None
}

fn contents(request: &RunRequest, assembly: &PromptAssembly) -> Json {
    let mut items = Vec::new();
    let mut parts = Vec::new();
    push_text(&mut parts, &assembly.volatile);
    for block in &request.attachments {
        push_block(&mut parts, block);
    }
    if !parts.is_empty() {
        items.push(Json::object(vec![
            ("role", Json::string("user")),
            ("parts", Json::Array(parts)),
        ]));
    }
    for result in &request.tool_results {
        items.push(tool_result_content(result));
    }
    Json::Array(items)
}

fn push_text(parts: &mut Vec<Json>, text: &str) {
    if !text.is_empty() {
        parts.push(Json::object(vec![("text", Json::string(text))]));
    }
}

fn push_block(parts: &mut Vec<Json>, block: &ContentBlock) {
    match block {
        ContentBlock::Text(text) => push_text(parts, text),
        ContentBlock::Image(image) => parts.push(Json::object(vec![(
            "inlineData",
            Json::object(vec![
                ("mimeType", Json::string(&image.mime)),
                ("data", Json::string(&image.data_base64)),
            ]),
        )])),
    }
}

fn tool_result_content(result: &ToolResultMessage) -> Json {
    let mut parts = Vec::new();
    let label = match &result.name {
        Some(name) => format!("[tool_result {} name={}]", result.tool_call_id, name),
        None => format!("[tool_result {}]", result.tool_call_id),
    };
    parts.push(Json::object(vec![(
        "text",
        Json::string(format!("{label}\n{}", result.text())),
    )]));
    for image in result.images() {
        parts.push(Json::object(vec![(
            "inlineData",
            Json::object(vec![
                ("mimeType", Json::string(&image.mime)),
                ("data", Json::string(&image.data_base64)),
            ]),
        )]));
    }
    Json::object(vec![
        ("role", Json::string("user")),
        ("parts", Json::Array(parts)),
    ])
}

pub fn parse_answer(_provider: &ProviderInfo, value: &Json) -> Result<ProviderAnswer, String> {
    let candidate = value
        .get("candidates")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .ok_or_else(|| "provider response has no candidates".to_string())?;
    let parts = candidate
        .get("content")
        .and_then(|content| content.get("parts"))
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    let (content, reasoning) = collect_parts(&parts);
    let usage = value.get("usageMetadata").unwrap_or(&Json::Null);
    let cached = usage.get("cachedContentTokenCount").and_then(Json::as_u64);
    Ok(ProviderAnswer {
        content,
        reasoning,
        tool_calls: Vec::new(),
        finish_reason: candidate
            .get("finishReason")
            .and_then(Json::as_str)
            .map(str::to_string),
        model: text_field(value, "modelVersion"),
        generation_id: value
            .get("responseId")
            .and_then(Json::as_str)
            .map(str::to_string),
        serving_endpoint: Some("gemini_native".to_string()),
        service_tier: None,
        input_tokens: usage
            .get("promptTokenCount")
            .and_then(Json::as_u64)
            .unwrap_or(0),
        output_tokens: usage
            .get("candidatesTokenCount")
            .and_then(Json::as_u64)
            .unwrap_or(0),
        cached_input_tokens: cached,
        cache_read_source: cached.map(|_| "usageMetadata.cachedContentTokenCount"),
        cache_write_tokens: None,
        cache_write_source: None,
        provider_cost_usd: None,
    })
}

fn collect_parts(parts: &[Json]) -> (String, String) {
    let mut content = String::new();
    let mut reasoning = String::new();
    for part in parts {
        let Some(text) = part.get("text").and_then(Json::as_str) else {
            continue;
        };
        if part.get("thought").and_then(Json::as_bool) == Some(true) {
            reasoning.push_str(text);
        } else {
            content.push_str(text);
        }
    }
    (content, reasoning)
}

fn text_field(value: &Json, key: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::types::ProviderKind;

    #[test]
    fn request_uses_native_contents_and_generation_config() {
        let mut request = RunRequest::new("hello");
        request.attachments = vec![ContentBlock::text("extra")];
        let assembly = PromptAssembly {
            prefix: "system".to_string(),
            volatile: "user".to_string(),
            stable_layers: Vec::new(),
        };
        let body = request_body("gemini-2.5-pro", &request, &assembly, 512);
        let text = body.to_string();
        assert!(text.contains("systemInstruction"));
        assert!(text.contains("maxOutputTokens"));
        assert!(text.contains("\"contents\""));
        assert!(!text.contains("\"messages\""));
    }

    #[test]
    fn parses_native_candidates_and_usage() {
        let provider = ProviderInfo {
            id: "google".to_string(),
            kind: ProviderKind::Other,
            display_name: "Google".to_string(),
            api_base: "https://generativelanguage.googleapis.com/v1beta".to_string(),
            ..Default::default()
        };
        let value = crate::json::parse(
            r#"{"responseId":"r1","modelVersion":"gemini-2.5-pro","candidates":[{"finishReason":"STOP","content":{"parts":[{"text":"PING"},{"text":"why","thought":true}]}}],"usageMetadata":{"promptTokenCount":7,"candidatesTokenCount":2,"cachedContentTokenCount":1}}"#,
        )
        .expect("json");
        let answer = parse_answer(&provider, &value).expect("answer");
        assert_eq!(answer.content, "PING");
        assert_eq!(answer.reasoning, "why");
        assert_eq!(answer.input_tokens, 7);
        assert_eq!(answer.output_tokens, 2);
        assert_eq!(answer.cached_input_tokens, Some(1));
        assert_eq!(answer.finish_reason.as_deref(), Some("STOP"));
    }
}
