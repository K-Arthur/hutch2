use std::time::{SystemTime, UNIX_EPOCH};

use hutch_daemon::json::Json;
use hutch_daemon::scheduler::format_utc;
use hutch_daemon::store::payload::budget_tick;
use hutch_daemon::store::{
    CostInput, EventType, Reconciliation, RecordDraft, RunDetail, Source, UnitPrices,
};
use hutch_daemon::time::add_seconds;

use crate::harness::{Harness, cron_schedule, response_json};
use crate::helpers::{event_status, pending_approval, wait_run, write_digest_schedule};
use crate::support::PERMISSION_ACP;

#[test]
fn scheduled_run_parks_and_digest_matches_store_then_busy_skips() {
    let harness = Harness::new("scheduler-park-digest", PERMISSION_ACP, 3_600);
    harness.write_bot(
        "alpha",
        cron_schedule("* * * * *", "America/Vancouver"),
        vec![],
        "review overnight inbox",
    );
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_secs() as i64;
    let run_epoch = ((now_secs / 60) + 2) * 60;
    let busy_epoch = run_epoch + 60;
    let digest_epoch = run_epoch + 120;
    write_digest_schedule(&harness, digest_epoch);
    let armed = harness.tick(&format_utc(run_epoch - 1));
    assert_eq!(event_status(&armed, "schedule"), Some("armed"));
    assert_eq!(event_status(&armed, "digest"), Some("armed"));
    let due = harness.tick(&format_utc(run_epoch));
    assert_eq!(event_status(&due, "schedule"), Some("fired"));
    let detail = wait_run(&harness, "waiting_approval");
    let approval = pending_approval(&harness, &detail.run.run_id);
    assert_parked_schedule(&harness, &detail, &approval);
    let spent = append_budget(&harness, &detail.run.run_id, &format_utc(run_epoch + 10));
    let busy = harness.tick(&format_utc(busy_epoch));
    assert_eq!(event_status(&busy, "schedule"), Some("queued"));
    let digest_tick = harness.tick(&format_utc(digest_epoch));
    assert_eq!(event_status(&digest_tick, "digest"), Some("produced"));
    assert_eq!(event_status(&digest_tick, "schedule"), Some("skipped"));
    let digest = assert_digest(&harness, &detail.run.run_id, &approval, spent);
    assert_eq!(harness.open_store().runs().expect("runs").len(), 1);
    check_busy_skip(&harness, &detail.run.run_id);
    check_digest_route(&harness, &digest);
}

fn assert_parked_schedule(harness: &Harness, detail: &RunDetail, approval: &Json) {
    assert_eq!(detail.run.state, "waiting_approval");
    assert_eq!(detail.run.bot_id, "alpha");
    let requested = approval
        .get("requested_at")
        .and_then(Json::as_str)
        .expect("requested_at");
    let expires = approval
        .get("expires_at")
        .and_then(Json::as_str)
        .expect("expires_at");
    assert_eq!(
        add_seconds(requested, 3_600).as_deref(),
        Some(expires),
        "approval did not use the policy park TTL"
    );
    let records = harness.open_store().records().expect("records");
    let decision = records
        .iter()
        .find(|record| {
            record.get("run_id").and_then(Json::as_str) == Some(detail.run.run_id.as_str())
                && record.get("type").and_then(Json::as_str) == Some("policy.decision")
        })
        .expect("policy.decision");
    assert_eq!(
        decision
            .get("payload")
            .and_then(|payload| payload.get("decision"))
            .and_then(|decision| decision.get("reason_code"))
            .and_then(Json::as_str),
        Some("park_new_consequential_action")
    );
    let requested_record = records
        .iter()
        .find(|record| {
            record.get("run_id").and_then(Json::as_str) == Some(detail.run.run_id.as_str())
                && record.get("type").and_then(Json::as_str) == Some("approval.requested")
        })
        .expect("approval.requested");
    assert_eq!(
        requested_record
            .get("payload")
            .and_then(|payload| payload.get("expires_at"))
            .and_then(Json::as_str),
        Some(expires)
    );
}

fn append_budget(harness: &Harness, run_id: &str, occurred_at: &str) -> f64 {
    let store = harness.open_store();
    let cost = CostInput {
        cost_id: "cost-scheduled".to_string(),
        generation_id: Some("gen-scheduled".to_string()),
        serving_endpoint: Some("fixture".to_string()),
        model: "fake".to_string(),
        provider: "test".to_string(),
        input_tokens: 100,
        output_tokens: 50,
        cached_input_tokens: 0,
        cache_write_input_tokens: 0,
        cache_write_rate_per_token: None,
        total_tokens: 150,
        unit_prices: Some(UnitPrices {
            prompt: 0.000001,
            completion: 0.000002,
            cache_read: 0.0,
        }),
        provider_cost_usd: None,
        reconciliation: Reconciliation::Unavailable,
    };
    let (payload, _) = budget_tick(&cost, None, None);
    store
        .append(RecordDraft::new(
            EventType::BudgetTick,
            run_id,
            occurred_at,
            Source::hutch("hutch:provider"),
            payload,
        ))
        .expect("budget tick");
    store
        .run(run_id)
        .expect("run")
        .expect("run")
        .run
        .cost
        .spent_usd()
        .expect("known run cost")
}

fn assert_digest(harness: &Harness, run_id: &str, approval: &Json, spent: f64) -> Json {
    let (status, body) = harness.get("/v1/digest");
    assert_eq!(status, 200, "{body}");
    let digest = response_json(&body);
    let runs = digest.get("runs").and_then(Json::as_array).expect("runs");
    assert_eq!(runs.len(), 1);
    assert_digest_run(&runs[0], run_id, spent);
    assert_digest_parked(&digest, approval);
    assert_digest_refs(harness, &digest);
    digest
}

fn assert_digest_run(run: &Json, run_id: &str, spent: f64) {
    assert_eq!(run.get("run_id").and_then(Json::as_str), Some(run_id));
    assert_eq!(
        run.get("state").and_then(Json::as_str),
        Some("waiting_approval")
    );
    assert_eq!(
        run.get("origin").and_then(Json::as_str),
        Some("schedule:alpha")
    );
    assert_eq!(
        run.get("prompt").and_then(Json::as_str),
        Some("review overnight inbox")
    );
    let spent_json = run.get("spent").expect("spent");
    assert_eq!(spent_json.get("known").and_then(Json::as_bool), Some(true));
    let amount = spent_json
        .get("amount_usd")
        .and_then(Json::as_f64)
        .expect("amount");
    assert!((amount - spent).abs() < 1e-12, "{amount} != {spent}");
    assert_eq!(run.get("content"), Some(&Json::Null));
}

fn assert_digest_parked(digest: &Json, approval: &Json) {
    let parked = digest
        .get("parked")
        .and_then(Json::as_array)
        .expect("parked");
    assert_eq!(parked.len(), 1);
    let item = &parked[0];
    assert_eq!(
        item.get("approval_id").and_then(Json::as_str),
        approval.get("id").and_then(Json::as_str)
    );
    assert_eq!(
        item.get("expires_at").and_then(Json::as_str),
        approval.get("expires_at").and_then(Json::as_str)
    );
    let cost = item.get("cost_so_far").expect("cost");
    assert_eq!(
        cost.get("basis"),
        approval.get("cost_so_far").and_then(|c| c.get("basis"))
    );
    assert_eq!(
        cost.get("known"),
        approval.get("cost_so_far").and_then(|c| c.get("known"))
    );
    assert_eq!(
        cost.get("amount_usd"),
        approval
            .get("cost_so_far")
            .and_then(|c| c.get("amount_usd"))
    );
    assert!(
        digest
            .get("failed_or_interrupted")
            .and_then(Json::as_array)
            .is_some_and(<[Json]>::is_empty)
    );
}

fn assert_digest_refs(harness: &Harness, digest: &Json) {
    let store = harness.open_store();
    let records = store.records().expect("records");
    let seqs: std::collections::HashSet<u64> = records
        .iter()
        .filter_map(|record| record.get("store_seq").and_then(Json::as_u64))
        .collect();
    let refs = digest
        .get("records")
        .and_then(Json::as_array)
        .expect("records");
    assert!(!refs.is_empty());
    for seq in refs {
        let seq = seq.as_u64().expect("seq");
        assert!(seqs.contains(&seq), "digest cites missing store_seq {seq}");
    }
    let digest_record = records
        .iter()
        .find(|record| {
            record.get("source").and_then(Json::as_str) == Some("hutch:digest")
                && record.get("reason").and_then(Json::as_str) == Some("morning digest")
        })
        .expect("stored digest record");
    assert_eq!(digest_record.get("raw"), Some(digest));
}

fn check_busy_skip(harness: &Harness, run_id: &str) {
    let skipped: Vec<Json> = harness
        .open_store()
        .records()
        .expect("records")
        .into_iter()
        .filter(|record| {
            record.get("source").and_then(Json::as_str) == Some("hutch:scheduler")
                && record.get("reason").and_then(Json::as_str) == Some("schedule skipped")
        })
        .collect();
    assert!(!skipped.is_empty());
    assert!(skipped.iter().all(|record| {
        let raw = record.get("raw").expect("raw");
        raw.get("reason").and_then(Json::as_str) == Some("already_queued")
    }));
    let queued = harness
        .open_store()
        .records()
        .expect("records")
        .into_iter()
        .find(|record| record.get("reason").and_then(Json::as_str) == Some("schedule queued"))
        .expect("the busy firing waits for the parked run");
    let raw = queued.get("raw").expect("raw");
    assert!(raw.get("turn_id").and_then(Json::as_str).is_some());
    assert!(harness.open_store().run(run_id).expect("run").is_some());
    let records = harness.open_store().records().expect("records");
    let started = records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("run.started"))
        .count();
    assert_eq!(started, 1);
}

fn check_digest_route(harness: &Harness, digest: &Json) {
    let (status, body) = harness.get("/v1/digest");
    assert_eq!(status, 200);
    assert_eq!(&response_json(&body), digest);
    let (status, body) = harness.get("/v1/digest/missing");
    assert_eq!(status, 404);
    assert!(!body.is_empty());
}
