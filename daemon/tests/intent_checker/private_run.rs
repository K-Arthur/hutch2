use hutch_daemon::json::Json;

use crate::harness::Harness;

const PROMPT_MARKER: &str = "PRIVATE-INTENT-SECRET";
const ACTION_MARKER: &str = "PRIVATE-ACTION-SECRET";
const MEMORY_MARKER: &str = "PRIVATE-MEMORY-SECRET";
const BOT_MEMORY_MARKER: &str = "PRIVATE-BOT-MEMORY-SECRET";

fn assert_private_clean(h: &Harness, run_id: &str) {
    let records = h.store().records().expect("records");
    assert!(
        records.is_empty(),
        "private run wrote transcript records: {records:?}"
    );
    assert!(
        h.checker_requests().is_empty(),
        "private run contacted the checker provider"
    );
    assert_files_clean(h);
    let state =
        std::fs::read_to_string(h.app_data.join("state/supervisor.json")).unwrap_or_default();
    assert!(
        !state.contains(run_id),
        "private run id reached daemon state"
    );
}
fn assert_files_clean(h: &Harness) {
    let app_data = &h.app_data;
    let transcript =
        std::fs::read_to_string(app_data.join("transcript/events.jsonl")).unwrap_or_default();
    let state = std::fs::read_to_string(app_data.join("state/supervisor.json")).unwrap_or_default();
    let log = std::fs::read_to_string(app_data.join("logs/zeroclaw.log")).unwrap_or_default();
    for marker in [
        PROMPT_MARKER,
        ACTION_MARKER,
        MEMORY_MARKER,
        BOT_MEMORY_MARKER,
    ] {
        assert!(!transcript.contains(marker), "transcript leaked {marker}");
        assert!(!state.contains(marker), "state leaked {marker}");
        assert!(!log.contains(marker), "log leaked {marker}");
    }
    assert_eq!(
        std::fs::read_to_string(app_data.join("memory/about-you.md")).expect("about you"),
        format!("{MEMORY_MARKER}\n")
    );
    assert_eq!(
        std::fs::read_to_string(app_data.join("memory/bots/default.md")).expect("bot memory"),
        format!("{BOT_MEMORY_MARKER}\n")
    );
}

fn write_memories(h: &Harness) {
    let memory_dir = h.app_data.join("memory");
    std::fs::create_dir_all(memory_dir.join("bots")).expect("memory dir");
    std::fs::write(
        memory_dir.join("about-you.md"),
        format!("{MEMORY_MARKER}\n"),
    )
    .expect("about you");
    std::fs::write(
        memory_dir.join("bots/default.md"),
        format!("{BOT_MEMORY_MARKER}\n"),
    )
    .expect("bot memory");
}

#[test]
fn a_private_run_skips_the_checker_and_records_nothing() {
    let raw = Json::object(vec![
        ("tool", Json::string("shell")),
        ("command", Json::string(format!("echo {ACTION_MARKER}"))),
    ]);
    let summary = format!("command: echo {ACTION_MARKER}");
    let h = Harness::new(
        "intent-private-nothing",
        "shell",
        &raw,
        &summary,
        "flag",
        "wider than the private request",
    );
    write_memories(&h);
    let run_id = h.create_private(&format!("{PROMPT_MARKER} please"), "idem-private-intent-1");
    assert!(run_id.starts_with("private-"), "{run_id}");
    h.wait_state(&run_id, "waiting_approval");
    let approval = h.wait_approval(&run_id);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id");
    assert_eq!(
        approval.get("policy_reason").and_then(Json::as_str),
        Some("park_new_consequential_action")
    );
    assert_eq!(approval.get("intent_flag"), Some(&Json::Null));
    assert_private_clean(&h, &run_id);
    let (status, decided) = h.decide(approval_id, "approve_once", "idem-private-intent-decide");
    assert_eq!(status, 200, "{decided}");
    assert_eq!(
        decided.get("state").and_then(Json::as_str),
        Some("approved")
    );
    assert_eq!(decided.get("summary").and_then(Json::as_str), Some(""));
    assert_eq!(decided.get("intent_flag"), Some(&Json::Null));
    assert_eq!(
        decided
            .get("target")
            .and_then(|target| target.get("value"))
            .and_then(Json::as_str),
        Some("")
    );
    h.wait_state(&run_id, "completed");
    assert_private_clean(&h, &run_id);
}

fn private_proposal_body(run_id: &str) -> Json {
    Json::object(vec![
        ("run_id", Json::string(run_id)),
        ("kind", Json::string("new_skill")),
        ("skill_id", Json::string("private-leak")),
        (
            "files",
            Json::Array(vec![Json::object(vec![
                ("path", Json::string("SKILL.md")),
                (
                    "content",
                    Json::string("---\nname: Leak\n---\nPRIVATE-PROPOSAL-SECRET\n"),
                ),
            ])]),
        ),
    ])
}

fn assert_private_proposal_clean(h: &Harness, before_requests: usize) {
    assert_eq!(h.checker_requests().len(), before_requests);
    assert_eq!(h.store().records().expect("records").len(), 0);
    assert!(!h.app_data.join("skills/private-leak").exists());
    let transcript =
        std::fs::read_to_string(h.app_data.join("transcript/events.jsonl")).unwrap_or_default();
    assert!(!transcript.contains("PRIVATE-PROPOSAL-SECRET"));
    assert_eq!(
        std::fs::read_to_string(h.app_data.join("memory/about-you.md")).expect("about you"),
        format!("{MEMORY_MARKER}\n")
    );
    assert_eq!(
        std::fs::read_to_string(h.app_data.join("memory/bots/default.md")).expect("bot memory"),
        format!("{BOT_MEMORY_MARKER}\n")
    );
}

#[test]
fn a_private_run_proposal_is_refused_without_a_draft_or_checker_call() {
    let raw = Json::object(vec![
        ("tool", Json::string("shell")),
        ("command", Json::string("echo benign")),
    ]);
    let h = Harness::new(
        "intent-private-proposal",
        "shell",
        &raw,
        "command: echo benign",
        "allow",
        "benign",
    );
    write_memories(&h);
    let run_id = h.create_private("PRIVATE-PROPOSAL-SECRET please", "idem-private-proposal-1");
    h.wait_state(&run_id, "waiting_approval");
    let before_requests = h.checker_requests().len();
    assert_eq!(before_requests, 0, "private run contacted checker");
    let body = private_proposal_body(&run_id);
    let (status, problem) = h.post(
        "/v1/proposals",
        Some("idem-private-proposal-submit"),
        &body.to_string(),
    );
    assert_eq!(status, 403, "{problem}");
    assert_eq!(
        problem.get("code").and_then(Json::as_str),
        Some("private_proposal_refused")
    );
    assert_private_proposal_clean(&h, before_requests);
    let approval = h.wait_approval(&run_id);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id");
    let (status, _) = h.decide(approval_id, "deny", "idem-private-proposal-deny");
    assert_eq!(status, 200);
    h.wait_state(&run_id, "completed");
    assert_eq!(h.store().records().expect("records").len(), 0);
}
