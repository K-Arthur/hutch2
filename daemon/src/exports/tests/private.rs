use crate::json::{self, Json};
use crate::private::{PrivateRuns, PrivateStart, PrivateState};
use crate::provider::routing::PinnedRoute;
use crate::store::payload;
use crate::store::{CostInput, EventType, Reconciliation, Store};

use super::super::{ExportFormat, export};
use super::support::*;

const SENTINEL: &str = "sk-sentinel-SECRET-123";

fn write_plan_ref(dir: &TempDir) {
    std::fs::create_dir_all(dir.path().join("subscriptions")).expect("dir");
    std::fs::write(
        dir.path().join("subscriptions").join("opencode-go.json"),
        r#"{"key_ref":"keychain:hutch/opencode-go"}"#,
    )
    .expect("write");
}

#[test]
fn secret_values_are_redacted_in_both_formats() {
    let dir = TempDir::new("secret");
    let store = open(&dir);
    write_plan_ref(&dir);
    start(
        &store,
        "run-secret",
        "session-s",
        &format!("prompt {SENTINEL}"),
    );
    end_run(&store, "run-secret", &format!("reply with {SENTINEL}"));
    let good = scrubber(
        &dir,
        FakeCredentials::new().with("keychain:hutch/opencode-go", SENTINEL),
    );
    for format in [ExportFormat::Markdown, ExportFormat::Json] {
        let req = request(format, &["run-secret"], &format!("title {SENTINEL}"));
        let outcome =
            export(&store, None, &good, &req, None, "2026-12-24T01:02:03Z").expect("export");
        assert!(
            !outcome.content.contains(SENTINEL),
            "{format:?} leaked the sentinel"
        );
        assert!(
            outcome.content.contains("[redacted]"),
            "{format:?} has no marker"
        );
        assert!(!outcome.filename.contains(SENTINEL));
    }
}

#[test]
fn scrub_failure_refuses_export_with_503() {
    let dir = TempDir::new("scrub-fail");
    let store = open(&dir);
    write_plan_ref(&dir);
    start(&store, "run-secret", "session-s", "prompt");
    end_run(&store, "run-secret", "reply");
    let failing = scrubber(&dir, FakeCredentials::failing());
    let req = request(ExportFormat::Markdown, &["run-secret"], "title");
    let error = export(&store, None, &failing, &req, None, "2026-12-24T01:02:03Z")
        .expect_err("must fail closed");
    assert_eq!(error.code, "scrub_unavailable");
    assert_eq!(error.status, 503);
    assert!(error.retryable);
}

fn live_private() -> PrivateRuns {
    let private = PrivateRuns::new();
    private.begin(
        "private-live-1",
        Some("sess-private".to_string()),
        "default",
        "PRIVATE-PROMPT-SECRET",
        &PrivateStart {
            pinned: PinnedRoute {
                provider_id: "openrouter".to_string(),
                model_id: "vendor/model".to_string(),
            },
            provider_name: "OpenRouter".to_string(),
            local: false,
        },
    );
    private.push_event(
        "private-live-1",
        &Json::object(vec![
            ("method", Json::string("session/update")),
            ("text", Json::string("PRIVATE-EVENT-SECRET")),
        ]),
    );
    private
}

#[test]
fn private_run_requires_live_opt_in_and_live_export_never_persists() {
    let dir = TempDir::new("private");
    let store = open(&dir);
    let scrubber = scrubber(&dir, FakeCredentials::new());
    let private = live_private();
    let mut req = request(ExportFormat::Json, &["private-live-1"], "Private chat");
    let refused = export(
        &store,
        Some(&private),
        &scrubber,
        &req,
        None,
        "2026-12-24T01:02:03Z",
    )
    .expect_err("default must refuse private");
    assert_eq!(refused.code, "private_run_not_exportable");
    assert_eq!(refused.status, 403);
    req.allow_live_private = true;
    let live = export(
        &store,
        Some(&private),
        &scrubber,
        &req,
        None,
        "2026-12-24T01:02:03Z",
    )
    .expect("live private export");
    assert!(live.content.contains("PRIVATE-PROMPT-SECRET"));
    assert!(live.content.contains("PRIVATE-EVENT-SECRET"));
    let parsed = json::parse(&live.content).expect("json");
    assert_eq!(
        parsed
            .get("filters")
            .and_then(|filters| filters.get("private_excluded"))
            .and_then(Json::as_bool),
        Some(false)
    );
    assert!(
        parsed
            .get("warnings")
            .and_then(Json::as_array)
            .is_some_and(|items| !items.is_empty())
    );
    assert!(
        store.records().expect("records").is_empty(),
        "daemon must not persist private content"
    );
}

#[test]
fn ended_private_run_has_nothing_to_export() {
    let dir = TempDir::new("private-ended");
    let store = open(&dir);
    let scrubber = scrubber(&dir, FakeCredentials::new());
    let private = live_private();
    private.finish("private-live-1", PrivateState::Completed, Some("end_turn"));
    let mut req = request(ExportFormat::Markdown, &["private-live-1"], "Private");
    req.allow_live_private = true;
    let error = export(
        &store,
        Some(&private),
        &scrubber,
        &req,
        None,
        "2026-12-24T01:02:03Z",
    )
    .expect_err("ended private has no content");
    assert_eq!(error.code, "private_run_not_exportable");
}

#[test]
fn tick_only_private_run_in_store_is_refused() {
    let dir = TempDir::new("tick");
    let store = open(&dir);
    let scrubber = scrubber(&dir, FakeCredentials::new());
    write_tick(&store);
    let req = request(ExportFormat::Markdown, &["private-tick-only"], "tick");
    let error =
        export(&store, None, &scrubber, &req, None, "2026-12-24T01:02:03Z").expect_err("refused");
    assert_eq!(error.code, "private_run_not_exportable");
}

fn write_tick(store: &Store) {
    let cost = CostInput {
        cost_id: "cost-private".to_string(),
        generation_id: None,
        serving_endpoint: None,
        model: "vendor/model".to_string(),
        provider: "openrouter".to_string(),
        input_tokens: 1,
        output_tokens: 1,
        cached_input_tokens: 0,
        cache_write_input_tokens: 0,
        cache_write_rate_per_token: None,
        total_tokens: 2,
        unit_prices: None,
        provider_cost_usd: None,
        reconciliation: Reconciliation::Unavailable,
    };
    let (tick, _) = payload::budget_tick(&cost, None, None);
    append(store, EventType::BudgetTick, "private-tick-only", tick);
}
