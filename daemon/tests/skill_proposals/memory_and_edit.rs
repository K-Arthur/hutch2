use hutch_daemon::json::Json;
use hutch_daemon::store::Store;

use crate::harness::Harness;

fn memory_body(run_id: &str, content: &str) -> Json {
    Json::object(vec![
        ("run_id", Json::string(run_id)),
        ("kind", Json::string("memory_edit")),
        ("content", Json::string(content)),
    ])
}

fn write_memory(harness: &Harness, text: &str) {
    let path = harness.app_data().join("memory/bots/default.md");
    std::fs::create_dir_all(path.parent().expect("parent")).expect("memory dir");
    std::fs::write(path, text).expect("memory file");
}

fn memory_record(store: &Store, type_name: &str, tool: &str) -> Option<Json> {
    store
        .records()
        .expect("records")
        .into_iter()
        .find(|record| {
            record.get("type").and_then(Json::as_str) == Some(type_name)
                && record
                    .get("payload")
                    .and_then(|payload| payload.get("tool_name"))
                    .and_then(Json::as_str)
                    == Some(tool)
        })
}

fn disposed_disposition(store: &Store, proposal_id: &str) -> String {
    store
        .records()
        .expect("records")
        .into_iter()
        .find_map(|record| {
            if record.get("source").and_then(Json::as_str) != Some("hutch:proposals") {
                return None;
            }
            let raw = record.get("raw")?;
            if raw.get("event").and_then(Json::as_str) != Some("disposed") {
                return None;
            }
            if raw.get("proposal_id").and_then(Json::as_str) != Some(proposal_id) {
                return None;
            }
            raw.get("disposition")
                .and_then(Json::as_str)
                .map(str::to_string)
        })
        .expect("disposed record")
}

fn assert_memory_write_events(harness: &Harness, approval_id: &str) {
    let store = harness.store();
    let proposed = memory_record(&store, "tool.proposed", "memory.write").expect("proposed event");
    assert_eq!(
        proposed
            .get("payload")
            .and_then(|payload| payload.get("raw_input"))
            .and_then(|input| input.get("file"))
            .and_then(Json::as_str),
        Some("memory/bots/default.md")
    );
    let executed = memory_record(&store, "tool.executed", "memory.write").expect("executed event");
    let receipt = executed
        .get("payload")
        .and_then(|payload| payload.get("receipt"))
        .expect("receipt");
    assert_eq!(
        receipt.get("target").and_then(Json::as_str),
        Some("memory/bots/default.md")
    );
    let output = receipt
        .get("output")
        .and_then(Json::as_str)
        .expect("output");
    assert!(output.contains("+ BETA-DONE"), "{output}");
    assert_eq!(
        receipt.get("approval_id").and_then(Json::as_str),
        Some(approval_id)
    );
}

fn assert_no_write_events(store: &Store) {
    assert!(store.records().expect("records").iter().all(|record| {
        if record.get("type").and_then(Json::as_str) == Some("tool.executed") {
            let tool = record
                .get("payload")
                .and_then(|payload| payload.get("tool_name"))
                .and_then(Json::as_str);
            !matches!(tool, Some("memory.write" | "skill.write" | "skill.edit"))
        } else {
            true
        }
    }));
}

#[test]
fn memory_edit_parks_with_diff_and_applies_only_on_approval_as_s19_events() {
    let harness = Harness::new("proposals-memory", 60);
    write_memory(&harness, "ALPHA-MEMORY\n");
    let run_id = harness.create_run("remember that beta is done", "run-key-0004");
    let (status, response) = harness.submit(&memory_body(&run_id, "ALPHA-MEMORY\nBETA-DONE\n"));
    assert_eq!(status, 201, "{response}");
    let approval = response.get("approval").expect("approval");
    assert_eq!(
        approval
            .get("action")
            .and_then(|action| action.get("tool"))
            .and_then(Json::as_str),
        Some("proposal.memory.edit")
    );
    assert_eq!(
        approval
            .get("target")
            .and_then(|target| target.get("value"))
            .and_then(Json::as_str),
        Some("memory/bots/default.md")
    );
    let command = approval
        .get("command")
        .and_then(Json::as_str)
        .expect("diff");
    assert!(
        command.contains("+BETA-DONE") && command.contains("ALPHA-MEMORY"),
        "{command}"
    );
    let approval_id = approval.get("id").and_then(Json::as_str).expect("id");
    let file = harness.app_data().join("memory/bots/default.md");
    assert_eq!(
        std::fs::read_to_string(&file).expect("read"),
        "ALPHA-MEMORY\n"
    );
    assert!(memory_record(&harness.store(), "tool.proposed", "memory.write").is_none());
    let (status, decided) = harness.decide(approval_id, "approve_once");
    assert_eq!(status, 200, "{decided}");
    assert_eq!(
        std::fs::read_to_string(&file).expect("read"),
        "ALPHA-MEMORY\nBETA-DONE\n"
    );
    assert_memory_write_events(&harness, approval_id);
    let proposal_id = response
        .get("proposal_id")
        .and_then(Json::as_str)
        .expect("proposal id");
    assert_eq!(
        disposed_disposition(&harness.store(), proposal_id),
        "applied"
    );
}

#[test]
fn denied_proposal_leaves_no_file_and_no_memory_change() {
    let harness = Harness::new("proposals-deny", 60);
    write_memory(&harness, "BEFORE-MEMORY\n");
    let run_id = harness.create_run("try a new skill", "run-key-0005");
    let skill_body = Json::object(vec![
        ("run_id", Json::string(&run_id)),
        ("kind", Json::string("new_skill")),
        ("skill_id", Json::string("denied-skill")),
        (
            "files",
            Json::Array(vec![Json::object(vec![
                ("path", Json::string("SKILL.md")),
                (
                    "content",
                    Json::string("---\nname: Denied\n---\nnever written\n"),
                ),
            ])]),
        ),
    ]);
    let (status, response) = harness.submit(&skill_body);
    assert_eq!(status, 201, "{response}");
    let skill_approval = response
        .get("approval_id")
        .and_then(Json::as_str)
        .expect("approval");
    let skill_proposal = response
        .get("proposal_id")
        .and_then(Json::as_str)
        .expect("proposal");
    let (status, denied) = harness.decide(skill_approval, "deny");
    assert_eq!(status, 200, "{denied}");
    assert_eq!(denied.get("state").and_then(Json::as_str), Some("denied"));
    assert!(!harness.app_data().join("skills/denied-skill").exists());
    let (status, response) = harness.submit(&memory_body(&run_id, "AFTER-MEMORY\n"));
    assert_eq!(status, 201, "{response}");
    let memory_approval = response
        .get("approval_id")
        .and_then(Json::as_str)
        .expect("approval");
    let memory_proposal = response
        .get("proposal_id")
        .and_then(Json::as_str)
        .expect("proposal");
    let (status, denied) = harness.decide(memory_approval, "deny");
    assert_eq!(status, 200, "{denied}");
    assert_eq!(
        std::fs::read_to_string(harness.app_data().join("memory/bots/default.md")).expect("read"),
        "BEFORE-MEMORY\n"
    );
    let store = harness.store();
    assert!(memory_record(&store, "tool.proposed", "memory.write").is_none());
    assert_no_write_events(&store);
    assert_eq!(disposed_disposition(&store, skill_proposal), "denied");
    assert_eq!(disposed_disposition(&store, memory_proposal), "denied");
}
