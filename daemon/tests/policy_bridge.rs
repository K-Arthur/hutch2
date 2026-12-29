use hutch_daemon::json::{self, Json};
use hutch_daemon::policy::bridge::{acp_response, action_from_permission, parse_permission};
use hutch_policy::{ActionClass, Decision, TargetKind};

fn permission(summary: &str) -> Json {
    permission_for("http_request", summary)
}

fn permission_for(tool: &str, summary: &str) -> Json {
    Json::object(vec![
        ("sessionId", Json::string("sess-1")),
        (
            "options",
            Json::Array(vec![
                Json::object(vec![
                    ("kind", Json::string("allow_once")),
                    ("optionId", Json::string("allow-once")),
                ]),
                Json::object(vec![
                    ("kind", Json::string("allow_always")),
                    ("optionId", Json::string("allow-always")),
                ]),
                Json::object(vec![
                    ("kind", Json::string("reject_once")),
                    ("optionId", Json::string("reject-once")),
                ]),
            ]),
        ),
        (
            "toolCall",
            Json::object(vec![
                ("toolCallId", Json::string("approval-1")),
                ("rawInput", Json::object(vec![("tool", Json::string(tool))])),
                (
                    "content",
                    Json::Array(vec![Json::object(vec![(
                        "content",
                        Json::object(vec![("text", Json::string(summary))]),
                    )])]),
                ),
            ]),
        ),
    ])
}

#[test]
fn reads_the_thin_acp_payload() {
    let parsed = parse_permission(&permission("method: POST, url: http://127.0.0.1:8080/send"))
        .expect("permission");
    assert_eq!(parsed.tool, "http_request");
    assert_eq!(parsed.source_approval_id, "approval-1");
    assert_eq!(
        parsed.summary,
        "method: POST, url: http://127.0.0.1:8080/send"
    );
    assert!(!parsed.summary_truncated);
    assert_eq!(parsed.option_ids[0], "allow-once");
}

#[test]
fn a_posting_http_request_is_a_send() {
    let parsed = parse_permission(&permission("method: POST, url: http://127.0.0.1:8080/send"))
        .expect("permission");
    let action = action_from_permission(&parsed, "send a note");
    assert_eq!(action.class, ActionClass::Send);
    assert_eq!(action.target.kind, TargetKind::Url);
    assert_eq!(action.target.value, "http://127.0.0.1:8080/send");
}

#[test]
fn responses_use_the_acp_option_ids() {
    let parsed = parse_permission(&permission("method: POST, url: http://127.0.0.1:8080/send"))
        .expect("permission");
    let response =
        acp_response(Decision::Allow, &parsed.option_ids, &parsed.option_kinds).expect("response");
    assert_eq!(
        response
            .get("outcome")
            .and_then(|value| value.get("optionId"))
            .and_then(Json::as_str),
        Some("allow-once")
    );
    let denied =
        acp_response(Decision::Deny, &parsed.option_ids, &parsed.option_kinds).expect("denied");
    assert_eq!(
        denied
            .get("outcome")
            .and_then(|value| value.get("optionId"))
            .and_then(Json::as_str),
        Some("reject-once")
    );
}

#[test]
fn truncated_summaries_are_flagged() {
    let summary = "x".repeat(80);
    let parsed = parse_permission(&permission(&summary)).expect("permission");
    assert!(parsed.summary_truncated);
}

#[test]
fn structured_raw_input_wins_over_the_summary() {
    let params = json::parse(
        r#"{
          "options": [{"kind": "allow_once", "optionId": "allow-once"}, {"kind": "reject_once", "optionId": "reject-once"}],
          "toolCall": {
            "toolCallId": "approval-structured",
            "rawInput": {"tool": "shell", "command": "echo structured"},
            "content": [{"content": {"text": "command: rm -rf wrong"}}]
          }
        }"#,
    )
    .expect("json");
    let parsed = parse_permission(&params).expect("permission");
    let action = action_from_permission(&parsed, "run it");
    assert_eq!(action.class, ActionClass::Execute);
    assert_eq!(action.target.value, "echo structured");
}

#[test]
fn summary_fields_keep_commas_that_are_not_known_keys() {
    let params = json::parse(
        r#"{
          "options": [{"kind": "allow_once", "optionId": "allow-once"}, {"kind": "reject_once", "optionId": "reject-once"}],
          "toolCall": {
            "toolCallId": "approval-comma",
            "rawInput": {"tool": "shell"},
            "content": [{"content": {"text": "command: echo a, b"}}]
          }
        }"#,
    )
    .expect("json");
    let parsed = parse_permission(&params).expect("permission");
    let action = action_from_permission(&parsed, "run it");
    assert_eq!(action.target.kind, TargetKind::Command);
    assert_eq!(action.target.value, "echo a, b");
}

#[test]
fn structured_recipients_flow_into_send_actions() {
    let params = json::parse(
        r#"{
          "options": [{"kind": "allow_once", "optionId": "allow-once"}, {"kind": "reject_once", "optionId": "reject-once"}],
          "toolCall": {
            "toolCallId": "approval-send",
            "rawInput": {"tool": "http_request", "method": "POST", "url": "https://example.test/send", "to": ["a@example.test", "b@example.test"]},
            "content": [{"content": {"text": "method: POST, url: https://example.test/send"}}]
          }
        }"#,
    )
    .expect("json");
    let parsed = parse_permission(&params).expect("permission");
    let action = action_from_permission(&parsed, "send a note");
    assert_eq!(action.class, ActionClass::Send);
    assert_eq!(
        action.recipients,
        vec!["a@example.test".to_string(), "b@example.test".to_string()]
    );
    assert_eq!(action.target.value, "https://example.test/send");
}

#[test]
fn a_shell_summary_is_a_command_target() {
    let parsed = parse_permission(&json::parse(
        r#"{
          "options": [{"kind": "allow_once", "optionId": "allow-once"}, {"kind": "reject_once", "optionId": "reject-once"}],
          "toolCall": {
            "toolCallId": "approval-2",
            "rawInput": {"tool": "shell"},
            "content": [{"content": {"text": "approved: false, command: rm -f disposable.txt"}}]
          }
        }"#,
    )
    .expect("json"))
    .expect("permission");
    let action = action_from_permission(&parsed, "delete a file");
    assert_eq!(action.class, ActionClass::Delete);
    assert_eq!(action.target.kind, TargetKind::Command);
    assert_eq!(action.target.value, "rm -f disposable.txt");
}

/// Every ZeroClaw built-in the rendered config leaves on and does not
/// auto-approve has a deliberate class. The ones Hutch has no typed rule for
/// stay `Other`, which the gate parks for the person.
#[test]
fn each_zeroclaw_built_in_left_on_has_a_deliberate_class() {
    let cases = [
        ("shell", "command: ls", ActionClass::Execute),
        (
            "web_fetch",
            "url: https://example.com/a",
            ActionClass::Network,
        ),
        ("file_write", "path: notes.txt", ActionClass::Other),
        ("file_edit", "path: notes.txt", ActionClass::Other),
        ("git_operations", "operation: status", ActionClass::Other),
        ("memory_store", "key: k", ActionClass::Other),
        ("memory_forget", "key: k", ActionClass::Other),
        ("ask_user", "question: which file?", ActionClass::Other),
        ("delegate", "agent: mail", ActionClass::Other),
    ];
    for (tool, summary, class) in cases {
        let parsed = parse_permission(&permission_for(tool, summary)).expect("permission");
        let action = action_from_permission(&parsed, "do the task");
        assert_eq!(action.class, class, "{tool}");
    }
    let fetch = parse_permission(&permission_for("web_fetch", "url: https://example.com/a"))
        .expect("permission");
    let action = action_from_permission(&fetch, "read the page");
    assert_eq!(action.target.kind, TargetKind::Url);
    assert_eq!(action.target.value, "https://example.com/a");
}
