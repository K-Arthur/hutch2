use hutch_daemon::json::Json;

use crate::harness::Harness;

fn new_skill_body(run_id: &str, skill_id: &str, files: Vec<Json>) -> Json {
    Json::object(vec![
        ("run_id", Json::string(run_id)),
        ("kind", Json::string("new_skill")),
        ("skill_id", Json::string(skill_id)),
        ("files", Json::Array(files)),
    ])
}

fn file(path: &str, content: &str) -> Json {
    Json::object(vec![
        ("path", Json::string(path)),
        ("content", Json::string(content)),
    ])
}

fn memory_file_body(run_id: &str, extra: Option<(&str, &str)>) -> Json {
    let mut entries = vec![
        ("run_id".to_string(), Json::string(run_id)),
        ("kind".to_string(), Json::string("memory_edit")),
        ("content".to_string(), Json::string("bad")),
    ];
    if let Some((key, value)) = extra {
        entries.push((key.to_string(), Json::string(value)));
    }
    Json::Object(entries)
}

fn assert_no_proposals(harness: &Harness) {
    assert!(
        harness
            .store()
            .records()
            .expect("records")
            .iter()
            .all(|record| record.get("source").and_then(Json::as_str) != Some("hutch:proposals"))
    );
}

fn bad_cases(run_id: &str) -> Vec<(Json, u16)> {
    vec![
        (
            new_skill_body(
                run_id,
                "escape",
                vec![
                    file("SKILL.md", "---\nname: Escape\n---\nok\n"),
                    file("../escape.md", "bad"),
                ],
            ),
            400,
        ),
        (
            new_skill_body(run_id, "no-md", vec![file("scripts/run.py", "print(1)\n")]),
            400,
        ),
        (
            new_skill_body(
                run_id,
                "../bad",
                vec![file("SKILL.md", "---\nname: B\n---\n")],
            ),
            400,
        ),
        (
            memory_file_body(run_id, Some(("file", "memory/bots/../about-you.md"))),
            400,
        ),
        (memory_file_body(run_id, Some(("surprise", "field"))), 400),
        (memory_file_body("run-that-does-not-exist", None), 404),
    ]
}

fn assert_existing_skill_conflict(harness: &Harness, run_id: &str) -> std::path::PathBuf {
    let taken = harness.app_data().join("skills/taken");
    std::fs::create_dir_all(&taken).expect("taken skill");
    std::fs::write(taken.join("SKILL.md"), "---\nname: Taken\n---\n").expect("taken md");
    let body = new_skill_body(
        run_id,
        "taken",
        vec![file("SKILL.md", "---\nname: Taken\n---\nother\n")],
    );
    let (status, response) = harness.submit(&body);
    assert_eq!(status, 409, "{response}");
    assert_eq!(
        response.get("code").and_then(Json::as_str),
        Some("skill_exists")
    );
    taken
}

#[test]
fn invalid_or_unsafe_proposals_are_rejected_before_any_write() {
    let harness = Harness::new("proposals-invalid", 60);
    let run_id = harness.create_run("try invalid drafts", "run-key-adversarial");
    for (body, expected) in bad_cases(&run_id) {
        let (status, response) = harness.submit(&body);
        assert_eq!(status, expected, "{body} -> {response}");
    }
    let taken = assert_existing_skill_conflict(&harness, &run_id);
    assert!(!harness.app_data().join("skills/escape").exists());
    assert!(!harness.app_data().join("escape.md").exists());
    assert_no_proposals(&harness);
    assert_eq!(
        std::fs::read_to_string(taken.join("SKILL.md")).expect("taken"),
        "---\nname: Taken\n---\n"
    );
}

#[test]
fn approve_class_is_refused_and_the_proposal_remains_pending() {
    let harness = Harness::new("proposals-class", 60);
    let run_id = harness.create_run("create a skill", "run-key-class");
    let body = new_skill_body(
        &run_id,
        "once-only",
        vec![file("SKILL.md", "---\nname: Once Only\n---\nbody\n")],
    );
    let (status, response) = harness.submit(&body);
    assert_eq!(status, 201, "{response}");
    let approval_id = response
        .get("approval_id")
        .and_then(Json::as_str)
        .expect("approval");
    let (status, problem) = harness.decide(approval_id, "approve_class");
    assert_eq!(status, 409, "{problem}");
    assert_eq!(
        problem.get("code").and_then(Json::as_str),
        Some("proposal_requires_once")
    );
    let (_, approval) = harness.get(&format!("/v1/approvals/{approval_id}"));
    assert_eq!(
        approval.get("state").and_then(Json::as_str),
        Some("pending")
    );
    assert!(!harness.app_data().join("skills/once-only").exists());
}

#[test]
fn a_stale_skill_edit_is_refused_and_the_users_file_is_left_alone() {
    let harness = Harness::new("proposals-stale", 60);
    let root = harness.app_data().join("skills/notes");
    std::fs::create_dir_all(&root).expect("skill dir");
    std::fs::write(root.join("SKILL.md"), "---\nname: Notes\n---\nold\n").expect("md");
    let run_id = harness.create_run("edit my skill", "run-key-stale");
    let body = Json::object(vec![
        ("run_id", Json::string(&run_id)),
        ("kind", Json::string("skill_edit")),
        ("skill_id", Json::string("notes")),
        ("path", Json::string("SKILL.md")),
        ("content", Json::string("---\nname: Notes\n---\nnew\n")),
    ]);
    let (status, response) = harness.submit(&body);
    assert_eq!(status, 201, "{response}");
    let approval_id = response
        .get("approval_id")
        .and_then(Json::as_str)
        .expect("approval");
    std::fs::write(root.join("SKILL.md"), "USER-HAND-EDIT\n").expect("user edit");
    let (status, problem) = harness.decide(approval_id, "approve_once");
    assert_eq!(status, 409, "{problem}");
    assert_eq!(
        problem.get("code").and_then(Json::as_str),
        Some("proposal_stale")
    );
    assert_eq!(
        std::fs::read_to_string(root.join("SKILL.md")).expect("read"),
        "USER-HAND-EDIT\n"
    );
    let (_, approval) = harness.get(&format!("/v1/approvals/{approval_id}"));
    assert_eq!(
        approval.get("state").and_then(Json::as_str),
        Some("pending")
    );
}
