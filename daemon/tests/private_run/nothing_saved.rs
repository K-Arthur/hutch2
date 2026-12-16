use hutch_daemon::json::Json;

use crate::harness::{APPROVAL_SCRIPT, Harness};

struct Scenario {
    harness: Harness,
    run_id: String,
    approval_id: String,
}

fn start(name: &str) -> Scenario {
    let harness = Harness::new(name, APPROVAL_SCRIPT);
    let app_data = harness.app_data().to_path_buf();
    std::fs::create_dir_all(app_data.join("memory/bots")).expect("memory dir");
    std::fs::write(app_data.join("memory/about-you.md"), "ABOUT-YOU-SECRET\n").expect("about you");
    std::fs::write(
        app_data.join("memory/bots/default.md"),
        "BOT-MEMORY-SECRET\n",
    )
    .expect("bot memory");
    let (status, run) = harness.create_private("PROMPT-SECRET please", "private-run-key-0001");
    assert_eq!(status, 201, "{run}");
    let run_id = run
        .get("id")
        .and_then(Json::as_str)
        .expect("run id")
        .to_string();
    assert!(run_id.starts_with("private-"), "{run_id}");
    let approval = harness.wait_for_pending(&run_id);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    Scenario {
        harness,
        run_id,
        approval_id,
    }
}

fn assert_live_assembly(scenario: &Scenario) {
    let detail = scenario
        .harness
        .get_ok(&format!("/v1/runs/{}/detail", scenario.run_id));
    let live = detail.to_string();
    assert!(live.contains("ECHO:PROMPT-SECRET"), "{live}");
    assert!(live.contains("ASSISTANT-SECRET"), "{live}");
    assert!(!live.contains("ABOUT-YOU-SECRET"), "{live}");
    assert!(!live.contains("BOT-MEMORY-SECRET"), "{live}");
}

fn decide_and_finish(scenario: &Scenario) -> Json {
    let approval = scenario.harness.wait_for_pending(&scenario.run_id);
    assert_eq!(
        approval.get("state").and_then(Json::as_str),
        Some("pending")
    );
    assert_eq!(
        approval.get("summary").and_then(Json::as_str),
        Some("command: echo hi")
    );
    let (status, decided) = scenario
        .harness
        .decide(&scenario.approval_id, "private-decision-key-0001");
    assert_eq!(status, 200, "{decided}");
    assert_eq!(
        decided.get("state").and_then(Json::as_str),
        Some("approved")
    );
    assert_eq!(decided.get("summary").and_then(Json::as_str), Some(""));
    assert_eq!(
        decided
            .get("target")
            .and_then(|target| target.get("value"))
            .and_then(Json::as_str),
        Some("")
    );
    assert!(matches!(decided.get("command"), Some(Json::Null) | None));
    scenario.harness.wait_for_terminal(&scenario.run_id)
}

fn assert_run_terminal(run: &Json) {
    assert_eq!(run.get("state").and_then(Json::as_str), Some("completed"));
    assert_eq!(run.get("prompt").and_then(Json::as_str), Some(""));
    let cost = run.get("cost").expect("cost");
    assert_eq!(
        cost.get("known").and_then(Json::as_bool),
        Some(false),
        "no model call was made, so the run cost is not a computed zero"
    );
    assert!(matches!(cost.get("amount_usd"), Some(Json::Null)));
}

fn assert_store_and_files(scenario: &Scenario) {
    let app_data = scenario.harness.app_data();
    let store = scenario.harness.open_store();
    assert!(
        store.records().expect("records").is_empty(),
        "a private run wrote a transcript record"
    );
    let transcript =
        std::fs::read_to_string(app_data.join("transcript/events.jsonl")).unwrap_or_default();
    for marker in [
        "PROMPT-SECRET",
        "ASSISTANT-SECRET",
        "ABOUT-YOU-SECRET",
        "BOT-MEMORY-SECRET",
    ] {
        assert!(!transcript.contains(marker), "store leaked {marker}");
    }
    assert_eq!(
        std::fs::read_to_string(app_data.join("memory/about-you.md")).expect("about you"),
        "ABOUT-YOU-SECRET\n"
    );
    assert_eq!(
        std::fs::read_to_string(app_data.join("memory/bots/default.md")).expect("bot memory"),
        "BOT-MEMORY-SECRET\n"
    );
    let state = std::fs::read_to_string(app_data.join("state/supervisor.json")).unwrap_or_default();
    assert!(
        !state.contains(&scenario.run_id),
        "the private run id reached the persisted daemon state"
    );
    let log = std::fs::read_to_string(app_data.join("logs/zeroclaw.log")).unwrap_or_default();
    for marker in ["PROMPT-SECRET", "ASSISTANT-SECRET", "BOT-MEMORY-SECRET"] {
        assert!(!log.contains(marker), "daemon log leaked {marker}");
    }
}

fn assert_invisible(scenario: &Scenario) {
    let harness = &scenario.harness;
    let runs = harness.get_ok("/v1/runs");
    assert!(
        runs.as_array().expect("runs").is_empty(),
        "a private run was listed"
    );
    let transcript = harness.get_ok(&format!("/v1/runs/{}/transcript", scenario.run_id));
    assert!(
        transcript
            .get("events")
            .and_then(Json::as_array)
            .expect("events")
            .is_empty()
    );
    assert!(
        transcript
            .get("unmapped")
            .and_then(Json::as_array)
            .expect("unmapped")
            .is_empty()
    );
    let (status, _) = harness.get(&format!("/v1/approvals/{}", scenario.approval_id));
    assert_eq!(status, 404, "a terminal private approval outlived its run");
    let now = hutch_daemon::time::now_rfc3339();
    let window = hutch_daemon::brief::BriefWindow {
        scheduled_for: now.clone(),
        scheduled_for_local: now.clone(),
        timezone: "UTC".to_string(),
        prepared_at: now,
        skipped_occurrences: 0,
        start_epoch: 0,
        end_epoch: i64::MAX,
    };
    let records = harness.open_store().records().expect("records");
    let brief = hutch_daemon::brief::build(&records, &window).expect("brief");
    for field in ["priorities", "overnight_changes", "waiting_approvals"] {
        assert!(
            brief
                .get(field)
                .and_then(Json::as_array)
                .expect(field)
                .is_empty(),
            "the brief carried {field} for a private run"
        );
    }
}

#[test]
fn a_private_run_parks_decides_and_leaves_only_memory() {
    let scenario = start("private-nothing");
    assert_live_assembly(&scenario);
    let run = decide_and_finish(&scenario);
    assert_run_terminal(&run);
    assert_store_and_files(&scenario);
    assert_invisible(&scenario);
}
