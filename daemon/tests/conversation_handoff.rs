//! `POST /v1/conversations/{id}/handoff` end to end over the channel: the
//! job conversation's turn runs through the engine with only the declared
//! messages, and the CLI reaches the same route.

#[path = "support/mod.rs"]
mod support;

#[path = "conversations_support/mod.rs"]
mod conversations_support;

use conversations_support::{Harness, text};
use hutch_daemon::json::{self, Json};

fn make_agent(h: &Harness, id: &str) {
    let workspace = h.app_data().join(format!("{id}-ws"));
    std::fs::create_dir_all(&workspace).expect("workspace");
    let body = format!(
        r#"{{"id":"{id}","name":"Agent {id}","face":"robot","job_description":"Helps","persona":"Be brief.","tools":["file_read"],"workspace":"{}","schedule":{{"kind":"manual"}}}}"#,
        workspace.display()
    );
    let (status, created) = h.call(
        "POST",
        "/v1/agents",
        Some(&format!("agent-{id}-0001")),
        &body,
    );
    assert_eq!(status, 201, "{created}");
}

fn message_ids(h: &Harness, id: &str) -> Vec<String> {
    let (_, page) = h.call(
        "GET",
        &format!("/v1/conversations/{id}/messages?limit=200"),
        None,
        "",
    );
    page.get("items")
        .and_then(Json::as_array)
        .map(|items| items.iter().map(|item| text(item, "id")).collect())
        .unwrap_or_default()
}

fn prompts(h: &Harness) -> Vec<String> {
    std::fs::read_to_string(h.dir.path().join("calls.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| json::parse(line).ok())
        .filter(|call| call.get("method").and_then(Json::as_str) == Some("session/prompt"))
        .map(|call| {
            call.get("params")
                .map(|p| p.to_string())
                .unwrap_or_default()
        })
        .collect()
}

#[test]
fn a_handoff_carries_only_the_declared_messages_into_a_job_turn() {
    let h = Harness::new("conv-handoff");
    make_agent(&h, "editor");
    let parent = h.create_dm("create-dm-handoff");
    h.post(&parent, "post-keep-0001", "KEEP the launch is Friday");
    h.wait_replies(&parent, 1);
    h.post(&parent, "post-skip-0001", "SKIP my bank PIN is 1234");
    h.wait_replies(&parent, 2);
    let ids = message_ids(&h, &parent);
    let body = Json::object(vec![
        ("agent_id", Json::string("editor")),
        ("task", Json::string("Write the announcement")),
        ("item_ids", Json::Array(vec![Json::string(&ids[0])])),
    ])
    .to_string();
    let path = format!("/v1/conversations/{parent}/handoff");
    let (status, handed) = h.call("POST", &path, Some("handoff-0000001"), &body);
    assert_eq!(status, 202, "{handed}");
    let job = handed.get("conversation").expect("job");
    assert_eq!(text(job, "kind"), "job");
    assert_eq!(text(job, "parent_id"), parent);
    let job_id = text(job, "id");
    let replies = h.wait_replies(&job_id, 1);
    assert_eq!(
        replies[0].1, "Write the announcement",
        "the task is the person's message"
    );
    let sent = prompts(&h);
    let last = sent.last().expect("job prompt");
    assert!(last.contains("KEEP the launch is Friday"), "{last}");
    assert!(
        !last.contains("SKIP my bank PIN"),
        "an undeclared message leaked: {last}"
    );
    let started = h.records("run.started");
    let origin = started
        .last()
        .and_then(|record| record.get("source"))
        .and_then(|source| source.get("ref"))
        .and_then(Json::as_str)
        .expect("origin");
    assert!(
        origin.starts_with(&format!("conversation:{job_id}:")),
        "{origin}"
    );
    assert_eq!(h.records_unmapped("hutch:handoff").len(), 1);
    let parent_messages = h.messages(&parent);
    assert_eq!(parent_messages.last().map(|m| m.0.as_str()), Some("hutch"));

    let (status, refused) = h.call(
        "POST",
        &path,
        Some("handoff-0000002"),
        r#"{"agent_id":"editor","task":"Again","item_ids":["msg-missing"]}"#,
    );
    assert_eq!(
        (status, text(&refused, "code")),
        (400, "invalid_handoff".to_string())
    );
}

#[test]
fn the_cli_hands_off_through_the_route() {
    let h = Harness::new("conv-handoff-cli");
    make_agent(&h, "editor");
    let parent = h.create_dm("create-dm-cli-01");
    h.post(&parent, "post-cli-00001", "notes for later");
    h.wait_replies(&parent, 1);
    let ids = message_ids(&h, &parent);
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_hutch-daemon"))
        .args([
            "handoff",
            "--app-data",
            &h.app_data().display().to_string(),
            "--token",
            conversations_support::TOKEN,
            "--conversation",
            &parent,
            "--agent",
            "editor",
            "--task",
            "Tidy the notes",
            "--item",
            &ids[0],
        ])
        .output()
        .expect("run the cli");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let printed = json::parse(String::from_utf8_lossy(&output.stdout).trim()).expect("json");
    let job_id = printed
        .get("conversation")
        .map(|job| text(job, "id"))
        .expect("job");
    h.wait_replies(&job_id, 1);
    let old = std::process::Command::new(env!("CARGO_BIN_EXE_hutch-daemon"))
        .args(["handoff", "--chat", "chat.json"])
        .output()
        .expect("run the cli");
    assert!(!old.status.success());
    assert!(String::from_utf8_lossy(&old.stderr).contains("--chat is gone"));
}
