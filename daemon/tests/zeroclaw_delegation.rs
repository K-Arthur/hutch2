//! Delegation against the real pinned ZeroClaw (run with --ignored): the
//! delegate tool goes through Hutch's delegation gate, a delegate's model
//! calls bill the delegating run, and a cancel of the turn stops it.
#[path = "provider_support/mod.rs"]
mod provider_support;
#[path = "support/mod.rs"]
mod support;
#[path = "zeroclaw_real_support/mod.rs"]
mod zeroclaw_real_support;

use std::time::{Duration, Instant};

use hutch_daemon::json::{self, Json};
use zeroclaw_real_support::RealHarness;

fn records(h: &RealHarness, run_id: &str, kind: &str) -> Vec<Json> {
    std::fs::read_to_string(h.app_data.join("transcript/events.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| json::parse(line).ok())
        .filter(|record| record.get("run_id").and_then(Json::as_str) == Some(run_id))
        .filter(|record| record.get("type").and_then(Json::as_str) == Some(kind))
        .collect()
}

fn decision(record: &Json, key: &str) -> String {
    record
        .get("payload")
        .and_then(|p| p.get("decision"))
        .and_then(|d| d.get(key))
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

fn delegating_pair(h: &RealHarness) {
    h.create_agent("alpha");
    h.create_agent("beta");
    let (status, view) = h.call(
        "PATCH",
        "/v1/agents/alpha",
        Some("alpha-delegates-1"),
        r#"{"delegates":["beta"]}"#,
    );
    assert_eq!(status, 200, "{view}");
}

#[test]
#[ignore = "needs HUTCH_ZEROCLAW_BIN: run with --ignored"]
fn a_delegate_answers_inside_the_turn_and_bills_the_delegating_run() {
    let h = RealHarness::new("zc-delegate-ok");
    delegating_pair(&h);
    let run = h.start_run("alpha", "DELEGATE beta say hello", "run-delegate-ok");
    assert_eq!(h.wait_terminal(&run), "completed");
    let decisions = records(&h, &run, "policy.decision");
    assert_eq!(
        decision(&decisions[0], "decision"),
        "allow",
        "{decisions:?}"
    );
    let started = records(&h, &run, "delegation.started");
    assert_eq!(started.len(), 1);
    let ended = records(&h, &run, "delegation.ended");
    assert_eq!(
        ended[0]
            .get("payload")
            .and_then(|p| p.get("outcome"))
            .and_then(Json::as_str),
        Some("completed")
    );
    assert_eq!(
        records(&h, &run, "budget.tick").len(),
        3,
        "the delegate's model call is billed to the delegating run"
    );
    let calls = h.model.calls();
    assert!(
        calls
            .iter()
            .any(|call| call.get("last_user").and_then(Json::as_str) == Some("say hello")),
        "beta's model call carried the sub-task"
    );
    assert!(h.agent_text(&run).contains("ACK say hello"));
}

#[test]
#[ignore = "needs HUTCH_ZEROCLAW_BIN: run with --ignored"]
fn a_delegate_outside_the_list_or_wider_than_its_parent_is_refused() {
    let h = RealHarness::new("zc-delegate-refused");
    delegating_pair(&h);
    h.create_agent("gamma");
    let run = h.start_run("alpha", "DELEGATE gamma say hello", "run-delegate-out");
    assert_eq!(h.wait_terminal(&run), "completed");
    let denied = records(&h, &run, "policy.decision");
    assert_eq!(decision(&denied[0], "reason_code"), "denied_barred_class");
    assert!(records(&h, &run, "delegation.started").is_empty());

    let (status, wider) = h.call(
        "PATCH",
        "/v1/agents/beta",
        Some("beta-wider-1"),
        r#"{"tools":["file_read","shell"]}"#,
    );
    assert_eq!(status, 200, "{wider}");
    let run = h.start_run("alpha", "DELEGATE beta say hello", "run-delegate-wide");
    assert_eq!(h.wait_terminal(&run), "completed");
    let denied = records(&h, &run, "policy.decision");
    assert_eq!(decision(&denied[0], "reason_code"), "denied_barred_class");
    assert!(decision(&denied[0], "explanation").contains("shell"));

    let (status, refused) = h.call(
        "PATCH",
        "/v1/agents/alpha",
        Some("alpha-delegates-2"),
        r#"{"delegates":["beta"]}"#,
    );
    assert_eq!(status, 409, "{refused}");
    assert_eq!(
        refused.get("code").and_then(Json::as_str),
        Some("delegate_wider")
    );
    let run = h.start_run(
        "alpha",
        "DELEGATE beta,gamma,alpha,beta say hello",
        "run-delegate-fan",
    );
    assert_eq!(h.wait_terminal(&run), "completed");
    let denied = records(&h, &run, "policy.decision");
    assert!(
        decision(&denied[0], "explanation").contains("at most 3"),
        "{denied:?}"
    );
}

#[test]
#[ignore = "needs HUTCH_ZEROCLAW_BIN: run with --ignored"]
fn cancelling_the_turn_stops_its_delegate() {
    let h = RealHarness::new("zc-delegate-cancel");
    delegating_pair(&h);
    let run = h.start_run("alpha", "DELEGATE beta SLOW 80", "run-delegate-cancel");
    let deadline = Instant::now() + Duration::from_secs(30);
    while records(&h, &run, "delegation.started").is_empty() {
        assert!(Instant::now() < deadline, "the delegation never started");
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_millis(600));
    let (status, cancelled) = h.call("POST", &format!("/v1/runs/{run}/cancel"), None, "");
    assert!(status == 202 || status == 200, "{cancelled}");
    let asked = Instant::now();
    assert_eq!(h.wait_terminal(&run), "cancelled");
    assert!(
        asked.elapsed() < Duration::from_secs(10),
        "the cancel waited out the delegate's 20-second answer"
    );
    let ended = records(&h, &run, "delegation.ended");
    let executed = records(&h, &run, "tool.executed");
    assert_eq!(
        ended
            .first()
            .and_then(|record| record.get("payload"))
            .and_then(|p| p.get("outcome"))
            .and_then(Json::as_str),
        Some("cancelled"),
        "{executed:?}"
    );
}
