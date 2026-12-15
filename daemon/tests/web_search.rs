#[path = "provider_support/mod.rs"]
mod support;

#[path = "web_search_support/mod.rs"]
mod ws;

use hutch_daemon::json::Json;

use ws::*;

fn assert_known_costs(detail: &hutch_daemon::store::RunDetail, store: &hutch_daemon::store::Store) {
    let costs: Vec<&Json> = detail
        .events
        .iter()
        .filter(|event| event.get("type").and_then(Json::as_str) == Some("budget.tick"))
        .filter_map(|event| event.get("payload").and_then(|value| value.get("cost")))
        .collect();
    let search_cost = costs
        .iter()
        .find(|cost| cost.get("model").and_then(Json::as_str) == Some("openrouter:web_search"))
        .expect("separate search cost");
    assert_eq!(
        search_cost.get("computed_usd").and_then(Json::as_f64),
        Some(0.007)
    );
    let model_cost = costs
        .iter()
        .find(|cost| cost.get("model").and_then(Json::as_str) == Some("vendor/cheap"))
        .expect("model cost");
    let model_usd = model_cost
        .get("computed_usd")
        .and_then(Json::as_f64)
        .expect("model usd");
    assert!((model_usd - 0.00003).abs() < 1e-9, "{model_usd}");
    let rollup = store
        .rollup_for_run("run-web-known")
        .expect("rollup")
        .expect("run rollup");
    let total = rollup.total.spent_usd().expect("priced total");
    assert!((total - 0.00703).abs() < 1e-9, "{total}");
}

fn assert_server_request(body: &Json) {
    let tool = body
        .get("tools")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .expect("server tool");
    assert_eq!(
        tool.get("type").and_then(Json::as_str),
        Some("openrouter:web_search")
    );
    assert_eq!(
        tool.get("parameters")
            .and_then(|value| value.get("engine"))
            .and_then(Json::as_str),
        Some("exa")
    );
    assert_eq!(
        body.get("provider")
            .and_then(|value| value.get("data_collection"))
            .and_then(Json::as_str),
        Some("deny")
    );
}

#[test]
fn web_search_is_off_by_default_and_needs_the_bot_tool() {
    let env = Env::new("s110-web-off", "{}", known_response());
    env.start_run("run-web-quiet", "alpha", "search");
    let search_input = input("latest news");
    let err = env
        .host
        .invoke("run-web-quiet", "quiet", &search_input)
        .expect_err("off by default");
    assert!(err.contains("off by default"), "{err}");
    assert!(env.requests.lock().expect("requests").is_empty());
    env.start_run("run-web-gamma", "gamma", "search");
    let denied = env
        .host
        .invoke("run-web-gamma", "searchy", &search_input)
        .expect("policy decision");
    assert!(!denied.executed);
    assert_eq!(denied.reason_code.as_str(), "denied_permission_tier");
    assert!(env.requests.lock().expect("requests").is_empty());
    let detail = env.detail("run-web-gamma");
    let decision = event(&detail, "policy.decision");
    assert_eq!(
        decision
            .get("payload")
            .and_then(|value| value.get("decision"))
            .and_then(|value| value.get("matched_rule"))
            .and_then(|value| value.get("id"))
            .and_then(Json::as_str),
        Some("bot-tools:gamma")
    );
}

#[test]
fn web_search_records_per_result_cost_separately_and_states_zdr_exclusion() {
    let env = Env::new("s110-web-known", "{}", known_response());
    env.start_run("run-web-known", "alpha", "what is the answer?");
    let result = env
        .host
        .invoke("run-web-known", "searchy", &input("latest answer"))
        .expect("web search");
    assert!(result.executed);
    assert!(
        result
            .output
            .as_deref()
            .unwrap_or("")
            .contains("The answer is 42.")
    );
    let body = env.requests.lock().expect("requests")[0].clone();
    assert_server_request(&body);
    let detail = env.detail("run-web-known");
    assert_proposal_card(&detail);
    assert_receipt_and_record(&env, &detail);
    assert_known_costs(&detail, &env.store);
}

#[test]
fn unknown_search_cost_parks_under_caps_and_stays_unknown_never_zero() {
    let env = Env::new(
        "s110-web-unknown",
        r#"{"per_run_usd":0.5}"#,
        unknown_response(),
    );
    env.start_run("run-web-unknown", "alpha", "search unknown cost");
    let approver = spawn_approver(std::sync::Arc::clone(&env.gate), "web_search");
    let result = env
        .host
        .invoke("run-web-unknown", "searchy", &input("unknown cost query"))
        .expect("approved web search");
    let approval = approver.join().expect("approver");
    assert!(result.executed);
    assert_eq!(result.approval_id.as_deref(), Some(approval.id.as_str()));
    let detail = env.detail("run-web-unknown");
    let requested = event(&detail, "approval.requested");
    assert_eq!(
        requested
            .get("payload")
            .and_then(|value| value.get("policy_reason"))
            .and_then(Json::as_str),
        Some("park_cost_unknown")
    );
    let search_cost = detail
        .events
        .iter()
        .filter(|event| event.get("type").and_then(Json::as_str) == Some("budget.tick"))
        .filter_map(|event| event.get("payload").and_then(|value| value.get("cost")))
        .find(|cost| cost.get("model").and_then(Json::as_str) == Some("openrouter:web_search"))
        .expect("search cost tick");
    assert_eq!(
        search_cost.get("pricing_available").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(search_cost.get("computed_usd"), Some(&Json::Null));
    let record = env
        .store
        .records()
        .expect("records")
        .into_iter()
        .find(|record| {
            record.get("run_id").and_then(Json::as_str) == Some("run-web-unknown")
                && record.get("source").and_then(Json::as_str) == Some("hutch:web_search")
        })
        .expect("search record");
    let raw = record.get("raw").expect("raw");
    assert_eq!(
        raw.get("pricing_available").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(raw.get("per_result_cost_usd"), Some(&Json::Null));
    let rollup = env
        .store
        .rollup_for_run("run-web-unknown")
        .expect("rollup")
        .expect("run rollup");
    assert_eq!(rollup.total.spent_usd(), None);
}
