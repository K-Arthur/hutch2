use std::time::{Duration, Instant};

use hutch_daemon::json::Json;

use crate::harness::Harness;

fn scheduled_completed_run(harness: &Harness) -> String {
    harness.write_scheduled_bot("alpha", "prepare the weekly notes");
    let armed = harness.tick("2026-12-15T16:00:00Z");
    assert!(armed.to_string().contains("armed"));
    let due = harness.tick("2026-12-15T17:15:00Z");
    assert!(due.to_string().contains("fired"));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(run) = harness
            .store()
            .runs()
            .expect("runs")
            .into_iter()
            .find(|run| run.state == "completed")
        {
            return run.run_id;
        }
        assert!(Instant::now() < deadline, "scheduled run never completed");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn scheduled_skill_body(run_id: &str) -> Json {
    Json::object(vec![
        ("run_id", Json::string(run_id)),
        ("kind", Json::string("new_skill")),
        ("skill_id", Json::string("scheduled-skill")),
        (
            "files",
            Json::Array(vec![Json::object(vec![
                ("path", Json::string("SKILL.md")),
                (
                    "content",
                    Json::string("---\nname: Scheduled Skill\n---\nA learned job.\n"),
                ),
            ])]),
        ),
    ])
}

fn assert_still_pending(harness: &Harness, approval_id: &str, target: &std::path::Path) {
    let _quiet = harness.tick("2026-12-15T18:00:00Z");
    std::thread::sleep(Duration::from_millis(100));
    let (_, pending) = harness.get(&format!("/v1/approvals/{approval_id}"));
    assert_eq!(pending.get("state").and_then(Json::as_str), Some("pending"));
    assert!(
        !target.exists(),
        "an unattended proposal was written before a decision"
    );
}

#[test]
fn a_scheduled_runs_proposal_parks_unapplied_until_decided() {
    let harness = Harness::new("proposals-scheduled", 60);
    let run_id = scheduled_completed_run(&harness);
    let (status, response) = harness.submit(&scheduled_skill_body(&run_id));
    assert_eq!(status, 201, "{response}");
    assert_eq!(
        response.get("run_type").and_then(Json::as_str),
        Some("scheduled")
    );
    assert_eq!(
        response.get("state").and_then(Json::as_str),
        Some("pending")
    );
    let approval_id = response
        .get("approval_id")
        .and_then(Json::as_str)
        .expect("approval");
    let approval = response.get("approval").expect("approval");
    assert_eq!(
        approval.get("run_id").and_then(Json::as_str),
        Some(run_id.as_str())
    );
    let target = harness.app_data().join("skills/scheduled-skill");
    assert!(!target.exists());
    assert_still_pending(&harness, approval_id, &target);
    let (status, decided) = harness.decide(approval_id, "approve_once");
    assert_eq!(status, 200, "{decided}");
    assert!(target.join("SKILL.md").is_file());
}
