use super::*;
use crate::provider::deepseek::validate_tool_calls;
use crate::provider::types::{AuthMethod, ProviderAuth};

fn provider() -> ProviderInfo {
    ProviderInfo {
        id: "openrouter".to_string(),
        kind: ProviderKind::OpenRouter,
        display_name: "OpenRouter".to_string(),
        api_base: "https://example.test/v1".to_string(),
        auth: ProviderAuth {
            method: AuthMethod::ApiKey,
            credential_ref: "env:TEST".to_string(),
        },
        ..Default::default()
    }
}

fn tool_chunk(delta_calls: Vec<Json>) -> String {
    let delta = Json::object(vec![("tool_calls", Json::Array(delta_calls))]);
    let chunk = Json::object(vec![
        ("id", Json::string("gen-1")),
        ("model", Json::string("deepseek/x")),
        (
            "choices",
            Json::Array(vec![Json::object(vec![
                ("index", Json::from(0u64)),
                ("delta", delta),
            ])]),
        ),
    ]);
    format!("data: {chunk}\n\n")
}

#[test]
fn fragments_concatenate_by_index_and_empty_name_keeps_accumulated_name() {
    let mut body = String::new();
    body.push_str(&tool_chunk(vec![Json::object(vec![
        ("index", Json::from(0u64)),
        ("id", Json::string("call-1")),
        (
            "function",
            Json::object(vec![
                ("name", Json::string("sh")),
                ("arguments", Json::string("{\"command\":")),
            ]),
        ),
    ])]));
    body.push_str(&tool_chunk(vec![Json::object(vec![
        ("index", Json::from(0u64)),
        ("id", Json::string("")),
        (
            "function",
            Json::object(vec![
                ("name", Json::string("ell")),
                ("arguments", Json::string("\"ls\"}")),
            ]),
        ),
    ])]));
    body.push_str(&tool_chunk(vec![Json::object(vec![
        ("index", Json::from(0u64)),
        (
            "function",
            Json::object(vec![
                ("name", Json::string("")),
                ("arguments", Json::string("")),
            ]),
        ),
    ])]));
    body.push_str(&tool_chunk(vec![Json::object(vec![
        ("index", Json::from(1u64)),
        ("id", Json::string("call-2")),
        (
            "function",
            Json::object(vec![
                ("name", Json::string("read")),
                ("arguments", Json::string("{\"path\":\"a\"}")),
            ]),
        ),
    ])]));
    body.push_str("data: [DONE]\n\n");
    let parsed = parse_sse_answer(&provider(), &body).expect("parsed");
    assert_eq!(parsed.answer.tool_calls.len(), 2);
    assert_eq!(parsed.answer.tool_calls[0].id, "call-1");
    assert_eq!(parsed.answer.tool_calls[0].name, "shell");
    assert_eq!(
        parsed.answer.tool_calls[0].arguments,
        "{\"command\":\"ls\"}"
    );
    assert_eq!(parsed.answer.tool_calls[1].id, "call-2");
    assert_eq!(parsed.answer.tool_calls[1].name, "read");
    assert!(validate_tool_calls(&parsed.answer.tool_calls));
}
