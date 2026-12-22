#[allow(unused_imports)]
#[path = "context_management/harness.rs"]
mod harness;
#[path = "context_management/history.rs"]
mod history;
#[path = "prefix_stability_support/mod.rs"]
mod prefix_stability_support;
#[path = "provider_support/mod.rs"]
mod provider_support;
#[path = "support/mod.rs"]
mod support;

use hutch_daemon::json::Json;
use hutch_daemon::provider::ProviderKind;

use harness::{fixture, post_proxy, seed_run};
use history::message;
use prefix_stability_support::*;

const CONDENSE_SUMMARY: &str = "Goal: keep prefix stability\nProgress: checked\nRemaining work: none\nOpen approvals: none\nCritical files: daemon/src/provider/context/layer_one.rs\nFailing tests: none";

fn assert_route_stable_and_cached(kind: ProviderKind) {
    let fixture = route_fixture("prefix-route", kind);
    let requests = run_steps(&fixture, 6);
    assert_eq!(requests.len(), 6);
    for step in 1..requests.len() {
        assert_prefix_extends(step + 1, &requests[step - 1], &requests[step]);
    }
    let reads = cache_reads(&fixture, RUN_ID);
    assert_eq!(reads.len(), 6, "{reads:?}");
    assert_eq!(reads[0], 0);
    for (index, read) in reads.iter().enumerate().skip(1) {
        assert!(*read > 0, "step {} cached_read={read}", index + 1);
        assert!(*read >= reads[index - 1], "cached reads dropped: {reads:?}");
    }
    assert!(
        prefix_mutations(&fixture, RUN_ID).is_empty(),
        "stable prefix must not report a mutation: {:?}",
        prefix_mutations(&fixture, RUN_ID)
    );
    println!("route={kind:?} cached_reads={reads:?}");
}

#[test]
fn prefix_stability_and_cache_reads_hold_on_openai_and_openrouter_routes() {
    assert_route_stable_and_cached(ProviderKind::OpenAi);
    assert_route_stable_and_cached(ProviderKind::OpenRouter);
}

#[test]
fn condense_prefix_rewrite_is_recorded_with_re_read_cost() {
    let fixture = fixture("prefix-condense", 800, None, CONDENSE_SUMMARY);
    fixture.attribution.set(RUN_ID, "default");
    seed_run(&fixture.store, RUN_ID);
    let first = body_with_tools(messages_with_outputs(&[20, 20, 20, 20]), "shell");
    let second = body_with_tools(messages_with_outputs(&[20, 20, 20, 20, 5_000]), "shell");
    for (step, body) in [(1usize, &first), (2, &second)] {
        let (status, response) = post_proxy(&fixture, body);
        assert_eq!(status, 200, "step {step}: {response}");
    }
    let mutations = prefix_mutations(&fixture, RUN_ID);
    assert_eq!(mutations.len(), 1, "{mutations:?}");
    let mutation = &mutations[0];
    assert_eq!(
        mutation.get("event").and_then(Json::as_str),
        Some("prefix.mutation")
    );
    assert!(
        reasons(mutation)
            .iter()
            .any(|reason| reason == "context_condense"),
        "{mutation}"
    );
    assert!(
        mutation
            .get("first_changed_message")
            .and_then(Json::as_u64)
            .is_some()
    );
    assert!(
        mutation
            .get("re_read_tokens_estimate")
            .and_then(Json::as_u64)
            .is_some_and(|tokens| tokens > 0)
    );
    assert!(
        mutation
            .get("estimated_re_read_cost_usd")
            .and_then(Json::as_f64)
            .is_some_and(|cost| cost > 0.0)
    );
    assert!(
        fixture
            .store
            .records()
            .expect("records")
            .iter()
            .any(|record| {
                record.get("type").and_then(Json::as_str) == Some("context.condense")
            })
    );
    println!("condense_mutation={mutation}");
}

#[test]
fn tool_list_mutation_is_recorded_with_re_read_cost() {
    let fixture = fixture("prefix-tools", 100_000, None, "unused");
    fixture.attribution.set(RUN_ID, "default");
    seed_run(&fixture.store, RUN_ID);
    for (steps, tool) in [(1usize, "shell"), (2, "read")] {
        let (status, response) = post_proxy(&fixture, &growing_body(steps, tool, 100));
        assert_eq!(status, 200, "{response}");
    }
    let mutations = prefix_mutations(&fixture, RUN_ID);
    assert_eq!(mutations.len(), 1, "{mutations:?}");
    let mutation = &mutations[0];
    assert_eq!(
        reasons(mutation),
        vec!["tool_list_changed".to_string()],
        "{mutation}"
    );
    assert_eq!(mutation.get("first_changed_message"), Some(&Json::Null));
    assert!(
        mutation
            .get("re_read_tokens_estimate")
            .and_then(Json::as_u64)
            .is_some_and(|tokens| tokens > 0)
    );
    println!("tool_mutation={mutation}");
}

#[test]
fn rewritten_earlier_history_is_recorded_with_re_read_cost() {
    let fixture = fixture("prefix-history", 100_000, None, "unused");
    fixture.attribution.set(RUN_ID, "default");
    seed_run(&fixture.store, RUN_ID);
    let (status, response) = post_proxy(&fixture, &growing_body(1, "shell", 100));
    assert_eq!(status, 200, "{response}");
    let mut messages = growing_messages(2, 100);
    messages[1] = message("user", "TASK: rewritten earlier history.");
    let (status, response) = post_proxy(&fixture, &body_with_tools(messages, "shell"));
    assert_eq!(status, 200, "{response}");
    let mutations = prefix_mutations(&fixture, RUN_ID);
    assert_eq!(mutations.len(), 1, "{mutations:?}");
    let mutation = &mutations[0];
    assert_eq!(
        reasons(mutation),
        vec!["history_rewritten".to_string()],
        "{mutation}"
    );
    assert_eq!(
        mutation.get("first_changed_message").and_then(Json::as_u64),
        Some(1)
    );
    assert!(
        mutation
            .get("re_read_tokens_estimate")
            .and_then(Json::as_u64)
            .is_some_and(|tokens| tokens > 0)
    );
    println!("history_mutation={mutation}");
}
