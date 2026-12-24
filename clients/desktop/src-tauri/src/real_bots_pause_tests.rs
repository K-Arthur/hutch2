use serde_json::{Value, json};

use super::mock;
use super::*;

fn mail(paused: bool) -> Value {
    json!({"id": "mail", "name": "Mail", "face": "mail", "paused": paused,
           "paused_since": if paused { json!("2026-12-23T10:00:00Z") } else { Value::Null }})
}

#[test]
fn the_roster_reads_paused_from_the_daemon_view() {
    let paused = summary_json(&mail(true));
    assert_eq!(paused["paused"], true);
    assert_eq!(paused["status"], "Paused");
    assert_eq!(paused["state"], "asleep");
    let running = summary_json(&mail(false));
    assert_eq!(running["paused"], false);
    assert_eq!(running["status"], "Ready");
    let from_an_older_daemon = summary_json(&json!({"id": "mail", "name": "Mail"}));
    assert_eq!(from_an_older_daemon["paused"], false);
}

#[test]
fn pausing_sends_the_daemon_a_patch_and_returns_what_it_says() {
    let dir = mock::scratch("pause-patch");
    let view = mail(true);
    let (client, server) = mock::serve(vec![
        (200, view.to_string()),
        (200, json!([view]).to_string()),
        (200, "[]".to_string()),
        (
            200,
            json!({"available": true, "caps": {"per_run_usd": 1.0, "per_day_usd": 5.0}})
                .to_string(),
        ),
    ]);
    let result = update_bot(Some(&client), &dir, "mail", &json!({"paused": true})).expect("pause");
    assert_eq!(result["paused"], true);
    let seen = server.join().expect("server");
    assert!(
        seen[0].0.starts_with("PATCH /v1/bots/mail "),
        "{:?}",
        seen[0]
    );
    let sent: Value = serde_json::from_str(&seen[0].1).expect("json body");
    assert_eq!(sent, json!({"paused": true}));
    assert!(
        !dir.join("desktop/bot-meta.json").exists(),
        "pause must not be stored in the local meta file any more"
    );
}

#[test]
fn a_daemon_refusal_is_returned_not_hidden() {
    let dir = mock::scratch("pause-refused");
    let problem = json!({"code": "unknown_bot", "message": "unknown bot mail"});
    let (client, _server) = mock::serve(vec![(404, problem.to_string())]);
    let error = update_bot(Some(&client), &dir, "mail", &json!({"paused": true}))
        .expect_err("a refused pause is an error");
    assert!(error.contains("unknown bot mail"), "{error}");
}

#[test]
fn the_main_assistant_has_nothing_to_pause() {
    let dir = mock::scratch("pause-main");
    let (client, _server) = mock::serve(vec![]);
    let error = update_bot(Some(&client), &dir, "default", &json!({"paused": true}))
        .expect_err("the unconfigured main assistant cannot be paused");
    assert!(error.contains("nothing to pause"), "{error}");
}
