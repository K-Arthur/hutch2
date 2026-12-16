use hutch_daemon::json::Json;
use hutch_daemon::skills;

use crate::harness::Harness;
use crate::skills_flow::{SKILL_MD, approval_of, pending_approval_id};

#[test]
fn a_demonstrated_flow_becomes_the_same_kind_of_proposal() {
    let harness = Harness::new("proposals-demo", 60);
    let run_id = harness.create_run("watch me tidy the desk", "run-key-0002");
    let body = Json::object(vec![
        ("run_id", Json::string(&run_id)),
        ("kind", Json::string("new_skill")),
        ("origin", Json::string("demonstration")),
        ("skill_id", Json::string("tidy-desk")),
        (
            "demonstration",
            Json::object(vec![
                ("name", Json::string("Tidy Desk")),
                ("description", Json::string("Tidy the desk after work")),
                (
                    "steps",
                    Json::Array(vec![
                        Json::string("Collect loose papers"),
                        Json::string("File them in the tray"),
                    ]),
                ),
            ]),
        ),
    ]);
    let (status, response) = harness.submit(&body);
    assert_eq!(status, 201, "{response}");
    let approval_id = pending_approval_id(&response, "proposal.skill.create");
    let command = approval_of(&response)
        .get("command")
        .and_then(Json::as_str)
        .expect("command");
    assert!(command.contains("1. Collect loose papers"), "{command}");
    assert!(command.contains("2. File them in the tray"), "{command}");
    assert_eq!(
        response.get("origin").and_then(Json::as_str),
        Some("demonstration")
    );
    assert!(!harness.app_data().join("skills/tidy-desk").exists());
    let (status, _) = harness.decide(&approval_id, "approve_once");
    assert_eq!(status, 200);
    let skill = skills::load_skill(harness.app_data(), "tidy-desk").expect("demonstrated skill");
    assert_eq!(skill.name, "Tidy Desk");
    assert!(skill.instructions.contains("Collect loose papers"));
}

#[test]
fn a_skill_edit_parks_with_a_readable_diff_and_applies_on_approval() {
    let harness = Harness::new("proposals-skill-edit", 60);
    let root = harness.app_data().join("skills/notes");
    std::fs::create_dir_all(&root).expect("skill dir");
    std::fs::write(root.join("SKILL.md"), SKILL_MD).expect("skill md");
    let run_id = harness.create_run("improve my notes skill", "run-key-0003");
    let changed = SKILL_MD.replace("Run the clean script.", "Run the clean script slowly.");
    let body = Json::object(vec![
        ("run_id", Json::string(&run_id)),
        ("kind", Json::string("skill_edit")),
        ("skill_id", Json::string("notes")),
        ("path", Json::string("SKILL.md")),
        ("content", Json::string(&changed)),
    ]);
    let (status, response) = harness.submit(&body);
    assert_eq!(status, 201, "{response}");
    let approval_id = pending_approval_id(&response, "proposal.skill.edit");
    let command = approval_of(&response)
        .get("command")
        .and_then(Json::as_str)
        .expect("diff");
    assert!(command.contains("-Run the clean script."), "{command}");
    assert!(
        command.contains("+Run the clean script slowly."),
        "{command}"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("SKILL.md")).expect("read"),
        SKILL_MD
    );
    let (status, _) = harness.decide(&approval_id, "approve_once");
    assert_eq!(status, 200);
    assert_eq!(
        std::fs::read_to_string(root.join("SKILL.md")).expect("read"),
        changed
    );
    let skill = skills::load_skill(harness.app_data(), "notes").expect("edited skill loads");
    assert!(skill.instructions.contains("slowly"));
}
