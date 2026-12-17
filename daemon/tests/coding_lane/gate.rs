use hutch_daemon::json::{self, Json};

use crate::checks::{assert_lossless, run_id};
use crate::support::{CALCULATOR_FIXED, CALCULATOR_TEST, Harness, run_state};

const FAKE_GATE: &str = include_str!("fake_gate.py");
const CHECKS: &str = r#"{"lint":[],"test":[["python3","-B","-m","unittest"]]}"#;

fn gate_record(records: &[Json], run_id: &str) -> Json {
    records
        .iter()
        .find(|record| {
            record.get("run_id").and_then(Json::as_str) == Some(run_id)
                && record.get("source").and_then(Json::as_str) == Some("hutch:coding")
                && record
                    .get("raw")
                    .and_then(|raw| raw.get("artifact_kind"))
                    .and_then(Json::as_str)
                    == Some("coding_checks")
        })
        .and_then(|record| record.get("raw").cloned())
        .expect("coding checks record")
}

fn prompt_texts(harness: &Harness, run_id: &str) -> Vec<String> {
    let path = harness
        .app_data
        .join("coding/runs")
        .join(run_id)
        .join("trace.jsonl");
    let text = std::fs::read_to_string(path).expect("trace");
    text.lines()
        .filter_map(|line| json::parse(line).ok())
        .filter(|entry| {
            entry.get("direction").and_then(Json::as_str) == Some("out")
                && entry
                    .get("message")
                    .and_then(|message| message.get("method"))
                    .and_then(Json::as_str)
                    == Some("session/prompt")
        })
        .map(|entry| entry.to_string())
        .collect()
}

#[test]
fn failing_check_is_fed_back_fixed_within_the_bound_and_self_review_is_recorded() {
    let harness = Harness::new("coding-gate-fix", FAKE_GATE);
    std::fs::create_dir_all(harness.workspace.join(".hutch")).expect("checks dir");
    std::fs::write(harness.workspace.join(".hutch/checks.json"), CHECKS).expect("checks");
    let run = harness.start_coding("Fix the planted bug in calculator.py.", "idem-gate-fix-1");
    let id = run_id(&run);
    let detail = harness.wait_terminal(&id);
    assert_eq!(run_state(&detail), "completed", "{detail}");
    assert_eq!(
        std::fs::read(harness.workspace.join("calculator.py")).expect("calculator"),
        CALCULATOR_FIXED.as_bytes()
    );
    assert_eq!(
        std::fs::read(harness.workspace.join("test_calculator.py")).expect("tests"),
        CALCULATOR_TEST.as_bytes()
    );
    let records = harness.store().records().expect("records");
    let gate = gate_record(&records, &id);
    assert_gate_passed(&gate);
    assert_feedback_was_sent(&harness, &id);
    assert_lossless(&harness, &detail, &id);
}

fn assert_gate_passed(gate: &Json) {
    assert_eq!(gate.get("configured").and_then(Json::as_bool), Some(true));
    assert_eq!(gate.get("passed").and_then(Json::as_bool), Some(true));
    assert_eq!(gate.get("max_fix_attempts").and_then(Json::as_u32), Some(2));
    assert_attempts(gate);
    let checks = gate.get("checks").and_then(Json::as_array).expect("checks");
    assert!(
        checks
            .iter()
            .all(|check| check.get("passed").and_then(Json::as_bool) == Some(true))
    );
    assert_review(gate.get("self_review").expect("self review"));
}

fn assert_attempts(gate: &Json) {
    let attempts = gate
        .get("fix_attempts")
        .and_then(Json::as_array)
        .expect("fix attempts");
    assert_eq!(attempts.len(), 1);
    assert_eq!(
        attempts[0].get("reason").and_then(Json::as_str),
        Some("checks_failed")
    );
}

fn assert_review(review: &Json) {
    assert_eq!(
        review.get("agent_prompted").and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(
        review.get("agent_passed").and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(review.get("passed").and_then(Json::as_bool), Some(true));
    let deterministic = review.get("deterministic").expect("deterministic facts");
    assert_eq!(
        deterministic
            .get("test_files_unchanged")
            .and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(
        deterministic
            .get("scratch_files")
            .and_then(Json::as_array)
            .map(<[Json]>::len),
        Some(0)
    );
    assert!(
        deterministic
            .get("reproduction_rerun")
            .and_then(Json::as_array)
            .is_some_and(|results| {
                results
                    .iter()
                    .all(|result| result.get("passed").and_then(Json::as_bool) == Some(true))
            })
    );
}

fn assert_feedback_was_sent(harness: &Harness, id: &str) {
    let prompts = prompt_texts(harness, id);
    assert_eq!(prompts.len(), 3, "{prompts:?}");
    assert!(prompts[1].contains("Checks failed"), "{}", prompts[1]);
    assert!(prompts[2].contains("SELF_REVIEW"), "{}", prompts[2]);
}

#[test]
fn workspace_without_configured_commands_records_the_plain_statement_and_completes() {
    let harness = Harness::new("coding-gate-none", FAKE_GATE);
    let run = harness.start_coding("Fix the planted bug in calculator.py.", "idem-gate-none-1");
    let id = run_id(&run);
    let detail = harness.wait_terminal(&id);
    assert_eq!(run_state(&detail), "completed");
    assert_eq!(
        std::fs::read(harness.workspace.join("calculator.py")).expect("calculator"),
        CALCULATOR_FIXED.as_bytes()
    );
    let records = harness.store().records().expect("records");
    let gate = gate_record(&records, &id);
    assert_eq!(gate.get("configured").and_then(Json::as_bool), Some(false));
    assert_eq!(gate.get("passed").and_then(Json::as_bool), Some(true));
    assert_eq!(
        gate.get("statement").and_then(Json::as_str),
        Some("no lint or test commands configured for this workspace")
    );
    assert_eq!(
        gate.get("fix_attempts")
            .and_then(Json::as_array)
            .map(<[Json]>::len),
        Some(0)
    );
    assert_lossless(&harness, &detail, &id);
}
