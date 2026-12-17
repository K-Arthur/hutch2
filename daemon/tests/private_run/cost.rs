use std::path::Path;
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::policy::{GateOutcome, PolicyGate, bridge};
use hutch_daemon::private::{PrivateRuns, PrivateStart, record_private_cost};
use hutch_daemon::provider::routing::PinnedRoute;
use hutch_daemon::store::{CostInput, Reconciliation, Store, UnitPrices};
use hutch_daemon::supervisor::paths;
use hutch_daemon::time::now_rfc3339;

use crate::support::TestDir;

fn write_policy(app_data: &Path, caps: &str) {
    let workspace = app_data.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    std::fs::create_dir_all(app_data.join("policy")).expect("policy dir");
    let policy = format!(
        r#"{{
          "policy_version": "1.0.0",
          "workspace": "{}",
          "park_ttl_seconds": 60,
          "barred_classes": ["sign"],
          "allowlists": {{
            "paths": [{{"id": "ws", "value": "{}", "auto_allow": false}}],
            "commands": [{{"id": "echo", "value": "echo", "auto_allow": false}}]
          }},
          "caps": {caps},
          "profile_by_bot": {{}}
        }}"#,
        workspace.display(),
        workspace.display()
    );
    std::fs::write(app_data.join("policy/policy.json"), policy).expect("policy file");
}

fn cost(tokens: u64, price: Option<f64>) -> CostInput {
    CostInput {
        cost_id: "cost-private-1".to_string(),
        generation_id: None,
        serving_endpoint: None,
        model: "cloud-model".to_string(),
        provider: "openrouter".to_string(),
        input_tokens: tokens,
        output_tokens: 0,
        cached_input_tokens: 0,
        cache_write_input_tokens: 0,
        cache_write_rate_per_token: None,
        total_tokens: tokens,
        unit_prices: price.map(|price| UnitPrices {
            prompt: price,
            completion: 0.0,
            cache_read: 0.0,
        }),
        provider_cost_usd: None,
        reconciliation: Reconciliation::Unavailable,
    }
}

fn permission() -> Json {
    Json::object(vec![
        ("sessionId", Json::string("sess-1")),
        (
            "options",
            Json::Array(vec![
                Json::object(vec![
                    ("kind", Json::string("allow_once")),
                    ("optionId", Json::string("allow-once")),
                ]),
                Json::object(vec![
                    ("kind", Json::string("reject_once")),
                    ("optionId", Json::string("reject-once")),
                ]),
            ]),
        ),
        (
            "toolCall",
            Json::object(vec![
                ("toolCallId", Json::string("approval-source-1")),
                (
                    "rawInput",
                    Json::object(vec![
                        ("tool", Json::string("shell")),
                        ("command", Json::string("echo hi")),
                    ]),
                ),
                (
                    "content",
                    Json::Array(vec![Json::object(vec![(
                        "content",
                        Json::object(vec![("text", Json::string("command: echo hi"))]),
                    )])]),
                ),
            ]),
        ),
    ])
}

struct Fixture {
    app_data: std::path::PathBuf,
    store: Arc<Store>,
    private: Arc<PrivateRuns>,
    run_id: String,
    _dir: TestDir,
}

impl Fixture {
    fn new(name: &str, caps: &str, price: Option<f64>) -> Self {
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        write_policy(&app_data, caps);
        let store =
            Arc::new(Store::open(paths::transcript_path(&app_data)).expect("transcript store"));
        let private = Arc::new(PrivateRuns::new());
        let run_id = private.mint_run_id();
        private.begin(
            &run_id,
            Some("sess-1".to_string()),
            "default",
            "private prompt",
            &PrivateStart {
                pinned: PinnedRoute {
                    provider_id: "openrouter".to_string(),
                    model_id: "cloud-model".to_string(),
                },
                provider_name: "openrouter".to_string(),
                local: false,
            },
        );
        record_private_cost(&store, &run_id, "default", "openrouter", 1, &cost(2, price))
            .expect("private cost");
        Self {
            app_data,
            store,
            private,
            run_id,
            _dir: dir,
        }
    }

    fn gate(&self) -> PolicyGate {
        PolicyGate::open_with_private(
            &self.app_data,
            Arc::clone(&self.store),
            Arc::clone(&self.private),
        )
        .expect("gate")
    }
}

#[test]
fn a_private_cost_tick_is_the_only_record_and_the_rollups_see_it() {
    let fixture = Fixture::new("private-cost", "{}", Some(0.000001));
    let records = fixture.store.records().expect("records");
    assert_eq!(records.len(), 1, "{records:?}");
    let record = &records[0];
    assert_eq!(
        record.get("type").and_then(Json::as_str),
        Some("budget.tick")
    );
    assert_eq!(
        record.get("run_id").and_then(Json::as_str),
        Some(fixture.run_id.as_str())
    );
    let payload = record.get("payload").expect("payload");
    assert_eq!(
        payload.get("bot_id").and_then(Json::as_str),
        Some("default")
    );
    assert!(payload.get("prompt").is_none());
    assert!(payload.get("content").is_none());
    let day = record
        .get("occurred_at")
        .and_then(Json::as_str)
        .map(|value| value[0..10].to_string())
        .expect("occurred_at");
    let rollups = fixture.store.rollups().expect("rollups");
    let day_rollup = rollups
        .days
        .iter()
        .find(|rollup| rollup.scope_id == day)
        .expect("day rollup");
    assert_eq!(day_rollup.total.spent_usd(), Some(0.000002));
    let bot = rollups
        .bots
        .iter()
        .find(|rollup| rollup.scope_id == "default")
        .expect("bot rollup");
    assert_eq!(bot.total.spent_usd(), Some(0.000002));
    let run = rollups
        .runs
        .iter()
        .find(|rollup| rollup.scope_id == fixture.run_id)
        .expect("run rollup");
    assert_eq!(run.total.spent_usd(), Some(0.000002));

    assert_view_and_reopen(&fixture);
}

fn assert_view_and_reopen(fixture: &Fixture) {
    let view = fixture
        .private
        .run_view(&fixture.run_id, &fixture.store)
        .expect("run view")
        .expect("private run");
    assert_eq!(
        view.get("cost")
            .and_then(|cost| cost.get("amount_usd"))
            .and_then(Json::as_f64),
        Some(0.000002)
    );
    let reopened = Store::open(paths::transcript_path(&fixture.app_data)).expect("reopen");
    assert_eq!(reopened.records().expect("records").len(), 1);
    assert!(
        reopened.run(&fixture.run_id).expect("run").is_none(),
        "a private cost record produced a run shell"
    );
}

#[test]
fn a_cap_below_the_private_cost_denies_the_next_action() {
    let fixture = Fixture::new(
        "private-cost-cap",
        r#"{"per_run_usd": 0.000001}"#,
        Some(0.000001),
    );
    let gate = fixture.gate();
    let parsed = bridge::parse_permission(&permission()).expect("permission");
    let outcome = gate
        .evaluate(&parsed, &fixture.run_id, &now_rfc3339())
        .expect("evaluate");
    match outcome {
        GateOutcome::Immediate(decision) => assert_eq!(
            decision.reason_code.as_str(),
            "denied_cap_exceeded",
            "{decision:?}"
        ),
        GateOutcome::Parked { .. } => panic!("the cap did not bind during the private run"),
    }
}

#[test]
fn an_unpriced_private_tick_stays_unknown_and_parks_under_a_cap() {
    let fixture = Fixture::new("private-cost-unknown", r#"{"per_run_usd": 0.5}"#, None);
    let rollups = fixture.store.rollups().expect("rollups");
    let day = rollups.days.first().expect("day rollup");
    assert_eq!(day.total.spent_usd(), None, "unknown became a number");
    assert!(!day.total.pricing_available());
    let gate = fixture.gate();
    let parsed = bridge::parse_permission(&permission()).expect("permission");
    let outcome = gate
        .evaluate(&parsed, &fixture.run_id, &now_rfc3339())
        .expect("evaluate");
    match outcome {
        GateOutcome::Parked { decision, .. } => {
            assert_eq!(decision.reason_code.as_str(), "park_cost_unknown");
        }
        GateOutcome::Immediate(decision) => {
            panic!("an unknown cost was admitted: {decision:?}");
        }
    }
}
