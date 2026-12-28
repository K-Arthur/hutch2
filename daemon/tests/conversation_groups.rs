//! Group conversations end to end over the channel, against the session
//! fake: a person's message goes to the lead or the mentioned agents, an
//! agent's mention hands the next agent a turn in its own engine session,
//! and the roster changes through the participant routes.

#[path = "support/mod.rs"]
mod support;

#[path = "conversations_support/mod.rs"]
mod conversations_support;

use conversations_support::{Harness, text};
use hutch_daemon::json::Json;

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

fn group(h: &Harness) -> String {
    for id in ["writer", "editor", "checker"] {
        make_agent(h, id);
    }
    let (status, created) = h.call(
        "POST",
        "/v1/conversations",
        Some("create-group-01"),
        r#"{"kind":"group","title":"Launch","lead_agent_id":"writer","member_ids":["editor","checker"]}"#,
    );
    assert_eq!(status, 201, "{created}");
    assert_eq!(text(&created, "mention_rule"), "lead");
    text(&created, "id")
}

fn authors(h: &Harness, id: &str) -> Vec<String> {
    let (_, page) = h.call(
        "GET",
        &format!("/v1/conversations/{id}/messages?limit=200"),
        None,
        "",
    );
    page.get("items")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    let author = item.get("author");
                    format!(
                        "{}:{}",
                        author
                            .and_then(|a| a.get("kind"))
                            .and_then(Json::as_str)
                            .unwrap_or(""),
                        author
                            .and_then(|a| a.get("id"))
                            .and_then(Json::as_str)
                            .unwrap_or("")
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_group_answers_through_the_lead_and_hands_off_by_mention() {
    let h = Harness::new("conv-group");
    let id = group(&h);
    let (status, posted) = h.post(&id, "group-post-001", "Draft it RELAY:editor");
    assert_eq!(status, 202, "{posted}");
    let turns = posted.get("turns").and_then(Json::as_array).expect("turns");
    assert_eq!(text(&turns[0], "agent_id"), "writer");
    let messages = h.wait_replies(&id, 2);
    assert_eq!(
        messages[1].1, "ACK 1 @editor",
        "the lead mentions the editor"
    );
    assert_eq!(
        authors(&h, &id),
        vec!["user:", "agent:writer", "agent:editor"],
        "the editor answered in its own session and mentioned only itself"
    );
    let opened = h.records("session.opened");
    assert_eq!(opened.len(), 2, "one engine session per agent");
    let started = h.records("run.started");
    let origins: Vec<String> = started
        .iter()
        .filter_map(|record| {
            record
                .get("source")
                .and_then(|s| s.get("ref"))
                .and_then(Json::as_str)
        })
        .map(str::to_string)
        .collect();
    let first = posted
        .get("message_id")
        .and_then(Json::as_str)
        .expect("message id");
    assert!(
        origins
            .iter()
            .all(|origin| *origin == format!("conversation:{id}:{first}")),
        "both runs carry the person's message as their origin: {origins:?}"
    );

    let (status, mentioned) = h.post(&id, "group-post-002", "@checker your view?");
    assert_eq!(status, 202, "{mentioned}");
    let turns = mentioned
        .get("turns")
        .and_then(Json::as_array)
        .expect("turns");
    assert_eq!(turns.len(), 1);
    assert_eq!(text(&turns[0], "agent_id"), "checker");
    h.wait_replies(&id, 3);
}

#[test]
fn the_roster_changes_through_the_participant_routes() {
    let h = Harness::new("conv-group-roster");
    let id = group(&h);
    make_agent(&h, "designer");
    let (status, added) = h.call(
        "POST",
        &format!("/v1/conversations/{id}/participants"),
        Some("add-designer-1"),
        r#"{"agent_id":"designer"}"#,
    );
    assert_eq!(status, 200, "{added}");
    let (status, refused) = h.call(
        "DELETE",
        &format!("/v1/conversations/{id}/participants/writer"),
        None,
        "",
    );
    assert_eq!(
        (status, text(&refused, "code")),
        (409, "lead_cannot_leave".to_string())
    );
    let (status, led) = h.call(
        "PATCH",
        &format!("/v1/conversations/{id}"),
        Some("lead-editor-01"),
        r#"{"lead_agent_id":"editor"}"#,
    );
    assert_eq!(status, 200, "{led}");
    let (status, removed) = h.call(
        "DELETE",
        &format!("/v1/conversations/{id}/participants/writer"),
        None,
        "",
    );
    assert_eq!(status, 200, "{removed}");
    let roles: Vec<(String, String)> = removed
        .get("participants")
        .and_then(Json::as_array)
        .expect("participants")
        .iter()
        .map(|item| (text(item, "id"), text(item, "role")))
        .collect();
    assert_eq!(
        roles,
        vec![
            ("editor".to_string(), "lead".to_string()),
            ("checker".to_string(), "member".to_string()),
            ("designer".to_string(), "member".to_string()),
        ]
    );
    let (status, dm) = h.call(
        "POST",
        "/v1/conversations/x/participants",
        Some("add-missing-1"),
        r#"{"agent_id":"designer"}"#,
    );
    assert_eq!(status, 404, "{dm}");
}
