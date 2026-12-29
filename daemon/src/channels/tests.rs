use crate::json::Json;

use super::compose::compose_message;
use super::config::{self, ChannelsConfig, EmailSettings, TelegramSettings};
use super::identity;
use super::mail::{self, MailHeader};
use super::mime;
use super::records;

#[test]
fn pairing_rules_are_exact_and_never_wildcard() {
    assert!(identity::telegram_paired("111111", "111111"));
    assert!(!identity::telegram_paired("111111", "222222"));
    assert!(!identity::telegram_paired("111111", "@alice"));
    assert!(!identity::telegram_paired("*", "111111"));
    assert!(identity::email_paired(
        "Pair@Example.com",
        "pair@example.com"
    ));
    assert!(!identity::email_paired(
        "pair@example.com",
        "stranger@example.com"
    ));
}

#[test]
fn subject_marker_and_approval_shaped_replies() {
    assert!(identity::subject_allowed(None, "anything"));
    assert!(identity::subject_allowed(
        Some("[hutch]"),
        "[hutch] order desks"
    ));
    assert!(!identity::subject_allowed(Some("[hutch]"), "order desks"));
    for text in [
        "yes",
        "YES!",
        "y",
        "approve once",
        "Approve always",
        "deny",
        "no",
        "go ahead",
    ] {
        assert!(
            identity::is_approval_reply(text),
            "{text} should be approval-shaped"
        );
    }
    for text in [
        "find me standing desks",
        "write a summary",
        "compare warranties",
    ] {
        assert!(
            !identity::is_approval_reply(text),
            "{text} should not be approval-shaped"
        );
    }
}

#[test]
fn config_parses_pairing_and_rejects_unknown_fields() {
    let value = crate::json::parse(
        r#"{
          "version": 1,
          "telegram": {
            "enabled": true,
            "api_base_url": "http://127.0.0.1:9999",
            "credential_ref": "env:TOKEN",
            "paired_user_id": 111111,
            "chat_id": 5001,
            "approval_alerts": true,
            "poll_timeout_secs": 0
          },
          "email": {
            "enabled": true,
            "imap_host": "127.0.0.1",
            "imap_port": 143,
            "imap_tls": false,
            "folder": "INBOX",
            "username": "paired@example.com",
            "password_ref": "env:PASSWORD",
            "paired_address": "paired@example.com"
          }
        }"#,
    )
    .expect("parse config");
    let parsed = config::parse_config(&value).expect("valid config");
    assert_eq!(
        parsed
            .telegram
            .as_ref()
            .map(|item| item.paired_user_id.as_str()),
        Some("111111")
    );
    assert_eq!(
        parsed
            .telegram
            .as_ref()
            .and_then(|item| item.chat_id.as_deref()),
        Some("5001")
    );
    assert!(
        parsed
            .telegram
            .as_ref()
            .is_some_and(|item| item.approval_alerts)
    );
    assert_eq!(parsed.email.as_ref().map(|item| item.imap_port), Some(143));
    assert_eq!(
        parsed.email.as_ref().map(|item| item.poll_interval_ms),
        Some(1000)
    );
    let mut object = value.as_object().expect("object").to_vec();
    object.push(("surprise".to_string(), Json::from(true)));
    assert!(config::parse_config(&Json::Object(object)).is_err());
    let missing = crate::json::parse(r#"{"telegram":{"enabled":true}}"#).expect("parse");
    assert!(config::parse_config(&missing).is_err());
}

#[test]
fn config_round_trips_without_storing_secrets() {
    let dir = std::env::temp_dir().join(format!(
        "hutch-channel-config-{}-{}",
        std::process::id(),
        crate::time::unix_millis()
    ));
    let settings = ChannelsConfig {
        telegram: Some(TelegramSettings {
            enabled: true,
            api_base_url: "https://api.telegram.org".to_string(),
            credential_ref: "keychain:hutch/telegram/bot-token".to_string(),
            paired_user_id: "111111".to_string(),
            chat_id: Some("5001".to_string()),
            approval_alerts: true,
            poll_timeout_secs: 1,
        }),
        email: Some(EmailSettings {
            enabled: true,
            imap_host: "imap.example.com".to_string(),
            imap_port: 993,
            imap_tls: true,
            folder: "INBOX".to_string(),
            username: "paired@example.com".to_string(),
            password_ref: "keychain:hutch/email/password".to_string(),
            smtp_host: Some("smtp.example.com".to_string()),
            smtp_port: 465,
            smtp_tls: true,
            smtp_username: None,
            smtp_password_ref: None,
            from_address: Some("paired@example.com".to_string()),
            paired_address: "paired@example.com".to_string(),
            subject_marker: None,
            poll_interval_ms: 1000,
        }),
    };
    config::save_config(&dir, &settings).expect("save config");
    let text = std::fs::read_to_string(config::config_path(&dir)).expect("config text");
    assert!(
        !text.contains("bot-token\": \"") && text.contains("keychain:hutch/telegram/bot-token")
    );
    assert!(!text.contains("fixture-email-password"));
    let loaded = config::load_config(&dir).expect("load config");
    let loaded_tg = loaded.telegram.expect("telegram");
    assert_eq!(loaded_tg.paired_user_id, "111111");
    assert_eq!(loaded_tg.chat_id.as_deref(), Some("5001"));
    assert!(loaded_tg.approval_alerts);
    assert!(text.contains("\"version\":2"), "{text}");
    assert_eq!(loaded.email.expect("email").smtp_port, 465);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn channel_credentials_use_only_the_allowlisted_operations() {
    assert!(config::clear_credential("env:CHANNEL_TEST_TOKEN").is_ok());
    for error in [
        config::resolve_credential("keychain:hutch/openrouter").expect_err("cross-family"),
        config::clear_credential("keychain:hutch/openrouter").expect_err("cross-family"),
    ] {
        assert!(error.contains("channel_credential"), "{error}");
    }
}

#[test]
fn mime_parses_headers_text_and_transfers() {
    let raw = b"From: Paired <Paired@Example.com>\r\nSubject: Hello\r\nMessage-ID: <m1@example.com>\r\nReferences: <root@example.com> <m1@example.com>\r\n\r\nBody text";
    let headers = mime::header_map(raw);
    assert_eq!(headers.get("subject").map(String::as_str), Some("Hello"));
    assert_eq!(mail::sender_address(&headers["from"]), "paired@example.com");
    assert_eq!(mime::body_text(raw), "Body text");
    let header = MailHeader {
        uid: 3,
        from: "Paired <Paired@Example.com>".to_string(),
        subject: "Hello".to_string(),
        message_id: Some("m1@example.com".to_string()),
        in_reply_to: None,
        references: vec!["root@example.com".to_string(), "m1@example.com".to_string()],
    };
    assert_eq!(mail::thread_key(&header), "m1@example.com");
    assert_eq!(mail::message_id_for(3, &header), "m1@example.com");
    assert!(
        mime::body_text(b"Content-Transfer-Encoding: quoted-printable\r\n\r\nhello=20world")
            .contains("hello world")
    );
    let multipart = b"Content-Type: multipart/alternative; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nplain body\r\n--b\r\nContent-Type: text/html\r\n\r\n<p>html</p>\r\n--b--\r\n";
    assert_eq!(mime::body_text(multipart), "plain body");
}

#[test]
fn channel_records_project_jobs_and_refusals() {
    let raw = Json::object(vec![
        ("channel", Json::string("telegram")),
        ("conversation_key", Json::string("telegram:1:2")),
        ("job_chat_id", Json::string("job-channel-1")),
        ("title", Json::string("Find desks")),
        ("message", Json::string("Find desks")),
        ("target", Json::object(vec![("chat_id", Json::string("2"))])),
    ]);
    let message_record = Json::object(vec![
        ("record_kind", Json::string("unmapped")),
        ("source", Json::string("hutch:channel")),
        ("reason", Json::string("channel message")),
        ("run_id", Json::string("run-1")),
        ("raw", raw),
    ]);
    let records = vec![message_record];
    let job = records::find_job(&records, "telegram:1:2").expect("job");
    assert_eq!(job.job_chat_id, "job-channel-1");
    assert!(records::find_job(&records, "telegram:1:9").is_none());
    assert_eq!(
        records::trim_title("a very long title that gets cut", 10),
        "a very lo…"
    );
}

#[test]
fn pending_approval_projection_respects_decisions_and_run_end() {
    let requested = Json::object(vec![
        ("run_id", Json::string("run-1")),
        ("type", Json::string("approval.requested")),
        (
            "payload",
            Json::object(vec![
                ("approval_id", Json::string("approval-1")),
                ("summary", Json::string("command: rm -f disposable.txt")),
            ]),
        ),
    ]);
    let channel = Json::object(vec![
        ("record_kind", Json::string("unmapped")),
        ("source", Json::string("hutch:channel")),
        ("reason", Json::string("channel message")),
        ("run_id", Json::string("run-1")),
        (
            "raw",
            Json::object(vec![
                ("channel", Json::string("telegram")),
                ("conversation_key", Json::string("telegram:1:2")),
                ("job_chat_id", Json::string("job-channel-1")),
            ]),
        ),
    ]);
    let mut records = vec![channel, requested];
    let pending = records::pending_approvals(&records, "job-channel-1");
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].approval_id, "approval-1");
    records.push(Json::object(vec![
        ("run_id", Json::string("run-1")),
        ("type", Json::string("approval.decided")),
        (
            "payload",
            Json::object(vec![("approval_id", Json::string("approval-1"))]),
        ),
    ]));
    assert!(records::pending_approvals(&records, "job-channel-1").is_empty());
}

#[test]
fn composed_mail_has_threading_and_no_header_injection() {
    let message = compose_message(
        "paired@example.com",
        "paired@example.com",
        "Find desks\r\nX-Evil: yes",
        "body",
        Some("mail-1@example.com"),
        &["mail-1@example.com".to_string()],
    );
    assert!(message.starts_with("From: paired@example.com\r\n"));
    assert!(message.contains("Subject: Re: Find desks X-Evil: yes\r\n"));
    assert!(message.contains("In-Reply-To: <mail-1@example.com>\r\n"));
    assert!(message.contains("References: <mail-1@example.com>\r\n"));
    assert!(message.ends_with("\r\n\r\nbody"));
}
