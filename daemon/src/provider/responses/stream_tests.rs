use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use super::*;
use crate::provider::types::{AuthMethod, ProviderAuth, ProviderInfo, ProviderKind};

fn provider() -> ProviderInfo {
    ProviderInfo {
        id: "openai".to_string(),
        kind: ProviderKind::OpenAi,
        display_name: "OpenAI".to_string(),
        api_base: "https://api.openai.com/v1".to_string(),
        auth: ProviderAuth {
            method: AuthMethod::ApiKey,
            credential_ref: "env:KEY".to_string(),
        },
        ..Default::default()
    }
}

fn feed(parser: &mut ResponsesStream<'_>, events: &[&str]) {
    parser.on_event(Some(200), &[]);
    for event in events {
        parser.on_event(None, event.as_bytes());
    }
}

fn event(kind: &str, json: &str) -> String {
    format!("data: {{\"type\":\"{kind}\",{json}}}\n\n")
}

fn completed_sse() -> Vec<String> {
    vec![
        event("response.output_text.delta", r#""delta":"Hello ""#),
        event("response.output_text.delta", r#""delta":"world""#),
        event(
            "response.completed",
            r#""response":{"id":"resp-1","model":"gpt-5.1","status":"completed","output":[{"type":"message","content":[{"type":"output_text","text":"Hello world"}]}],"usage":{"input_tokens":10,"output_tokens":2,"input_tokens_details":{"cached_tokens":4}}}"#,
        ),
    ]
}

#[test]
fn translates_content_deltas_usage_and_completion() {
    let emitted = Cell::new(false);
    let seen = RefCell::new(String::new());
    let provider = provider();
    let outcome = {
        let mut emit = |bytes: &[u8]| {
            seen.borrow_mut().push_str(&String::from_utf8_lossy(bytes));
            Ok(())
        };
        let mut parser = ResponsesStream::new(&provider, &mut emit, &emitted, None);
        let events: Vec<String> = completed_sse();
        let refs: Vec<&str> = events.iter().map(String::as_str).collect();
        feed(&mut parser, &refs);
        parser.finish()
    };
    let completed = outcome.expect("completed");
    assert_eq!(completed.answer.content, "Hello world");
    assert_eq!(completed.answer.input_tokens, 10);
    assert_eq!(completed.answer.output_tokens, 2);
    assert_eq!(completed.answer.cached_input_tokens, Some(4));
    assert_eq!(completed.answer.generation_id.as_deref(), Some("resp-1"));
    let text = seen.borrow();
    assert!(text.contains("\"content\":\"Hello \""), "{text}");
    assert!(text.contains("\"prompt_tokens_details\""), "{text}");
    assert!(text.contains("data: [DONE]"), "{text}");
}

#[test]
fn fails_on_failed_incomplete_error_and_truncated_streams() {
    for (kind, payload) in [
        (
            "response.failed",
            r#""response":{"error":{"message":"boom"}}"#,
        ),
        (
            "response.incomplete",
            r#""response":{"incomplete_details":{"reason":"max_output_tokens"}}"#,
        ),
        ("error", r#""error":{"message":"bad request"}"#),
    ] {
        let emitted = Cell::new(false);
        let provider = provider();
        let mut emit = |_bytes: &[u8]| Ok(());
        let mut parser = ResponsesStream::new(&provider, &mut emit, &emitted, None);
        let line = event(kind, payload);
        parser.on_event(Some(200), &[]);
        parser.on_event(None, line.as_bytes());
        assert!(parser.finish().is_err(), "{kind}");
    }
    let emitted = Cell::new(false);
    let provider = provider();
    let mut emit = |_bytes: &[u8]| Ok(());
    let mut parser = ResponsesStream::new(&provider, &mut emit, &emitted, None);
    let line = event("response.output_text.delta", r#""delta":"partial""#);
    parser.on_event(Some(200), &[]);
    parser.on_event(None, line.as_bytes());
    assert!(parser.finish().is_err());
}

#[test]
fn buffers_tool_calls_until_completion() {
    let emitted = Cell::new(false);
    let seen = RefCell::new(String::new());
    let provider = provider();
    let outcome = {
        let mut emit = |bytes: &[u8]| {
            seen.borrow_mut().push_str(&String::from_utf8_lossy(bytes));
            Ok(())
        };
        let mut parser = ResponsesStream::new(&provider, &mut emit, &emitted, None);
        parser.on_event(Some(200), &[]);
        let args = event(
            "response.function_call_arguments.delta",
            r#""delta":"{\"cmd\":\"ls\"}""#,
        );
        parser.on_event(None, args.as_bytes());
        assert!(!seen.borrow().contains("tool_calls"));
        let done = event(
            "response.completed",
            r#""response":{"id":"resp-2","model":"gpt-5.1","status":"completed","output":[{"type":"function_call","call_id":"call-1","name":"shell","arguments":"{\"cmd\":\"ls\"}"}],"usage":{"input_tokens":5,"output_tokens":3}}"#,
        );
        parser.on_event(None, done.as_bytes());
        parser.finish()
    };
    let completed = outcome.expect("completed");
    assert_eq!(completed.answer.tool_calls.len(), 1);
    assert_eq!(completed.answer.tool_calls[0].id, "call-1");
    assert_eq!(completed.answer.tool_calls[0].name, "shell");
    let text = seen.borrow();
    assert!(text.contains("\"tool_calls\""), "{text}");
    assert!(text.contains("\"finish_reason\":\"tool_calls\""), "{text}");
}

#[test]
fn cancel_flag_stops_forwarding_and_never_completes() {
    let emitted = Cell::new(false);
    let cancel = Arc::new(AtomicBool::new(true));
    let provider = provider();
    let mut emit = |_bytes: &[u8]| Ok(());
    let mut parser = ResponsesStream::new(&provider, &mut emit, &emitted, Some(cancel));
    parser.on_event(Some(200), &[]);
    let events: Vec<String> = completed_sse();
    let refs: Vec<&str> = events.iter().map(String::as_str).collect();
    for event in refs {
        parser.on_event(None, event.as_bytes());
    }
    assert!(parser.finish().is_err());
    assert!(!emitted.get());
}
