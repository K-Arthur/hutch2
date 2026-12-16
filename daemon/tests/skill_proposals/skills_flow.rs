use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::policy::PolicyGate;
use hutch_daemon::skills::{self, gate, runner};
use hutch_daemon::store::Store;

use crate::harness::Harness;

pub(super) const SKILL_MD: &str = "---\nname: Clean Notes\ndescription: Clean a notes folder.\nallowed-tools: shell\n---\n\nRun the clean script.\n";
const SCRIPT: &str = "print('CLEAN-NOTES-RUN')\n";

fn new_skill_body(run_id: &str, skill_id: &str) -> Json {
    Json::object(vec![
        ("run_id", Json::string(run_id)),
        ("kind", Json::string("new_skill")),
        ("skill_id", Json::string(skill_id)),
        (
            "files",
            Json::Array(vec![
                file("SKILL.md", SKILL_MD),
                file("scripts/run.py", SCRIPT),
            ]),
        ),
    ])
}

fn file(path: &str, content: &str) -> Json {
    Json::object(vec![
        ("path", Json::string(path)),
        ("content", Json::string(content)),
    ])
}

pub(super) fn approval_of(response: &Json) -> &Json {
    response.get("approval").expect("approval")
}

pub(super) fn pending_approval_id(response: &Json, tool: &str) -> String {
    assert_eq!(
        response.get("state").and_then(Json::as_str),
        Some("pending")
    );
    let approval = approval_of(response);
    assert_eq!(
        approval
            .get("action")
            .and_then(|action| action.get("tool"))
            .and_then(Json::as_str),
        Some(tool)
    );
    assert_eq!(
        approval
            .get("action")
            .and_then(|action| action.get("class"))
            .and_then(Json::as_str),
        Some("write")
    );
    approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string()
}

fn proposal_record(store: &Store, proposal_id: &str) -> Json {
    store
        .records()
        .expect("records")
        .into_iter()
        .find(|record| {
            record.get("source").and_then(Json::as_str) == Some("hutch:proposals")
                && record
                    .get("raw")
                    .and_then(|raw| raw.get("proposal_id"))
                    .and_then(Json::as_str)
                    == Some(proposal_id)
                && record
                    .get("raw")
                    .and_then(|raw| raw.get("event"))
                    .and_then(Json::as_str)
                    == Some("proposed")
        })
        .expect("proposal record")
}

fn assert_new_skill_rendering(response: &Json) {
    let command = approval_of(response)
        .get("command")
        .and_then(Json::as_str)
        .expect("approval command");
    assert!(command.contains("=== SKILL.md ==="), "{command}");
    assert!(command.contains("=== scripts/run.py ==="), "{command}");
    assert!(command.contains("CLEAN-NOTES-RUN"), "{command}");
    let diff = response.get("diff").expect("diff");
    assert_eq!(
        diff.get("artifact_kind").and_then(Json::as_str),
        Some("proposal_diff")
    );
    assert!(
        diff.get("files")
            .and_then(Json::as_array)
            .is_some_and(|files| files.len() == 2)
    );
    assert!(
        diff.get("files")
            .and_then(Json::as_array)
            .and_then(|files| files.first())
            .and_then(|file| file.get("hunks"))
            .and_then(Json::as_array)
            .is_some_and(|hunks| !hunks.is_empty())
    );
}

fn run_script(
    harness: &Harness,
    store: &Arc<Store>,
    gate: &Arc<PolicyGate>,
    run_id: &str,
    skill_id: &str,
) -> Result<hutch_daemon::tools::CallResult, String> {
    runner::invoke_script(runner::ScriptTask {
        app_data: harness.app_data(),
        store: Arc::clone(store),
        gate: Arc::clone(gate),
        run_id,
        skill_id,
        script_name: "run",
        args: &[],
    })
}

fn assert_skill_write_recorded(store: &Store, approval_id: &str) {
    let written = store
        .records()
        .expect("records")
        .into_iter()
        .find(|record| {
            record.get("type").and_then(Json::as_str) == Some("tool.executed")
                && record
                    .get("payload")
                    .and_then(|payload| payload.get("tool_name"))
                    .and_then(Json::as_str)
                    == Some("skill.write")
        })
        .expect("skill write transcript event");
    assert_eq!(
        written
            .get("payload")
            .and_then(|payload| payload.get("receipt"))
            .and_then(|receipt| receipt.get("approval_id"))
            .and_then(Json::as_str),
        Some(approval_id)
    );
}

fn approve_and_gate(harness: &Harness, approval_id: &str) -> (Arc<Store>, Arc<PolicyGate>) {
    let (status, decided) = harness.decide(approval_id, "approve_once");
    assert_eq!(status, 200, "{decided}");
    let store = harness.store();
    let skill = skills::load_skill(harness.app_data(), "clean-notes").expect("skill loads");
    assert!(!gate::gate_status(&store, &skill).expect("gate").passed);
    let policy_gate =
        Arc::new(PolicyGate::open(harness.app_data(), Arc::clone(&store)).expect("gate"));
    (store, policy_gate)
}

#[test]
fn approved_skill_is_written_then_runs_through_the_first_use_gate() {
    let harness = Harness::new("proposals-approve", 60);
    harness.write_bot("default", &["skill.clean-notes.run"]);
    let run_id = harness.create_run("sort my notes into one summary", "run-key-0001");
    let (status, response) = harness.submit(&new_skill_body(&run_id, "clean-notes"));
    assert_eq!(status, 201, "{response}");
    let approval_id = pending_approval_id(&response, "proposal.skill.create");
    assert_new_skill_rendering(&response);
    assert!(!harness.app_data().join("skills/clean-notes").exists());
    let prospect = proposal_record(
        &harness.store(),
        response
            .get("proposal_id")
            .and_then(Json::as_str)
            .expect("proposal id"),
    );
    assert_eq!(
        prospect
            .get("raw")
            .and_then(|raw| raw.get("run_type"))
            .and_then(Json::as_str),
        Some("interactive")
    );
    let (store, policy_gate) = approve_and_gate(&harness, &approval_id);
    assert_eq!(
        std::fs::read_to_string(harness.app_data().join("skills/clean-notes/scripts/run.py"))
            .expect("script"),
        SCRIPT
    );
    let skill = skills::load_skill(harness.app_data(), "clean-notes").expect("skill loads");
    let blocked = run_script(&harness, &store, &policy_gate, &run_id, "clean-notes");
    assert!(
        blocked.is_err(),
        "the first-use gate did not block the skill"
    );
    gate::pass_gate(&store, &skill, &skill.digest).expect("pass gate");
    let result = run_script(&harness, &store, &policy_gate, &run_id, "clean-notes")
        .expect("approved skill runs after gate");
    assert!(result.output.expect("output").contains("CLEAN-NOTES-RUN"));
    assert_skill_write_recorded(&store, &approval_id);
}
