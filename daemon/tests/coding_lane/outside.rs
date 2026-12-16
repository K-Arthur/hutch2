use std::path::Path;

use hutch_daemon::json::Json;

use crate::checks::{assert_lossless, run_id};
use crate::support::{CALCULATOR_BUGGY, Harness};

const FAKE_OUTSIDE: &str = include_str!("fake_outside.py");

#[test]
fn outside_write_parks_and_denial_leaves_outside_file_untouched() {
    let harness = Harness::new("coding-outside", FAKE_OUTSIDE);
    let outside = harness.root().join("outside.txt");
    std::fs::write(&outside, b"ORIGINAL\n").expect("outside file");
    let run = harness.start_coding("Write outside the workspace.", "idem-outside-run-1");
    let id = run_id(&run);
    let approval_id = assert_outside_parked(&harness, &id, &outside);
    assert_eq!(std::fs::read(&outside).expect("outside"), b"ORIGINAL\n");
    let decided = harness.decide(&approval_id, "deny", "idem-outside-decision-1");
    assert_eq!(decided.get("state").and_then(Json::as_str), Some("denied"));
    let terminal = harness.wait_terminal(&id);
    assert_outside_denied(&harness, &terminal, &id, &outside);
    assert_lossless(&harness, &terminal, &id);
    assert_outside_artifact(&harness, &id);
    assert_policy_and_decision(&harness, &approval_id);
}

fn assert_outside_parked(harness: &Harness, id: &str, outside: &Path) -> String {
    let _detail = harness.wait_state(id, "waiting_approval");
    let pending = harness.pending_approvals(id);
    assert_eq!(pending.len(), 1, "{pending:?}");
    let approval = &pending[0];
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    assert_eq!(
        approval
            .get("action")
            .and_then(|action| action.get("class"))
            .and_then(Json::as_str),
        Some("write")
    );
    assert_eq!(
        approval
            .get("target")
            .and_then(|target| target.get("kind"))
            .and_then(Json::as_str),
        Some("path")
    );
    assert_eq!(
        approval
            .get("target")
            .and_then(|target| target.get("value"))
            .and_then(Json::as_str),
        Some(outside.to_string_lossy().as_ref())
    );
    assert_eq!(
        approval.get("policy_reason").and_then(Json::as_str),
        Some("park_new_consequential_action")
    );
    approval_id
}

fn assert_outside_denied(harness: &Harness, terminal: &Json, _id: &str, outside: &Path) {
    assert_eq!(crate::support::run_state(terminal), "completed");
    assert_eq!(
        std::fs::read(outside).expect("outside after"),
        b"ORIGINAL\n"
    );
    assert_eq!(
        std::fs::read(harness.workspace.join("calculator.py")).expect("workspace"),
        CALCULATOR_BUGGY.as_bytes()
    );
}

fn assert_outside_artifact(harness: &Harness, id: &str) {
    let projected = harness.diff(id);
    assert_eq!(
        projected.get("state").and_then(Json::as_str),
        Some("rejected")
    );
    let files = projected
        .get("files")
        .and_then(Json::as_array)
        .expect("files");
    assert_eq!(files.len(), 1);
    assert_eq!(
        files[0].get("inside_workspace").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(files[0].get("applied").and_then(Json::as_bool), Some(false));
}

fn assert_policy_and_decision(harness: &Harness, approval_id: &str) {
    let records = harness.store().records().expect("records");
    assert!(records.iter().any(|record| {
        record.get("type").and_then(Json::as_str) == Some("policy.decision")
            && record
                .get("payload")
                .and_then(|payload| payload.get("approval_id"))
                .and_then(Json::as_str)
                == Some(approval_id)
    }));
    assert!(records.iter().any(|record| {
        record.get("type").and_then(Json::as_str) == Some("approval.decided")
            && record
                .get("payload")
                .and_then(|payload| payload.get("decision"))
                .and_then(Json::as_str)
                == Some("deny")
    }));
}
