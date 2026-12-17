use crate::json::{self, Json};

use super::super::notice::{ApprovalNotice, clean};
use super::support::approval;

fn assert_data_keys(data: &Json) {
    let keys: Vec<&str> = data
        .as_object()
        .expect("object")
        .iter()
        .map(|(key, _)| key.as_str())
        .collect();
    assert_eq!(
        keys,
        vec![
            "kind",
            "approval_id",
            "bot_id",
            "action_class",
            "summary",
            "expires_at",
            "action_type_id",
            "action_approve",
            "action_deny",
        ]
    );
    assert_eq!(
        data.get("action_approve").and_then(Json::as_str),
        Some("approve_once")
    );
    assert_eq!(data.get("action_deny").and_then(Json::as_str), Some("deny"));
}

fn assert_data_only_shape(message: &Json, payload: &str) {
    assert!(!payload.contains("SECRET-TARGET-VALUE"));
    assert!(!payload.contains("SECRET-COMMAND-TEXT"));
    assert!(message.get("notification").is_none());
    let android = message.get("android").expect("android");
    assert_eq!(android.get("priority").and_then(Json::as_str), Some("high"));
    assert!(android.get("notification").is_none());
    let data = message.get("data").expect("data");
    assert_eq!(
        data.get("approval_id").and_then(Json::as_str),
        Some("hutch-approval-1")
    );
    assert_eq!(data.get("bot_id").and_then(Json::as_str), Some("test-bot"));
    assert_eq!(
        data.get("action_class").and_then(Json::as_str),
        Some("delete")
    );
    assert!(
        data.get("summary")
            .and_then(Json::as_str)
            .is_some_and(|summary| summary.contains("rm -f disposable.txt"))
    );
    assert_eq!(
        data.get("expires_at").and_then(Json::as_str),
        Some("2026-12-16T00:30:00Z")
    );
}

#[test]
fn notice_carries_only_the_summary_and_action_fields() {
    let notice = ApprovalNotice::new(&approval(), "test-bot");
    assert_eq!(notice.bot_id, "test-bot");
    assert_eq!(notice.action_class, "delete");
    assert!(notice.summary.contains("rm -f disposable.txt"));
    let payload = notice.fcm_payload("device-token-1234").to_string();
    let value = json::parse(&payload).expect("json");
    let message = value.get("message").expect("message");
    let data = message.get("data").expect("data");
    assert_data_keys(data);
    assert_data_only_shape(message, &payload);
}

#[test]
fn clean_bounds_unicode_and_control_text() {
    assert_eq!(clean("  a\n\tb  ", 10, "fallback"), "a b");
    assert_eq!(clean("   ", 10, "fallback"), "fallback");
    let long = "é".repeat(300);
    let cleaned = clean(&long, 240, "fallback");
    assert_eq!(cleaned.chars().count(), 241);
    assert!(cleaned.ends_with('…'));
}
