use serde_json::{Value, json};

use super::*;
use crate::daemon_mock as mock;

const BOTS: &str = r#"[{"id":"mail","name":"Mail","face":"mail","job_description":"Check mail","persona":"Careful","tools":[],"configured":true,"paused":false,"paused_since":null}]"#;

fn caps_reply(per_run: Value, per_day: Value) -> String {
    json!({"available": true, "unavailable_reason": null,
           "caps": {"per_run_usd": per_run, "per_day_usd": per_day, "per_action_class_usd": {}}})
    .to_string()
}

fn view_with(caps: (u16, String)) -> Value {
    let dir = mock::scratch("view-caps");
    let (client, _server) = mock::serve_by_path(
        vec![
            ("/v1/bots", 200, BOTS.to_string()),
            ("/v1/standing-rules", 200, "[]".to_string()),
            ("/v1/policy/caps", caps.0, caps.1),
        ],
        3,
    );
    get_assistant_view(Some(&client), &dir, "mail", Vec::new()).expect("view")
}

#[test]
fn the_page_reports_the_caps_that_are_in_force_for_every_assistant() {
    let view = view_with((200, caps_reply(json!(1.5), json!(5.0))));
    let caps = &view["assistant"]["caps"];
    assert_eq!(caps["available"], true);
    assert_eq!(caps["per_run_usd"], 1.5);
    assert_eq!(caps["per_day_usd"], 5.0);
    assert_eq!(caps["scope"], "all_assistants");
}

#[test]
fn a_cap_that_is_not_set_stays_unset() {
    let view = view_with((200, caps_reply(Value::Null, Value::Null)));
    let caps = &view["assistant"]["caps"];
    assert_eq!(caps["available"], true);
    assert!(caps["per_day_usd"].is_null() && caps["per_run_usd"].is_null());
}

#[test]
fn an_unreadable_cap_route_is_reported_not_filled_in() {
    let problem = json!({"code": "policy_unavailable", "message": "policy.json is missing"});
    let view = view_with((503, problem.to_string()));
    let caps = &view["assistant"]["caps"];
    assert_eq!(caps["available"], false);
    assert!(caps["per_day_usd"].is_null());
    let reason = caps["unavailable_reason"].as_str().unwrap_or("");
    assert!(reason.contains("policy.json is missing"), "{reason}");
}

#[test]
fn the_page_no_longer_shows_per_assistant_caps_nothing_enforces() {
    let dir = mock::scratch("view-legacy-meta");
    std::fs::create_dir_all(dir.join("desktop")).expect("desktop dir");
    std::fs::write(
        dir.join("desktop/bot-meta.json"),
        r#"{"mail":{"paused":true,"daily_cap_usd":2.0,"per_run_cap_usd":0.5}}"#,
    )
    .expect("old meta file");
    let (client, _server) = mock::serve_by_path(
        vec![
            ("/v1/bots", 200, BOTS.to_string()),
            ("/v1/standing-rules", 200, "[]".to_string()),
            ("/v1/policy/caps", 200, caps_reply(json!(1.0), json!(4.0))),
        ],
        3,
    );
    let view = get_assistant_view(Some(&client), &dir, "mail", Vec::new()).expect("view");
    assert_eq!(
        view["paused"], false,
        "an old local flag never paused anything"
    );
    for key in ["daily_cap_usd", "per_run_cap_usd"] {
        assert!(view.get(key).is_none(), "{key} must not be on the view");
        assert!(
            view["assistant"].get(key).is_none(),
            "{key} must not be on the assistant"
        );
    }
    assert_eq!(view["assistant"]["caps"]["per_day_usd"], 4.0);
}

#[test]
fn a_per_assistant_cap_is_refused_instead_of_stored_where_nothing_reads_it() {
    let dir = mock::scratch("view-cap-refused");
    for key in ["daily_cap_usd", "per_run_cap_usd"] {
        let error = crate::real_bots::update_bot(None, &dir, "mail", &json!({ key: 2.0 }))
            .expect_err("a cap nothing enforces must not be accepted");
        assert!(error.contains("every assistant"), "{error}");
    }
    assert!(!dir.join("desktop/bot-meta.json").exists());
}

const RULE: &str = r#"{"id":"rule-1","action_class":"write","scope":{"kind":"app","value":"notes"},"state":"active","expires_at":"2027-01-01T00:00:00Z","max_uses":3,"uses_used":1,"send_exception":null,"created_at":"2026-12-01T09:00:00Z","updated_at":"2026-12-01T09:00:00Z","revoked_at":null}"#;

fn view_with_rules(rules: (u16, String)) -> Value {
    let dir = mock::scratch("view-rules");
    let (client, _server) = mock::serve_by_path(
        vec![
            ("/v1/bots", 200, BOTS.to_string()),
            ("/v1/standing-rules", rules.0, rules.1),
            ("/v1/policy/caps", 200, caps_reply(json!(1.0), json!(4.0))),
        ],
        3,
    );
    get_assistant_view(Some(&client), &dir, "mail", Vec::new()).expect("view")
}

#[test]
fn standing_rules_come_through_with_no_error() {
    let view = view_with_rules((200, format!("[{RULE}]")));
    let rules = view["assistant"]["standing_rules"]
        .as_array()
        .expect("rules");
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0]["id"], "rule-1");
    assert!(view["assistant"]["standing_rules_error"].is_null());
}

#[test]
fn an_unreadable_rule_list_is_an_error_not_an_empty_list() {
    let problem = json!({"code": "internal_error", "message": "rule store is locked"});
    let view = view_with_rules((500, problem.to_string()));
    let assistant = &view["assistant"];
    assert_eq!(assistant["standing_rules"], json!([]));
    let error = assistant["standing_rules_error"].as_str().unwrap_or("");
    assert!(error.contains("rule store is locked"), "{error}");
    assert_eq!(
        assistant["name"], "Mail",
        "the rest of the page still loads"
    );
}

#[test]
fn a_rule_list_in_the_wrong_shape_is_an_error_too() {
    let view = view_with_rules((200, r#"{"rules": []}"#.to_string()));
    let error = view["assistant"]["standing_rules_error"]
        .as_str()
        .unwrap_or("");
    assert!(error.contains("not understand"), "{error}");
}

#[test]
fn with_the_engine_stopped_the_rules_say_so() {
    let dir = mock::scratch("view-rules-offline");
    std::fs::create_dir_all(dir.join("bots")).expect("bots dir");
    std::fs::write(
        dir.join("bots/mail.json"),
        BOTS.trim_start_matches('[').trim_end_matches(']'),
    )
    .expect("bot file");
    let view = get_assistant_view(None, &dir, "mail", Vec::new()).expect("view");
    let error = view["assistant"]["standing_rules_error"]
        .as_str()
        .unwrap_or("");
    assert!(error.contains("engine is stopped"), "{error}");
}

fn view_with_memory_file(name: &str, bytes: &[u8]) -> Value {
    let dir = mock::scratch(name);
    std::fs::create_dir_all(dir.join("memory/bots")).expect("memory dir");
    std::fs::write(dir.join("memory/bots/mail.md"), bytes).expect("memory file");
    let (client, _server) = mock::serve_by_path(
        vec![
            ("/v1/bots", 200, BOTS.to_string()),
            ("/v1/standing-rules", 200, "[]".to_string()),
            ("/v1/policy/caps", 200, caps_reply(json!(1.0), json!(4.0))),
        ],
        3,
    );
    get_assistant_view(Some(&client), &dir, "mail", Vec::new()).expect("view")
}

#[test]
fn the_memory_card_counts_lines_and_calls_them_lines() {
    let view = view_with_memory_file(
        "view-memory",
        b"# Mail\n- prefers short replies\n- signs off with Thanks\n",
    );
    let memory = &view["assistant"]["memory"];
    assert_eq!(memory["line_count"], 3);
    assert!(memory.get("entry_count").is_none(), "lines are not notes");
    assert!(memory["error"].is_null());
    assert_eq!(memory["exists"], true);
}

#[test]
fn an_unreadable_memory_file_is_an_error_not_an_empty_memory() {
    let view = view_with_memory_file("view-memory-bad", &[0xff, 0xfe, 0xfd]);
    let memory = &view["assistant"]["memory"];
    let error = memory["error"].as_str().unwrap_or("");
    assert!(
        error.contains("cannot read") && error.contains("mail.md"),
        "{error}"
    );
    assert_eq!(memory["exists"], true);
    assert_eq!(memory["line_count"], 0);
}

fn view_with_bot_route(status: u16, body: &str) -> Result<Value, String> {
    let dir = mock::scratch("view-bots-route");
    let (client, _server) = mock::serve_by_path(vec![("/v1/bots", status, body.to_string())], 1);
    get_assistant_view(Some(&client), &dir, "mail", Vec::new())
}

#[test]
fn a_failed_assistant_list_is_not_reported_as_a_missing_assistant() {
    let problem = json!({"code": "internal_error", "message": "daemon is restarting"});
    let error = view_with_bot_route(503, &problem.to_string()).expect_err("read failed");
    assert!(
        error.contains("assistant list could not be read"),
        "{error}"
    );
    assert!(error.contains("daemon is restarting"), "{error}");
    assert!(!error.contains("not found"), "{error}");
}

#[test]
fn an_assistant_the_daemon_does_not_list_is_still_not_found() {
    let error = view_with_bot_route(200, "[]").expect_err("no such assistant");
    assert_eq!(error, "Assistant mail was not found.");
}

#[test]
fn an_assistant_list_in_the_wrong_shape_is_an_error() {
    let error = view_with_bot_route(200, r#"{"bots": []}"#).expect_err("wrong shape");
    assert!(error.contains("not understand"), "{error}");
}

#[test]
fn a_caps_reply_in_a_shape_the_app_does_not_know_is_unavailable_not_no_cap() {
    for (name, body) in [
        ("empty object", "{}"),
        ("array", "[]"),
        ("caps is not an object", r#"{"available": true, "caps": 5}"#),
        (
            "caps missing the daily cap",
            r#"{"available": true, "caps": {"per_run_usd": 1.5}}"#,
        ),
    ] {
        let view = view_with((200, body.to_string()));
        let caps = &view["assistant"]["caps"];
        assert_eq!(
            caps["available"], false,
            "{name}: a failed read must not read as 'no cap'"
        );
        let reason = caps["unavailable_reason"].as_str().unwrap_or("");
        assert!(reason.contains("shape"), "{name}: {reason}");
    }
}

#[test]
fn a_change_that_was_made_is_not_reported_as_failed_when_the_refresh_fails() {
    let dir = mock::scratch("update-then-refresh-fails");
    let problem = json!({"code": "internal_error", "message": "bot list is locked"});
    let (client, _server) = mock::serve_by_path(
        vec![
            (
                "PATCH /v1/bots/mail",
                200,
                json!({"id": "mail"}).to_string(),
            ),
            ("GET /v1/bots", 503, problem.to_string()),
        ],
        2,
    );
    let error = crate::real_bots::update_bot(Some(&client), &dir, "mail", &json!({"paused": true}))
        .expect_err("the refresh failed");
    assert!(
        error.contains("was changed"),
        "the change did happen: {error}"
    );
    assert!(error.contains("could not be refreshed"), "{error}");
    assert!(error.contains("bot list is locked"), "{error}");
}
