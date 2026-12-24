#[path = "support/mod.rs"]
mod support;

#[allow(dead_code)]
#[path = "approvals/harness.rs"]
mod harness;

#[path = "provider_support/mod.rs"]
mod provider_support;

use std::collections::BTreeMap;
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::policy::{PolicyGate, RuleSpec};
use hutch_daemon::provider::{Fallback, ModelMetadata, Router, Tier};
use hutch_daemon::store::{RunDetail, Store};
use hutch_daemon::supervisor::paths;
use hutch_daemon::time::{add_seconds, now_rfc3339};

use harness::{
    Harness, call, create_run, decide, edit_rule, future, revoke_rule, rules, wait_for_approval,
    wait_for_state,
};
use provider_support::*;
use support::{TestDir, write_policy};

fn shell() -> (Json, &'static str) {
    let raw = Json::object(vec![
        ("tool", Json::string("shell")),
        ("command", Json::string("echo hi")),
    ]);
    (raw, "command: echo hi")
}

fn payload(record: &Json) -> &Json {
    record.get("payload").expect("payload")
}

fn text<'a>(value: &'a Json, key: &str) -> &'a str {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn unsigned(value: &Json, key: &str) -> u64 {
    value
        .get(key)
        .and_then(Json::as_u64)
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn nested<'a>(value: &'a Json, path: &[&str]) -> &'a Json {
    let mut current = value;
    for key in path {
        current = current.get(key).unwrap_or_else(|| panic!("missing {key}"));
    }
    current
}

fn rule_body(class: &str, kind: &str, value: &str, max_uses: u32) -> String {
    format!(
        r#"{{"action_class":"{class}","scope_kind":"{kind}","scope_value":"{value}","expires_at":"{}","max_uses":{max_uses}}}"#,
        future(3_600)
    )
}

fn cached_model(id: &str) -> ModelMetadata {
    let mut value = model(
        id,
        Tier::Cheap,
        100_000,
        0.00000002,
        0.0000005,
        &[],
        &["none"],
    );
    value.caching.supported = true;
    value.caching.modes = vec!["implicit".to_string()];
    value
}

fn rule_events_of<'a>(events: &'a [Json], kind: &str) -> Vec<&'a Json> {
    events
        .iter()
        .filter(|record| {
            text(record, "type") == "standing_rule"
                && payload(record).get("event").and_then(Json::as_str) == Some(kind)
        })
        .collect()
}

fn assert_legacy_rules_not_migrated() {
    let dir = TestDir::new("v12-legacy-rules");
    write_policy(&dir.app_data(), &dir.path().join("workspace"), 60u32);
    let store = Arc::new(Store::open(paths::transcript_path(&dir.app_data())).expect("store"));
    let legacy_path = dir.app_data().join("policy/standing_rules.jsonl");
    let legacy = r#"{"event":"created","rule_id":"rule-legacy-1","spec":{"action_class":"execute","scope_kind":"action_class","scope_value":"execute","expires_at":"2099-01-01T00:00:00Z","max_uses":1,"send_exception":null},"created_by":"client","recorded_at":"2026-12-13T00:00:00Z"}"#;
    std::fs::write(&legacy_path, format!("{legacy}\n")).expect("legacy rules file");
    let legacy_before = std::fs::read(&legacy_path).expect("legacy bytes");
    let gate = PolicyGate::open(&dir.app_data(), Arc::clone(&store)).expect("gate");
    assert!(gate.list_rules().is_empty(), "legacy rules were migrated");
    let spec = RuleSpec {
        action_class: "execute".to_string(),
        scope_kind: "action_class".to_string(),
        scope_value: "execute".to_string(),
        expires_at: add_seconds(&now_rfc3339(), 3_600).expect("expiry"),
        max_uses: 2,
        send_exception: None,
    };
    let created = gate.create_rule(&spec, "client").expect("create rule");
    assert_eq!(std::fs::read(&legacy_path).expect("bytes"), legacy_before);
    let records = store.records().expect("records");
    let stored = rule_events_of(&records, "created");
    assert_eq!(stored.len(), 1);
    assert_eq!(
        text(stored[0], "schema_version"),
        hutch_daemon::store::SCHEMA_VERSION
    );
    assert!(stored[0].get("run_id").is_none() && stored[0].get("run_seq").is_none());
    assert_eq!(text(payload(stored[0]), "rule_id"), created.id);
    assert_eq!(text(payload(stored[0]), "actor"), "client");
}

fn drive_rule_lifecycle(harness: &Harness) -> (String, String) {
    let run_one = create_run(harness.port, "echo hi", "idem-v12-rules-run-1");
    wait_for_state(harness.port, &run_one, "waiting_approval");
    let approval = wait_for_approval(harness.port);
    let approval_id = text(&approval, "id");
    let body = rule_body("", "action_class", "execute", 5);
    let (status, decided) = decide(
        harness.port,
        approval_id,
        "idem-v12-rules-decide-1",
        "approve_class",
        Some(&body),
    );
    assert_eq!(status, 200, "{decided}");
    wait_for_state(harness.port, &run_one, "completed");
    let rule_id = text(&rules(harness.port)[0], "id").to_string();
    let (status, edited) = edit_rule(
        harness.port,
        &rule_id,
        "idem-v12-rules-edit-1",
        r#"{"max_uses":4}"#,
    );
    assert_eq!(status, 200, "{edited}");
    let run_two = create_run(harness.port, "echo hi again", "idem-v12-rules-run-2");
    wait_for_state(harness.port, &run_two, "completed");
    let (status, revoked) = revoke_rule(harness.port, &rule_id, "idem-v12-rules-revoke-1");
    assert_eq!(status, 200, "{revoked}");
    let (status, refused) = call(
        harness.port,
        "POST",
        "/v1/standing-rules",
        Some("idem-v12-rules-refused-1"),
        &rule_body("sign", "action_class", "sign", 1),
    );
    assert_eq!(status, 409, "{refused}");
    (run_one, run_two)
}

fn assert_created_and_edited_events(events: &[Json], run_one: &str) {
    for record in events {
        assert_eq!(
            text(record, "schema_version"),
            hutch_daemon::store::SCHEMA_VERSION
        );
    }
    let created = rule_events_of(events, "created");
    assert_eq!(created.len(), 1);
    assert_eq!(text(created[0], "run_id"), run_one);
    let event = payload(created[0]);
    assert_eq!(text(event, "action_class"), "execute");
    assert_eq!(
        nested(event, &["scope", "kind"]).as_str(),
        Some("action_class")
    );
    assert_eq!(unsigned(event, "uses_delta"), 0);
    let edited = rule_events_of(events, "edited");
    assert_eq!(edited.len(), 1);
    assert!(edited[0].get("run_id").is_none());
    let event = payload(edited[0]);
    assert_eq!(text(event, "actor"), "client");
    assert_eq!(unsigned(nested(event, &["patch"]), "max_uses"), 4);
    assert_eq!(unsigned(event, "uses_delta"), 0);
}

fn assert_used_revoked_refused_events(events: &[Json], run_two: &str) {
    let used = rule_events_of(events, "used");
    assert_eq!(used.len(), 1);
    assert_eq!(text(used[0], "run_id"), run_two);
    assert!(used[0].get("run_seq").and_then(Json::as_u32).is_some());
    let event = payload(used[0]);
    assert_eq!(unsigned(event, "uses_delta"), 1);
    assert!(!text(event, "decision_id").is_empty());
    let revoked = rule_events_of(events, "revoked");
    assert_eq!(revoked.len(), 1);
    assert!(revoked[0].get("run_id").is_none());
    assert_eq!(text(payload(revoked[0]), "actor"), "client");
    assert_eq!(unsigned(payload(revoked[0]), "uses_delta"), 0);
    let refused = rule_events_of(events, "refused");
    assert_eq!(refused.len(), 1);
    let event = payload(refused[0]);
    assert!(matches!(event.get("rule_id"), Some(Json::Null)));
    assert_eq!(text(event, "reason_code"), "denied_barred_class");
    assert!(!text(event, "message").is_empty());
    assert_eq!(unsigned(event, "uses_delta"), 0);
}

fn assert_rule_replay(harness: &Harness) {
    let reopened = Arc::new(harness.open_store());
    let gate = PolicyGate::open(harness.app_data(), reopened).expect("reopen gate");
    let replayed = gate.list_rules();
    assert_eq!(replayed.len(), 1);
    assert_eq!(replayed[0].uses_used, 1);
    let view = replayed[0].to_json(&now_rfc3339());
    assert_eq!(view.get("state").and_then(Json::as_str), Some("revoked"));
}

#[test]
fn standing_rule_lifecycle_writes_events_and_leaves_the_rules_file_as_history() {
    assert_legacy_rules_not_migrated();
    let (raw, summary) = shell();
    let harness = Harness::new("v12-rules-events", "shell", &raw, summary, 60);
    let (run_one, run_two) = drive_rule_lifecycle(&harness);
    let events = harness.rule_events();
    assert_created_and_edited_events(&events, &run_one);
    assert_used_revoked_refused_events(&events, &run_two);
    assert_rule_replay(&harness);
}

fn router_record_env(name: &str) -> (TestDir, MockServer, Router, Arc<Store>) {
    let dir = TestDir::new(name);
    let server = MockServer::start(Arc::new(|req| {
        if req.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body(
                "Relace",
                0.00000002,
                0.0000005,
                0.000000015,
            ));
        }
        let body = req.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("");
        if model == "vendor/primary" {
            return MockResponse::status(429, error_body("rate limited"));
        }
        MockResponse::json(chat_body(
            "gen-fb",
            model,
            Some("Relace"),
            "FALLBACK",
            100,
            5,
            40,
            None,
        ))
    }));
    let mut provider = openrouter_record(
        server.url(),
        vec![
            cached_model("vendor/primary"),
            cached_model("vendor/fallback"),
        ],
    );
    provider.fallbacks = vec![Fallback {
        bot_id: "default".to_string(),
        models: vec!["vendor/primary".to_string(), "vendor/fallback".to_string()],
        triggers: vec!["rate_limit".to_string()],
        visible_in_transcript: true,
    }];
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["openrouter"], default_rules(), BTreeMap::new()),
    );
    let store = open_store(&dir.app_data());
    let router = make_router(
        &dir.app_data(),
        Arc::clone(&store),
        openrouter_credentials(),
    );
    (dir, server, router, store)
}

fn event_of_type<'a>(detail: &'a RunDetail, kind: &str) -> &'a Json {
    detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some(kind))
        .unwrap_or_else(|| panic!("missing {kind}"))
}

fn assert_typed_records(detail: &RunDetail) {
    for kind in [
        "routing.decision",
        "routing.fallback",
        "routing.fallback_served",
        "cache.measurement",
    ] {
        let record = event_of_type(detail, kind);
        assert_eq!(
            text(record, "schema_version"),
            hutch_daemon::store::SCHEMA_VERSION
        );
        assert_eq!(text(nested(record, &["source"]), "ref"), "hutch:router");
        assert!(
            payload(record).get("event").is_none(),
            "{kind} kept event key"
        );
    }
    assert!(
        detail
            .unmapped
            .iter()
            .all(|record| record.get("source").and_then(Json::as_str) != Some("hutch:router"))
    );
    let decision = payload(event_of_type(detail, "routing.decision"));
    assert!(decision.get("assembly").and_then(Json::as_object).is_some());
    assert!(
        nested(decision, &["assembly", "stable_layers"])
            .as_array()
            .is_some()
    );
    assert!(
        nested(decision, &["assembly", "volatile_context_layers"])
            .as_i64()
            .is_some()
    );
}

fn assert_fallback_payloads(detail: &RunDetail) {
    let fallback = payload(event_of_type(detail, "routing.fallback"));
    assert_eq!(text(fallback, "trigger"), "rate_limit");
    assert_eq!(unsigned(fallback, "fallback_index"), 1);
    assert_eq!(text(fallback, "first_choice"), "vendor/primary");
    assert_eq!(text(fallback, "from_model"), "vendor/primary");
    assert_eq!(text(fallback, "to_model"), "vendor/fallback");
    let served = payload(event_of_type(detail, "routing.fallback_served"));
    assert_eq!(text(served, "served_model"), "vendor/fallback");
    assert_eq!(text(served, "serving_endpoint"), "Relace");
    assert_eq!(text(served, "generation_id"), "gen-fb");
}

fn assert_cache_and_cost_payloads(detail: &RunDetail) {
    let cache = payload(event_of_type(detail, "cache.measurement"));
    assert_eq!(text(cache, "mechanism"), "pass_through");
    assert_eq!(text(cache, "cache_read_state"), "measured");
    assert_eq!(unsigned(cache, "cache_read_tokens"), 40);
    assert_eq!(text(cache, "prefix_sha256").len(), 64);
    assert!(
        cache
            .get("cache_rate_per_token")
            .and_then(Json::as_f64)
            .is_some()
    );
    let tick = payload(event_of_type(detail, "budget.tick"));
    let cost = nested(tick, &["cost"]);
    assert_eq!(unsigned(cost, "cached_input_tokens"), 40);
    assert_eq!(unsigned(cost, "input_tokens"), 100);
    let prices = nested(cost, &["unit_prices"]);
    for key in ["prompt", "completion", "cache_read"] {
        assert!(prices.get(key).and_then(Json::as_f64).is_some(), "{key}");
    }
    assert_eq!(
        cost.get("pricing_available").and_then(Json::as_bool),
        Some(true)
    );
    assert!(cost.get("computed_usd").and_then(Json::as_f64).is_some());
}

#[test]
fn routed_fallback_with_cache_reads_writes_typed_records_only() {
    let (_dir, _server, router, store) = router_record_env("v12-router-records");
    let outcome = run_trivial(&router, "please answer");
    let detail = store.run(&run_id(&outcome)).expect("detail").expect("run");
    assert_typed_records(&detail);
    assert_fallback_payloads(&detail);
    assert_cache_and_cost_payloads(&detail);
}
