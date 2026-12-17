use hutch_daemon::json::Json;
use hutch_daemon::store::payload;
use hutch_daemon::store::{
    CostInput, EventType, Reconciliation, RecordDraft, Source, Store, UnitPrices,
};
use hutch_daemon::supervisor::paths;

use crate::harness::{
    Harness, call, create_run, decide, execute, get, wait_for_approval, wait_for_state,
};

fn append_day_spend(harness: &Harness, run_id: &str) {
    let store = Store::open(paths::transcript_path(harness.app_data())).expect("store");
    let cost = CostInput {
        cost_id: "cost-reload-seed".to_string(),
        generation_id: None,
        serving_endpoint: Some("endpoint".to_string()),
        model: "model".to_string(),
        provider: "provider".to_string(),
        input_tokens: 100,
        output_tokens: 0,
        cached_input_tokens: 0,
        cache_write_input_tokens: 0,
        cache_write_rate_per_token: None,
        total_tokens: 100,
        unit_prices: Some(UnitPrices {
            prompt: 0.00002,
            completion: 0.0,
            cache_read: 0.0,
        }),
        provider_cost_usd: None,
        reconciliation: Reconciliation::Unavailable,
    };
    let (payload, _) = payload::budget_tick(&cost, Some(0.002), Some(0.002));
    store
        .append(RecordDraft::new(
            EventType::BudgetTick,
            run_id,
            hutch_daemon::time::now_rfc3339(),
            Source::hutch("test"),
            payload,
        ))
        .expect("append spend tick");
}

fn of_type<'a>(records: &'a [Json], kind: &str) -> Vec<&'a Json> {
    records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some(kind))
        .collect()
}

fn payload(record: &Json) -> &Json {
    record.get("payload").expect("payload")
}

fn decision_reason<'a>(records: &'a [Json], run_id: &str) -> Vec<&'a str> {
    records
        .iter()
        .filter(|record| {
            record.get("type").and_then(Json::as_str) == Some("policy.decision")
                && record.get("run_id").and_then(Json::as_str) == Some(run_id)
        })
        .filter_map(|record| {
            payload(record)
                .get("decision")
                .and_then(|decision| decision.get("reason_code"))
                .and_then(Json::as_str)
        })
        .collect()
}

#[test]
fn running_daemon_reloads_caps_without_restart_and_keeps_the_pending_decision() {
    let (raw, summary) = execute("shell", "rm -f disposable.txt");
    let harness = Harness::new("s1-6-reload", "shell", &raw, &summary, 60);
    let run_one = create_run(harness.port, "delete it", "idem-reload-run-1");
    wait_for_state(harness.port, &run_one, "waiting_approval");
    let approval = wait_for_approval(harness.port);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    append_day_spend(&harness, &run_one);
    put_day_cap(&harness);
    decide_pending_once(&harness, &run_one, &approval_id);
    assert_reloaded_run_denied(&harness, &approval_id);
    assert_run_detail_cap(&harness, &run_one);
}

fn assert_run_detail_cap(harness: &Harness, run_id: &str) {
    let before = get(harness.port, &format!("/v1/runs/{run_id}/detail"));
    assert_eq!(before.get("run_cap_usd"), Some(&Json::Null));
    let (status, caps) = call(
        harness.port,
        "PUT",
        "/v1/policy/caps",
        Some("idem-reload-caps-2"),
        r#"{"per_run_usd":0.0025,"per_day_usd":0.001,"per_action_class_usd":{}}"#,
    );
    assert_eq!(status, 200, "{caps}");
    let after = get(harness.port, &format!("/v1/runs/{run_id}/detail"));
    assert_eq!(
        after.get("run_cap_usd").and_then(Json::as_f64),
        Some(0.0025)
    );
}

fn put_day_cap(harness: &Harness) {
    let (status, caps) = call(
        harness.port,
        "PUT",
        "/v1/policy/caps",
        Some("idem-reload-caps-1"),
        r#"{"per_run_usd":null,"per_day_usd":0.001,"per_action_class_usd":{}}"#,
    );
    assert_eq!(status, 200, "{caps}");
    let body: Json = hutch_daemon::json::parse(&caps).expect("caps json");
    assert_eq!(
        body.get("caps")
            .and_then(|caps| caps.get("per_day_usd"))
            .and_then(Json::as_f64),
        Some(0.001)
    );
}

fn decide_pending_once(harness: &Harness, run_one: &str, approval_id: &str) {
    let (status, decided) = decide(
        harness.port,
        approval_id,
        "idem-reload-decide-1",
        "approve_once",
        None,
    );
    assert_eq!(status, 200, "{decided}");
    assert_eq!(
        decided.get("state").and_then(Json::as_str),
        Some("approved")
    );
    let (status, second) = decide(
        harness.port,
        approval_id,
        "idem-reload-decide-2",
        "approve_once",
        None,
    );
    assert_eq!(status, 409, "{second}");
    wait_for_state(harness.port, run_one, "completed");
}

fn assert_reloaded_run_denied(harness: &Harness, approval_id: &str) {
    let run_two = create_run(harness.port, "delete it again", "idem-reload-run-2");
    wait_for_state(harness.port, &run_two, "completed");
    let records = harness.open_store().records().expect("records");
    assert_eq!(
        decision_reason(&records, &run_two),
        vec!["denied_cap_exceeded"]
    );
    let decided_records = of_type(&records, "approval.decided");
    assert_eq!(
        decided_records
            .iter()
            .filter(|record| {
                payload(record).get("approval_id").and_then(Json::as_str) == Some(approval_id)
            })
            .count(),
        1
    );
    let deny = records
        .iter()
        .find(|record| {
            record.get("type").and_then(Json::as_str) == Some("policy.decision")
                && record.get("run_id").and_then(Json::as_str) == Some(run_two.as_str())
        })
        .and_then(|record| payload(record).get("decision"))
        .and_then(|decision| decision.get("matched_rule"))
        .and_then(|rule| rule.get("id"))
        .and_then(Json::as_str);
    assert_eq!(deny, Some("per_day_usd"));
}
