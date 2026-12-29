//! `/v1/conversations` end to end over the channel, against a fake engine
//! that keeps sessions across restarts and answers "ACK <n>" where n counts
//! the session's turns, so a right number proves the history carried over.

#[path = "support/mod.rs"]
mod support;

#[path = "conversations_support/mod.rs"]
mod conversations_support;

use conversations_support::{Harness, text};
use hutch_daemon::json::Json;

fn agent(text: &str) -> (String, String) {
    ("agent".to_string(), text.to_string())
}

fn user(text: &str) -> (String, String) {
    ("user".to_string(), text.to_string())
}

#[test]
fn a_dm_follow_up_carries_the_history_across_a_daemon_restart() {
    let mut h = Harness::new("conv-restart");
    let id = h.create_dm("create-dm-0001");
    let (status, posted) = h.post(&id, "post-one-0001", "one");
    assert_eq!(status, 202, "{posted}");
    h.wait_replies(&id, 1);
    h.post(&id, "post-two-0001", "two");
    h.wait_replies(&id, 2);
    h.restart();
    h.post(&id, "post-three-01", "three");
    let messages = h.wait_replies(&id, 3);
    assert_eq!(
        messages,
        vec![
            user("one"),
            agent("ACK 1"),
            user("two"),
            agent("ACK 2"),
            user("three"),
            agent("ACK 3")
        ]
    );
    let reopened = h.records("session.reopened");
    assert_eq!(reopened.len(), 1, "one reopen after the restart");
    let replayed = reopened[0]
        .get("payload")
        .and_then(|payload| payload.get("replayed"))
        .and_then(Json::as_u64);
    assert_eq!(replayed, Some(4));
    assert_eq!(h.records("session.opened").len(), 1);
    assert_eq!(
        h.records("run.ended").len(),
        3,
        "replayed turns are not stored again"
    );
}

#[test]
fn posting_is_idempotent_and_a_busy_agent_queues_instead_of_refusing() {
    let h = Harness::new("conv-queue");
    let id = h.create_dm("create-dm-0002");
    let (status, first) = h.post(&id, "post-hold-0002", "HOLD");
    assert_eq!(status, 202, "{first}");
    let (_, replay) = h.post(&id, "post-hold-0002", "HOLD");
    assert_eq!(text(&replay, "message_id"), text(&first, "message_id"));
    let (status, second) = h.post(&id, "post-next-0002", "after");
    assert_eq!(status, 202, "a second message waits: {second}");
    let (_, view) = h.call("GET", &format!("/v1/conversations/{id}"), None, "");
    let states: Vec<String> = view
        .get("open_turns")
        .and_then(Json::as_array)
        .map(|turns| turns.iter().map(|turn| text(turn, "state")).collect())
        .unwrap_or_default();
    assert_eq!(states.len(), 2, "{view}");
    assert!(states.contains(&"queued".to_string()), "{view}");
    let (status, cancelled) = h.call("POST", &format!("/v1/conversations/{id}/cancel"), None, "");
    assert_eq!(status, 202, "{cancelled}");
    assert_eq!(
        cancelled
            .get("dropped_turns")
            .and_then(Json::as_array)
            .map(|items| items.len()),
        Some(1),
        "{cancelled}"
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while h.records("turn.ended").len() < 2 && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let reasons: Vec<String> = h
        .records("turn.ended")
        .iter()
        .filter_map(|record| {
            record
                .get("payload")
                .map(|payload| text(payload, "stop_reason"))
        })
        .collect();
    assert_eq!(
        reasons,
        vec!["dropped".to_string(), "cancelled".to_string()]
    );
    assert_eq!(
        h.messages(&id)
            .iter()
            .filter(|(author, _)| author == "user")
            .count(),
        2
    );
}

#[test]
fn conversations_list_rename_archive_and_refuse_posts_while_archived() {
    let h = Harness::new("conv-list");
    let first = h.create_dm("create-dm-0003");
    let second = h.create_dm("create-dm-0004");
    let (status, renamed) = h.call(
        "PATCH",
        &format!("/v1/conversations/{first}"),
        Some("rename-0003"),
        r#"{"title":"Friday plan"}"#,
    );
    assert_eq!(
        (status, text(&renamed, "title").as_str()),
        (200, "Friday plan")
    );
    let (status, _) = h.call(
        "PATCH",
        &format!("/v1/conversations/{second}"),
        Some("archive-0004"),
        r#"{"archived":true}"#,
    );
    assert_eq!(status, 200);
    let ids = |query: &str| -> Vec<String> {
        let (_, page) = h.call("GET", &format!("/v1/conversations{query}"), None, "");
        page.get("items")
            .and_then(Json::as_array)
            .map(|items| items.iter().map(|item| text(item, "id")).collect())
            .unwrap_or_default()
    };
    assert_eq!(ids(""), vec![first.clone()]);
    assert_eq!(ids("?archived=true"), vec![second.clone()]);
    assert_eq!(ids("?archived=all&limit=1").len(), 1);
    let (status, refused) = h.post(&second, "post-archived-1", "hello");
    assert_eq!(
        (status, text(&refused, "code").as_str()),
        (409, "conversation_archived")
    );
    let (status, missing) = h.call("GET", "/v1/conversations/conv-missing", None, "");
    assert_eq!(
        (status, text(&missing, "code").as_str()),
        (404, "conversation_not_found")
    );
    let (status, _) = h.call("POST", "/v1/conversations", None, r#"{"kind":"dm"}"#);
    assert_eq!(status, 400, "an Idempotency-Key is required");
    let (status, group) = h.call(
        "POST",
        "/v1/conversations",
        Some("create-group-1"),
        r#"{"kind":"group"}"#,
    );
    assert_eq!(
        (status, text(&group, "code").as_str()),
        (400, "lead_required"),
        "a group needs its lead"
    );
}

#[test]
fn clients_cannot_create_routine_conversations() {
    let h = Harness::new("conv-kinds");
    let (status, routine) = h.call(
        "POST",
        "/v1/conversations",
        Some("create-routine-1"),
        r#"{"kind":"routine"}"#,
    );
    assert_eq!(
        (status, text(&routine, "code").as_str()),
        (400, "unsupported_kind")
    );
}

#[test]
fn the_event_stream_resumes_after_a_conv_seq() {
    let h = Harness::new("conv-events");
    let id = h.create_dm("create-dm-0005");
    h.post(&id, "post-events-05", "one");
    h.wait_replies(&id, 1);
    let all = h.stream_until(&id, 0, "turn.ended");
    assert!(all.contains("conversation.created"), "{all}");
    assert!(all.contains("message.posted"), "{all}");
    let resumed = h.stream_until(&id, 2, "turn.ended");
    assert!(!resumed.contains("conversation.created"), "{resumed}");
    assert!(resumed.contains("turn.started"), "{resumed}");
}

fn telegram(message: &str) -> hutch_daemon::channels::Incoming {
    hutch_daemon::channels::Incoming {
        channel: "telegram".to_string(),
        sender: "42".to_string(),
        conversation_key: "telegram:42:7".to_string(),
        message_id: "m-1".to_string(),
        message: message.to_string(),
        target: hutch_daemon::channels::ChannelTarget {
            chat_id: "7".to_string(),
            message_id: "m-1".to_string(),
            subject: None,
            references: Vec::new(),
        },
    }
}

#[test]
fn a_channel_message_during_a_desktop_turn_is_queued_and_answered() {
    let h = Harness::new("conv-channel");
    let dm = h.create_dm("create-dm-0006");
    h.post(&dm, "post-hold-0006", "HOLD");
    let wait = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while h.records("turn.started").is_empty() && std::time::Instant::now() < wait {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let replies = h.channel().channel_message(telegram("check the inbox"));
    assert_eq!(replies.len(), 1, "{replies:?}");
    assert!(replies[0].contains("queued"), "{replies:?}");
    let (_, page) = h.call("GET", "/v1/conversations?kind=channel", None, "");
    let channel = page
        .get("items")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .map(|item| text(item, "id"))
        .expect("the peer's channel conversation");
    h.call("POST", &format!("/v1/conversations/{dm}/cancel"), None, "");
    let messages = h.wait_replies(&channel, 1);
    assert_eq!(
        messages,
        vec![
            ("peer".to_string(), "check the inbox".to_string()),
            agent("ACK 1")
        ]
    );
    let channel_records: Vec<Json> = h
        .records_unmapped("hutch:channel")
        .into_iter()
        .filter(|record| {
            record
                .get("raw")
                .and_then(|raw| raw.get("job_chat_id"))
                .and_then(Json::as_str)
                == Some(format!("job-{channel}").as_str())
        })
        .collect();
    assert_eq!(
        channel_records.len(),
        1,
        "the run carries the job chat record"
    );
}

/// A run started the old way, outside any conversation, waited to its end.
fn legacy_run(h: &Harness, key: &str, prompt: &str) -> String {
    let body = Json::object(vec![("prompt", Json::string(prompt))]).to_string();
    let (status, run) = h.call("POST", "/v1/runs", Some(key), &body);
    assert_eq!(status, 201, "{run}");
    let id = text(&run, "id");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !h
        .records("run.ended")
        .iter()
        .any(|r| r.get("run_id").and_then(Json::as_str) == Some(id.as_str()))
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    id
}

#[test]
fn desktop_chats_import_once_and_the_next_turn_carries_their_history() {
    let h = Harness::new("conv-import");
    let runs = [
        legacy_run(&h, "legacy-run-0001", "first question"),
        legacy_run(&h, "legacy-run-0002", "second question"),
    ];
    let body = format!(
        r#"{{"source":"desktop","chats":[{{"id":"local-1","title":"Old chat","assistant_id":"default","linked_run_ids":["{}","{}"]}}]}}"#,
        runs[0], runs[1]
    );
    let (status, report) = h.call(
        "POST",
        "/v1/conversations/import",
        Some("import-0001"),
        &body,
    );
    assert_eq!(status, 200, "{report}");
    let imported = report
        .get("imported")
        .and_then(Json::as_array)
        .expect("imported");
    let id = text(&imported[0], "conversation_id");
    let (_, again) = h.call(
        "POST",
        "/v1/conversations/import",
        Some("import-0002"),
        &body,
    );
    assert_eq!(
        again
            .get("already_imported")
            .and_then(Json::as_array)
            .map(|a| a.len()),
        Some(1)
    );
    assert_eq!(
        h.messages(&id),
        vec![
            user("first question"),
            agent("ACK 1"),
            user("second question"),
            agent("ACK 1")
        ]
    );
    h.post(&id, "post-after-import", "and now?");
    let messages = h.wait_replies(&id, 3);
    assert_eq!(
        messages.last(),
        Some(&agent("ACK 1")),
        "a new session for the imported chat"
    );
    let saved = std::fs::read_to_string(h.dir.path().join("sessions.json")).expect("fake sessions");
    assert!(
        saved.contains("Earlier in this conversation"),
        "the new session was seeded: {saved}"
    );
    assert!(saved.contains("second question"), "{saved}");
}

#[test]
fn a_daemon_restart_marks_the_live_run_interrupted_and_ends_its_turn() {
    let mut h = Harness::new("conv-interrupted");
    let id = h.create_dm("create-dm-interrupted");
    let (status, posted) = h.post(&id, "post-hold-interrupted", "HOLD");
    assert_eq!(status, 202, "{posted}");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while h.records("turn.started").is_empty() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let started = h.records("turn.started");
    let run_id = started
        .first()
        .and_then(|record| record.get("payload"))
        .and_then(|payload| payload.get("run_id"))
        .and_then(Json::as_str)
        .expect("run id")
        .to_string();
    h.crash_restart();
    let (status, run) = h.call("GET", &format!("/v1/runs/{run_id}"), None, "");
    assert_eq!(status, 200, "{run}");
    assert_eq!(
        run.get("state").and_then(Json::as_str),
        Some("interrupted"),
        "{run}"
    );
    let ended = h.records("turn.ended");
    assert_eq!(
        ended
            .first()
            .and_then(|record| record.get("payload"))
            .and_then(|payload| payload.get("stop_reason"))
            .and_then(Json::as_str),
        Some("error"),
        "{ended:?}"
    );
    let (_, view) = h.call("GET", &format!("/v1/conversations/{id}"), None, "");
    assert!(
        view.get("open_turns")
            .and_then(Json::as_array)
            .is_some_and(<[Json]>::is_empty),
        "{view}"
    );
}
