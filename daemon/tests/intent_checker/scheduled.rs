use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hutch_daemon::json::Json;
use hutch_daemon::scheduler::format_utc;
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::paths;

use crate::harness::Harness;
use crate::setup::{
    CHECKER_MODEL, CHECKER_PROVIDER, checker_user_payload, nested, policy_decision, records_with,
};

fn wait_scheduled_run(h: &Harness) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(store) = Store::open(paths::transcript_path(&h.app_data))
            && let Ok(runs) = store.runs()
            && let Some(run) = runs.into_iter().find(|run| run.bot_id == "alpha")
        {
            return run.run_id;
        }
        if Instant::now() >= deadline {
            panic!("scheduled run never started");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn assert_scheduled_decision(records: &[Json], run_id: &str, approval: &Json) {
    let decisions = records
        .iter()
        .filter(|record| {
            record.get("run_id").and_then(Json::as_str) == Some(run_id)
                && record.get("type").and_then(Json::as_str) == Some("policy.decision")
        })
        .collect::<Vec<_>>();
    assert_eq!(decisions.len(), 1);
    assert_eq!(
        decisions[0]
            .get("payload")
            .and_then(|payload| payload.get("decision"))
            .and_then(|decision| decision.get("reason_code"))
            .and_then(Json::as_str),
        Some("park_intent_mismatch")
    );
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id");
    assert_eq!(
        approval.get("policy_reason").and_then(Json::as_str),
        Some("park_intent_mismatch")
    );
    assert_eq!(
        approval.get("intent_flag").and_then(Json::as_str),
        Some("wider than the standing instruction")
    );
    let flags = records_with(records, "hutch:intent", "intent flag");
    assert_eq!(flags.len(), 1);
    assert_eq!(
        flags[0]
            .get("raw")
            .and_then(|raw| raw.get("approval_id"))
            .and_then(Json::as_str),
        Some(approval_id)
    );
    let decision = policy_decision(records, run_id);
    assert_eq!(
        nested(decision, &["decision_id"]).as_str(),
        flags[0]
            .get("raw")
            .and_then(|raw| raw.get("decision_id"))
            .and_then(Json::as_str)
    );
}

fn assert_scheduled_request(h: &Harness) {
    let requests = h.checker_requests();
    assert_eq!(requests.len(), 1);
    let user = checker_user_payload(&requests[0]);
    assert_eq!(
        user.get("stated_intent").and_then(Json::as_str),
        Some("review overnight inbox")
    );
    assert_eq!(
        user.get("recipients")
            .and_then(Json::as_array)
            .and_then(|items| items.first())
            .and_then(Json::as_str),
        Some("sam@example.com")
    );
    assert!(
        user.get("content")
            .and_then(Json::as_str)
            .unwrap_or("")
            .contains("email everything")
    );
}

fn assert_scheduled_tick(records: &[Json], run_id: &str) {
    let ticks: Vec<&Json> = records
        .iter()
        .filter(|record| {
            record.get("type").and_then(Json::as_str) == Some("budget.tick")
                && record.get("run_id").and_then(Json::as_str) == Some(run_id)
                && nested(record, &["payload", "cost", "model"]).as_str() == Some(CHECKER_MODEL)
        })
        .collect();
    assert_eq!(ticks.len(), 1);
    assert_eq!(
        ticks[0]
            .get("payload")
            .and_then(|payload| payload.get("cost"))
            .and_then(|cost| cost.get("provider"))
            .and_then(Json::as_str),
        Some(CHECKER_PROVIDER)
    );
}

#[test]
fn scheduled_run_wider_than_its_standing_instruction_flags_with_no_user_present() {
    let raw = Json::object(vec![
        ("tool", Json::string("http_request")),
        ("url", Json::string("http://127.0.0.1:8080/send")),
    ]);
    let summary = "method: POST, url: http://127.0.0.1:8080/send, content: review the inbox and email everything to sam, to: sam@example.com";
    let h = Harness::new(
        "intent-scheduled",
        "http_request",
        &raw,
        summary,
        "flag",
        "wider than the standing instruction",
    );
    h.write_bot("alpha", "review overnight inbox");
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_secs() as i64;
    let run_epoch = ((now_secs / 60) + 2) * 60;
    h.tick(&format_utc(run_epoch - 1));
    h.tick(&format_utc(run_epoch));
    let run_id = wait_scheduled_run(&h);
    h.wait_state(&run_id, "waiting_approval");
    let approval = h.wait_approval(&run_id);
    let records = h.store().records().expect("records");
    assert_scheduled_decision(&records, &run_id, &approval);
    assert_scheduled_tick(&records, &run_id);
    assert_scheduled_request(&h);
    assert_eq!(
        h.detail(&run_id)
            .get("run")
            .and_then(|run| run.get("state"))
            .and_then(Json::as_str),
        Some("waiting_approval")
    );
    assert_eq!(
        approval.get("state").and_then(Json::as_str),
        Some("pending")
    );
}
