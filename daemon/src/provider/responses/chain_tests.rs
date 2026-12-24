use super::*;
use crate::json::parse;
use crate::provider::capability::hosted_responses_capability;
use crate::provider::types::ProviderKind;

fn api() -> ResponsesApi {
    hosted_responses_capability(ProviderKind::OpenAi, true, true, "2026-12-23T00:00:00Z")
        .expect("api")
}

fn message(role: &str, content: &str) -> Json {
    parse(&format!(r#"{{"role":"{role}","content":"{content}"}}"#)).expect("json")
}

#[test]
fn chains_when_the_prefix_is_unchanged_and_rebuilds_after_a_condense() {
    let store = ChainStore::new();
    let first = vec![message("system", "rules"), message("user", "hello")];
    let choice = store.choose("run-1", "gpt-5.1", &first, &api(), true);
    assert!(choice.store);
    assert!(choice.previous_response_id.is_none());
    store.complete("run-1", "gpt-5.1", &first, Some("resp-1"), true);
    let second = vec![
        message("system", "rules"),
        message("user", "hello"),
        message("assistant", "calling tool"),
        message("tool", "result"),
    ];
    let choice = store.choose("run-1", "gpt-5.1", &second, &api(), true);
    assert_eq!(choice.previous_response_id.as_deref(), Some("resp-1"));
    assert_eq!(choice.prefix_len, Some(2));
    assert!(choice.store);
    let condensed = vec![message("system", "condensed"), message("user", "hello")];
    let choice = store.choose("run-1", "gpt-5.1", &condensed, &api(), true);
    assert!(choice.previous_response_id.is_none());
    assert!(choice.store);
}

#[test]
fn store_false_never_chains() {
    let store = ChainStore::new();
    let messages = vec![message("user", "hello")];
    let choice = store.choose("run-1", "gpt-5.1", &messages, &api(), false);
    assert!(!choice.store);
    assert!(choice.previous_response_id.is_none());
}
