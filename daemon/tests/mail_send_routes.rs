//! Draft validation, parked email sends and duplicate-send prevention over the
//! real daemon routes and approval queue.

#[path = "support/mod.rs"]
mod support;

#[path = "studio_support/mod.rs"]
mod studio;

#[path = "mail_support/mod.rs"]
mod mail_support;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use hutch_daemon::json::Json;
use mail_support::{all_capabilities, decide, field, seed_imap_account, wait_for};
use studio::{Harness, TOKEN, get_json, patch_json, post_json};

fn create_draft(harness: &Harness, body: Vec<(&str, Json)>) -> (u16, Json) {
    post_json(harness.port, "/v1/mail/drafts", &Json::object(body))
}

#[test]
fn draft_validation_rejects_bad_input() {
    let harness = Harness::new("mail-draft-validation");
    seed_imap_account(&harness, "acct-test", all_capabilities(false, false));
    let (status, bad) = create_draft(
        &harness,
        vec![
            ("account_id", Json::string("acct-test")),
            ("to", Json::Array(vec![Json::string("bad address")])),
            ("subject", Json::string("Hi")),
            ("body", Json::string("Body")),
        ],
    );
    assert_eq!(status, 400, "{bad}");
    let (status, injection) = create_draft(
        &harness,
        vec![
            ("account_id", Json::string("acct-test")),
            ("to", Json::Array(vec![Json::string("you@example.test")])),
            ("subject", Json::string("Hi\r\nBcc: attacker@example.test")),
            ("body", Json::string("Body")),
        ],
    );
    assert_eq!(status, 400, "{injection}");
    let (status, outside) = create_draft(
        &harness,
        vec![
            ("account_id", Json::string("acct-test")),
            ("to", Json::Array(vec![Json::string("you@example.test")])),
            ("subject", Json::string("Hi")),
            ("body", Json::string("Body")),
            (
                "attachments",
                Json::Array(vec![Json::string("/etc/hostname")]),
            ),
        ],
    );
    assert_eq!(status, 400, "{outside}");
}

#[test]
fn draft_attachments_are_confined_and_hashed() {
    let harness = Harness::new("mail-draft-attachment");
    seed_imap_account(&harness, "acct-test", all_capabilities(false, false));
    harness.write_file("reports/note.txt", b"hello attachment");
    let (status, draft) = create_draft(&harness, attachment_draft_body());
    assert_eq!(status, 201, "{draft}");
    assert_eq!(
        draft.get("to").and_then(Json::as_array).unwrap()[0].as_str(),
        Some("you@example.test")
    );
    let attachment = &draft.get("attachments").and_then(Json::as_array).unwrap()[0];
    assert!(
        attachment.get("stored_name").is_none(),
        "internal path must not be returned"
    );
    assert_eq!(
        attachment.get("size_bytes").and_then(Json::as_u64),
        Some(16)
    );
    assert!(attachment.get("sha256").and_then(Json::as_str).is_some());
}

fn attachment_draft_body() -> Vec<(&'static str, Json)> {
    vec![
        ("account_id", Json::string("acct-test")),
        (
            "to",
            Json::Array(vec![Json::string("You <you@example.test>")]),
        ),
        ("cc", Json::Array(vec![Json::string("copy@example.test")])),
        ("subject", Json::string("Quarterly report")),
        ("body", Json::string("Please review the report.")),
        (
            "attachments",
            Json::Array(vec![Json::string("reports/note.txt")]),
        ),
        ("intent", Json::string("send the quarterly report")),
    ]
}

#[test]
fn request_send_parks_review_and_deny_leaves_draft_editable() {
    let harness = Harness::new("mail-deny");
    seed_imap_account(&harness, "acct-test", all_capabilities(false, false));
    let port = harness.port;
    harness.write_file("reports/note.txt", b"hello attachment");
    let (_, draft) = create_draft(&harness, attachment_draft_body());
    let draft_id = field(&draft, "id").to_string();
    let (status, requested) = post_json(
        port,
        &format!("/v1/mail/drafts/{draft_id}/request-send"),
        &Json::object(vec![]),
    );
    assert_eq!(status, 200, "{requested}");
    let approval_id = field(&requested, "approval_id").to_string();
    assert_review_payload(&requested);
    let (_, replay) = post_json(
        port,
        &format!("/v1/mail/drafts/{draft_id}/request-send"),
        &Json::object(vec![]),
    );
    assert_eq!(field(&replay, "approval_id"), approval_id);
    let (status, locked) = patch_json(
        port,
        &format!("/v1/mail/drafts/{draft_id}"),
        &Json::object(vec![("subject", Json::string("Changed"))]),
    );
    assert_eq!(status, 409, "{locked}");
    assert_eq!(field(&locked, "code"), "draft_locked");
    let (status, denied) = decide(port, &approval_id, "deny", "mail-deny-key-1");
    assert_eq!(status, 200, "{denied}");
    let restored = wait_for(Duration::from_secs(3), || {
        let (_, view) = get_json(port, &format!("/v1/mail/drafts/{draft_id}"));
        field(&view, "state") == "draft"
            && view
                .get("last_send")
                .and_then(|item| item.get("state"))
                .and_then(Json::as_str)
                == Some("denied")
    });
    assert!(restored, "deny should restore the draft without sending");
    let (status, edited) = patch_json(
        port,
        &format!("/v1/mail/drafts/{draft_id}"),
        &Json::object(vec![("subject", Json::string("Quarterly report v2"))]),
    );
    assert_eq!(status, 200, "{edited}");
}

fn assert_review_payload(requested: &Json) {
    let approval = requested.get("approval").expect("approval");
    assert_eq!(field(approval, "state"), "pending");
    let options: Vec<&str> = approval
        .get("options")
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .filter_map(|item| item.get("decision").and_then(Json::as_str))
        .collect();
    assert_eq!(options, vec!["approve_once", "deny"]);
    let review = field(requested.get("review").unwrap(), "text");
    assert!(review.contains("From: me@example.test"));
    assert!(review.contains("To: you@example.test"));
    assert!(review.contains("Cc: copy@example.test"));
    assert!(review.contains("Subject: Quarterly report"));
    assert!(
        review.contains("note.txt")
            && review.contains("Payload sha256:")
            && review.contains("Please review")
    );
}

#[test]
fn approve_once_network_uncertainty_blocks_duplicate_send_and_refuses_unsupported_actions() {
    let harness = Harness::new("mail-approve");
    seed_imap_account(&harness, "acct-test", all_capabilities(false, false));
    let port = harness.port;
    let (_, draft) = create_draft(
        &harness,
        vec![
            ("account_id", Json::string("acct-test")),
            ("to", Json::Array(vec![Json::string("you@example.test")])),
            ("subject", Json::string("Note")),
            ("body", Json::string("Body")),
        ],
    );
    let draft_id = field(&draft, "id").to_string();
    let (_, requested) = post_json(
        port,
        &format!("/v1/mail/drafts/{draft_id}/request-send"),
        &Json::object(vec![]),
    );
    let approval_id = field(&requested, "approval_id").to_string();
    let (status, approved) = decide(port, &approval_id, "approve_once", "mail-approve-key-2");
    assert_eq!(status, 200, "{approved}");
    let unknown = wait_for(Duration::from_secs(10), || {
        let (_, view) = get_json(port, &format!("/v1/mail/drafts/{draft_id}"));
        field(&view, "state") == "send_unknown"
    });
    assert!(
        unknown,
        "closed loopback ports must leave an unknown outcome, not a fake success"
    );
    let (status, blocked) = post_json(
        port,
        &format!("/v1/mail/drafts/{draft_id}/request-send"),
        &Json::object(vec![]),
    );
    assert_eq!(status, 409, "{blocked}");
    assert_eq!(field(&blocked, "code"), "send_outcome_unknown");
    let sends =
        std::fs::read_to_string(harness.app_data.join("mail/sends.json")).expect("sends ledger");
    let sends_doc = hutch_daemon::json::parse(&sends).expect("ledger json");
    let records = sends_doc.get("sends").and_then(Json::as_array).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(field(&records[0], "state"), "unknown");
    assert_actions_refused(port);
}

fn assert_actions_refused(port: u16) {
    let (status, unsupported) = post_json(
        port,
        "/v1/mail/actions",
        &Json::object(vec![
            ("account_id", Json::string("acct-test")),
            ("action", Json::string("label")),
            ("message_ids", Json::Array(vec![Json::string("INBOX:1")])),
            ("label", Json::string("Work")),
        ]),
    );
    assert_eq!(status, 409, "{unsupported}");
    assert_eq!(field(&unsupported, "code"), "capability_unsupported");
    let (status, missing) = post_json(
        port,
        "/v1/mail/actions",
        &Json::object(vec![
            ("account_id", Json::string("acct-test")),
            ("action", Json::string("archive")),
        ]),
    );
    assert_eq!(status, 400, "{missing}");
}

#[test]
fn mail_events_stream_reports_live_and_past_state_without_secrets() {
    let harness = Harness::new("mail-events");
    seed_imap_account(&harness, "acct-test", all_capabilities(false, false));
    let port = harness.port;
    let _ = create_draft(
        &harness,
        vec![
            ("account_id", Json::string("acct-test")),
            ("subject", Json::string("Events")),
            ("body", Json::string("Body")),
        ],
    );
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect events");
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("timeout");
    let request = format!(
        "GET /v1/mail/events?after=0 HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).expect("write");
    let mut text = String::new();
    for _ in 0..6 {
        let mut buffer = [0u8; 2048];
        let read = stream.read(&mut buffer).expect("read events");
        if read == 0 {
            break;
        }
        text.push_str(&String::from_utf8_lossy(&buffer[..read]));
        if text.contains("event: mail.") {
            break;
        }
    }
    assert!(text.contains("text/event-stream"), "{text}");
    assert!(text.contains("event: mail."), "{text}");
    assert!(!text.contains("mailbox-secret-password"));
}
