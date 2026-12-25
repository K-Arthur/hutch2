use super::*;
use crate::json::parse;
use crate::provider::capability::hosted_responses_capability;
use crate::provider::types::ProviderKind;

fn api() -> ResponsesApi {
    hosted_responses_capability(ProviderKind::OpenAi, true, true, "2026-12-23T00:00:00Z")
        .expect("api")
}

fn prepared(chain: &ChainStore, body: &Json, run: &str, allow_store: bool) -> Prepared {
    build(
        body,
        "gpt-5.1",
        chain,
        run,
        &api(),
        allow_store,
        true,
        256,
        None,
    )
    .expect("prepared")
}

fn chat_body(extra_tail: &str) -> Json {
    parse(&format!(
        r#"{{"model":"gpt-5.1:persistent","stream":true,"messages":[{{"role":"system","content":"Be careful."}},{{"role":"user","content":"Find the bug."}}],"tools":[{{"type":"function","function":{{"name":"shell","description":"run","parameters":{{"type":"object"}}}}}}],"tool_choice":"auto"{extra_tail}}}"#
    ))
    .expect("json")
}

#[test]
fn maps_chat_completions_to_responses_and_never_sends_a_variant_suffix() {
    let chain = ChainStore::new();
    let prepared = build(
        &chat_body(""),
        "gpt-5.1",
        &chain,
        "run-1",
        &api(),
        true,
        true,
        256,
        Some("medium"),
    )
    .expect("prepared");
    let body = &prepared.body;
    assert_eq!(body.get("model").and_then(Json::as_str), Some("gpt-5.1"));
    assert_eq!(
        body.get("instructions").and_then(Json::as_str),
        Some("Be careful.")
    );
    assert_eq!(body.get("store").and_then(Json::as_bool), Some(true));
    assert!(body.get("previous_response_id").is_none());
    let tools = body.get("tools").and_then(Json::as_array).expect("tools");
    assert_eq!(
        tools[0].get("type").and_then(Json::as_str),
        Some("function")
    );
    assert_eq!(tools[0].get("name").and_then(Json::as_str), Some("shell"));
    assert_eq!(body.get("tool_choice").and_then(Json::as_str), Some("auto"));
    assert_eq!(
        body.get("max_output_tokens").and_then(Json::as_u64),
        Some(256)
    );
    let input = body.get("input").and_then(Json::as_array).expect("input");
    assert_eq!(input.len(), 1);
    assert_eq!(
        input[0]
            .get("content")
            .and_then(Json::as_array)
            .and_then(|items| items.first())
            .and_then(|item| item.get("text"))
            .and_then(Json::as_str),
        Some("Find the bug.")
    );
}

#[test]
fn preserves_tool_result_images_as_input_image_items() {
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    png.extend_from_slice(&13u32.to_be_bytes());
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&1u32.to_be_bytes());
    png.extend_from_slice(&1u32.to_be_bytes());
    png.extend_from_slice(&[8, 2, 0, 0, 0, 0, 0, 0, 0]);
    let encoded = crate::provider::image::encode_base64(&png);
    let body = parse(&format!(
        r#"{{"messages":[{{"role":"system","content":"Be careful."}},{{"role":"tool","tool_call_id":"call-img","content":[{{"type":"text","text":"contact sheet"}},{{"type":"image_url","image_url":{{"url":"data:image/png;base64,{encoded}"}}}}]}}]}}"#
    ))
    .expect("json");
    let chain = ChainStore::new();
    let prepared = build(
        &body,
        "gpt-5.1",
        &chain,
        "run-img",
        &api(),
        true,
        true,
        256,
        None,
    )
    .expect("prepared");
    let input = prepared
        .body
        .get("input")
        .and_then(Json::as_array)
        .expect("input");
    let output = input[0]
        .get("output")
        .and_then(Json::as_array)
        .expect("image output array");
    assert!(
        output
            .iter()
            .any(|item| item.get("type").and_then(Json::as_str) == Some("input_image")),
        "{output:?}"
    );
}

#[test]
fn chained_calls_send_only_new_items_and_store_false_is_stateless() {
    let chain = ChainStore::new();
    let first = prepared(&chain, &chat_body(""), "run-1", true);
    chain.complete("run-1", "gpt-5.1", &first.messages, Some("resp-1"), true);
    let follow_up = parse(
        r#"{"messages":[{"role":"system","content":"Be careful."},{"role":"user","content":"Find the bug."},{"role":"assistant","content":""},{"role":"tool","tool_call_id":"call-1","content":"fixed"}]}"#,
    )
    .expect("json");
    let second = prepared(&chain, &follow_up, "run-1", true);
    assert_eq!(
        second
            .body
            .get("previous_response_id")
            .and_then(Json::as_str),
        Some("resp-1")
    );
    let input = second
        .body
        .get("input")
        .and_then(Json::as_array)
        .expect("input");
    assert_eq!(input.len(), 1);
    assert_eq!(
        input[0].get("type").and_then(Json::as_str),
        Some("function_call_output")
    );
    let stateless = prepared(&chain, &chat_body(""), "run-2", false);
    assert_eq!(
        stateless.body.get("store").and_then(Json::as_bool),
        Some(false)
    );
    assert!(stateless.body.get("previous_response_id").is_none());
}
