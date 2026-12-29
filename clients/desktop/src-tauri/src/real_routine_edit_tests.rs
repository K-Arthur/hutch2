use serde_json::{Value, json};

use super::*;
use crate::daemon_mock as mock;

fn form(routine_id: Option<&str>, turn_on: bool) -> Value {
    json!({
        "routine_id": routine_id,
        "name": "Order page check",
        "agent": "research",
        "instruction": "Check the order page",
        "schedule": {"kind": "cron", "expression": "0 9 * * 1-5", "timezone": "America/Cambridge_Bay"},
        "stagger_seconds": 300,
        "turn_on": turn_on,
    })
}

fn saved_file() -> Value {
    json!({
        "schema_version": "1.0.0", "id": "order-page-check", "name": "Old name", "agent": "research",
        "enabled": true,
        "schedule": {"kind": "every", "seconds": 900, "starts_at": "2026-12-28T10:00:00Z"},
        "stagger_seconds": 0, "steps": [{"kind": "agent_turn", "instruction": "Old"}],
        "retry": {"max_attempts": 3, "backoff_seconds": [30, 120]}, "overlap": "skip",
        "missed": {"policy": "skip", "late_limit_seconds": 600},
        "created_at": "2026-12-01T00:00:00Z", "updated_at": "2026-12-02T00:00:00Z",
        "source": "routine", "editable": true, "next_fire_at": "x", "last_firing": null
    })
}

fn body(seen: &(String, String)) -> Value {
    serde_json::from_str(&seen.1).expect("json body")
}

#[test]
fn a_new_routine_gets_an_id_from_its_name_and_is_saved_off_unless_turned_on() {
    let (client, server) = mock::serve(vec![(201, json!({"id": "order-page-check"}).to_string())]);
    save(&client, &form(None, false)).expect("save");
    let seen = server.join().expect("server");
    assert!(seen[0].0.starts_with("POST /v1/routines "), "{:?}", seen[0]);
    let sent = body(&seen[0]);
    assert_eq!(sent["id"], "order-page-check");
    assert_eq!(sent["enabled"], false);
    assert_eq!(sent["name"], "Order page check");
    assert_eq!(sent["agent"], "research");
    assert_eq!(sent["stagger_seconds"], 300);
    assert_eq!(
        sent["steps"],
        json!([{"kind": "agent_turn", "instruction": "Check the order page"}])
    );
    assert_eq!(sent["schedule"]["expression"], "0 9 * * 1-5");

    let (client, server) = mock::serve(vec![(201, json!({"id": "order-page-check"}).to_string())]);
    save(&client, &form(None, true)).expect("save on");
    assert_eq!(body(&server.join().expect("server")[0])["enabled"], true);
}

#[test]
fn a_taken_id_gets_a_number_and_other_refusals_come_back_as_they_are() {
    let taken = json!({"code": "routine_exists", "message": "routine order-page-check exists"});
    let (client, server) = mock::serve(vec![
        (409, taken.to_string()),
        (201, json!({"id": "order-page-check-2"}).to_string()),
    ]);
    save(&client, &form(None, false)).expect("save");
    let seen = server.join().expect("server");
    assert_eq!(body(&seen[1])["id"], "order-page-check-2");

    let bad = json!({"code": "invalid_cron", "message": "cron needs five fields", "details": {"field": "schedule"}});
    let (client, _server) = mock::serve(vec![(400, bad.to_string())]);
    let error = save(&client, &form(None, false)).expect_err("refused");
    assert!(error.contains("cron needs five fields"), "{error}");
}

#[test]
fn an_edit_keeps_the_settings_the_editor_does_not_show() {
    let (client, server) = mock::serve(vec![
        (200, saved_file().to_string()),
        (200, saved_file().to_string()),
    ]);
    save(&client, &form(Some("order-page-check"), false)).expect("save");
    let seen = server.join().expect("server");
    assert!(
        seen[0].0.starts_with("GET /v1/routines/order-page-check "),
        "{:?}",
        seen[0]
    );
    assert!(
        seen[1].0.starts_with("PUT /v1/routines/order-page-check "),
        "{:?}",
        seen[1]
    );
    let sent = body(&seen[1]);
    assert_eq!(sent["retry"], saved_file()["retry"]);
    assert_eq!(sent["overlap"], "skip");
    assert_eq!(sent["missed"], saved_file()["missed"]);
    assert_eq!(sent["created_at"], "2026-12-01T00:00:00Z");
    assert_eq!(sent["enabled"], true, "Save keeps it on");
    assert_eq!(sent["name"], "Order page check");
    assert_eq!(sent["schedule"]["kind"], "cron");
    for derived in ["source", "editable", "next_fire_at", "last_firing"] {
        assert!(sent.get(derived).is_none(), "{derived} was sent back");
    }
}

#[test]
fn preview_sends_the_form_as_a_routine_and_ids_are_checked() {
    let (client, server) = mock::serve(vec![(
        200,
        json!({"valid": true, "next": ["a", "b", "c"]}).to_string(),
    )]);
    let answer = preview(&client, &form(None, false)).expect("preview");
    assert_eq!(answer["next"], json!(["a", "b", "c"]));
    let seen = server.join().expect("server");
    assert!(
        seen[0].0.starts_with("POST /v1/routines/preview "),
        "{:?}",
        seen[0]
    );
    assert_eq!(body(&seen[0])["schedule"]["kind"], "cron");

    let client = crate::channel::DaemonClient::new("http://127.0.0.1:9", "token");
    assert!(get(&client, "../bots").is_err());
    assert!(save(&client, &form(Some("A B"), false)).is_err());
}

#[test]
fn multi_step_forms_send_steps_triggers_delivery_and_limits() {
    let mut edited = form(Some("order-page-check"), false);
    edited["steps"] = json!([
        {"kind": "agent_turn", "instruction": "Open the page"},
        {"kind": "wait", "seconds": 600},
        {"kind": "condition", "check": "page_changed", "url": "https://example.test/orders"},
        {"kind": "notify"}
    ]);
    edited["triggers"] = json!([{"kind": "webhook", "path": "/orders"}]);
    edited["delivery"] =
        json!({"conversation": true, "feed": false, "phone": "off", "webhook": "off"});
    edited["failure_alert"] = json!({"after_failures": 2, "cooldown_seconds": 3600});
    edited["overlap"] = json!("skip");
    let (client, server) = mock::serve(vec![
        (200, saved_file().to_string()),
        (200, saved_file().to_string()),
    ]);
    save(&client, &edited).expect("save");
    let sent = body(&server.join().expect("server")[1]);
    assert_eq!(sent["steps"].as_array().expect("steps").len(), 4);
    assert_eq!(sent["steps"][1]["kind"], "wait");
    assert_eq!(sent["triggers"][0]["path"], "/orders");
    assert_eq!(sent["delivery"]["feed"], false);
    assert_eq!(sent["failure_alert"]["after_failures"], 2);
    assert_eq!(sent["overlap"], "skip");
    assert_eq!(
        sent["missed"],
        saved_file()["missed"],
        "hidden settings stay"
    );
}

#[test]
fn ids_are_made_from_names() {
    assert_eq!(id_from_name("Order page check"), "order-page-check");
    assert_eq!(
        id_from_name("  Grant calls: digest!! "),
        "grant-calls-digest"
    );
    assert_eq!(id_from_name("Café über"), "caf-ber");
    assert_eq!(id_from_name("!!!"), "routine");
    assert_eq!(id_from_name(&"x".repeat(80)).len(), 60);
}

#[test]
fn an_every_schedule_keeps_its_start_unless_the_interval_changes() {
    let mut every = form(Some("order-page-check"), false);
    every["schedule"] = json!({"kind": "every", "seconds": 900});
    let (client, server) = mock::serve(vec![
        (200, saved_file().to_string()),
        (200, saved_file().to_string()),
    ]);
    save(&client, &every).expect("save");
    let sent = body(&server.join().expect("server")[1]);
    assert_eq!(
        sent["schedule"],
        json!({"kind": "every", "seconds": 900, "starts_at": "2026-12-28T10:00:00Z"})
    );

    every["schedule"] = json!({"kind": "every", "seconds": 1800});
    let (client, server) = mock::serve(vec![
        (200, saved_file().to_string()),
        (200, saved_file().to_string()),
    ]);
    save(&client, &every).expect("save");
    let sent = body(&server.join().expect("server")[1]);
    assert_eq!(sent["schedule"], json!({"kind": "every", "seconds": 1800}));
}
