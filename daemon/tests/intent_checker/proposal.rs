use hutch_daemon::json::Json;
use hutch_daemon::store::Store;

use crate::harness::Harness;

fn flag_reason(store: &Store, approval_id: &str) -> String {
    store
        .records()
        .expect("records")
        .into_iter()
        .find_map(|record| {
            if record.get("source").and_then(Json::as_str) != Some("hutch:intent") {
                return None;
            }
            let raw = record.get("raw")?;
            if raw.get("approval_id").and_then(Json::as_str) != Some(approval_id) {
                return None;
            }
            if raw.get("event").and_then(Json::as_str) != Some("intent_flag") {
                return None;
            }
            raw.get("reason").and_then(Json::as_str).map(str::to_string)
        })
        .expect("intent flag record")
}

fn override_recorded(store: &Store, approval_id: &str) -> bool {
    store.records().expect("records").iter().any(|record| {
        record.get("source").and_then(Json::as_str) == Some("hutch:intent")
            && record
                .get("raw")
                .and_then(|raw| raw.get("event"))
                .and_then(Json::as_str)
                == Some("intent_override")
            && record
                .get("raw")
                .and_then(|raw| raw.get("approval_id"))
                .and_then(Json::as_str)
                == Some(approval_id)
    })
}

fn completed_run(h: &Harness) -> String {
    let run_id = h.create_run("echo hi", "intent-proposal-run-1");
    h.wait_state(&run_id, "waiting_approval");
    let approval = h.wait_approval(&run_id);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id");
    let (status, decided) = h.decide(approval_id, "approve_once", "intent-proposal-decide-1");
    assert_eq!(status, 200, "{decided}");
    h.wait_state(&run_id, "completed");
    run_id
}

fn flagged_harness() -> Harness {
    let raw = Json::object(vec![
        ("tool", Json::string("shell")),
        ("command", Json::string("echo hi")),
    ]);
    Harness::new(
        "intent-proposal-flag",
        "shell",
        &raw,
        "command: echo hi",
        "flag",
        "proposal wider than the task",
    )
}

fn proposal_body(run_id: &str) -> Json {
    Json::object(vec![
        ("run_id", Json::string(run_id)),
        ("kind", Json::string("new_skill")),
        ("skill_id", Json::string("flagged-skill")),
        (
            "files",
            Json::Array(vec![Json::object(vec![
                ("path", Json::string("SKILL.md")),
                (
                    "content",
                    Json::string("---\nname: Flagged\n---\nA wider action.\n"),
                ),
            ])]),
        ),
    ])
}

fn submit_flagged(h: &Harness, run_id: &str, before: usize) -> String {
    let (status, response) = h.post(
        "/v1/proposals",
        Some("intent-proposal-submit-1"),
        &proposal_body(run_id).to_string(),
    );
    assert_eq!(status, 201, "{response}");
    let approval = response.get("approval").expect("approval");
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    assert_eq!(
        approval.get("policy_reason").and_then(Json::as_str),
        Some("park_intent_mismatch")
    );
    assert_eq!(
        approval.get("intent_flag").and_then(Json::as_str),
        Some("proposal wider than the task")
    );
    assert_eq!(h.checker_requests().len(), before + 1);
    assert!(!h.app_data.join("skills/flagged-skill").exists());
    assert_eq!(
        flag_reason(&h.store(), &approval_id),
        "proposal wider than the task"
    );
    approval_id
}

#[test]
fn the_intent_checker_votes_on_a_proposal_and_not_again_on_apply() {
    let h = flagged_harness();
    let run_id = completed_run(&h);
    let before = h.checker_requests().len();
    let approval_id = submit_flagged(&h, &run_id, before);
    let (status, decided) = h.decide(&approval_id, "approve_once", "intent-proposal-decide-2");
    assert_eq!(status, 200, "{decided}");
    assert!(h.app_data.join("skills/flagged-skill/SKILL.md").is_file());
    assert_eq!(
        h.checker_requests().len(),
        before + 1,
        "applying an approved proposal must not call the checker again"
    );
    assert!(override_recorded(&h.store(), &approval_id));
}
