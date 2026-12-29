use serde_json::{Value, json};

use super::*;
use crate::daemon_mock as mock;

fn hooks() -> Value {
    json!([
        {"bot_id": "research", "path": "/orders", "inbound_path": "/hooks/orders",
         "token_set": true, "token_created_at": "2026-12-27T10:00:00Z", "last_delivery": null},
        {"bot_id": "other", "path": "/orders", "inbound_path": "/hooks/orders", "token_set": false}
    ])
}

fn deliveries() -> Value {
    json!([
        {"path": "/orders", "received_at": "2026-12-28T09:12:40Z", "status": "accepted", "http_status": 202,
         "bytes": 1229, "idempotency_key_sha256": "ab"},
        {"path": "/orders", "received_at": "2026-12-28T09:12:41Z", "status": "duplicate", "http_status": 200, "bytes": 1229,
         "idempotency_key_sha256": "ab"},
        {"path": "/orders", "received_at": "2026-12-28T08:03:02Z", "status": "rejected", "http_status": 413,
         "bytes": 217088, "code": "payload_too_large"},
        {"path": "/orders", "received_at": "2026-12-27T22:40:00Z", "status": "rejected", "http_status": 401,
         "bytes": 300, "code": "invalid_hook_token"},
        {"path": "/orders", "received_at": "2026-12-27T22:30:00Z", "status": "failed", "http_status": 502,
         "bytes": 10, "code": "trigger_failed"},
        {"path": "/orders", "route": "token", "bot_id": "research", "status": "token_issued",
         "received_at": "2026-12-27T10:00:00Z"},
        {"path": "/orders", "route": "token", "bot_id": "research", "status": "token_revoked",
         "received_at": "2026-12-26T10:00:00Z"}
    ])
}

#[test]
fn a_trigger_shows_its_address_whether_it_has_a_token_and_its_last_deliveries() {
    let (client, server) = mock::serve(vec![
        (200, hooks().to_string()),
        (200, deliveries().to_string()),
    ]);
    let view = hook_view(&client, "research", "orders").expect("view");
    let seen = server.join().expect("server");
    assert!(seen[0].0.starts_with("GET /v1/hooks "), "{:?}", seen[0]);
    assert!(
        seen[1]
            .0
            .starts_with("GET /v1/hooks/deliveries?path=%2Forders&limit=20 "),
        "{:?}",
        seen[1]
    );
    assert_eq!(
        view["address"],
        format!("{}/hooks/orders", client.base_url())
    );
    assert_eq!(view["path"], "/orders");
    assert_eq!(view["token_set"], true);
    let items = view["deliveries"].as_array().expect("deliveries");
    let words: Vec<&str> = items
        .iter()
        .map(|d| d["outcome"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(
        words,
        [
            "Accepted",
            "Duplicate, ignored",
            "Too large",
            "Refused: wrong token",
            "Assistant could not start",
            "Token made",
            "Token removed"
        ]
    );
    assert_eq!(items[0]["key"], true);
    assert_eq!(items[2]["key"], false);
    assert_eq!(items[0]["tone"], "ok");
    assert_eq!(items[3]["tone"], "bad");
    assert_eq!(items[5]["tone"], "quiet");
    assert_eq!(items[5]["change"], true, "a token change is not a call");
    assert_eq!(items[0]["change"], false);
    assert!(
        view.get("token").is_none(),
        "a listing never carries a token"
    );
}

#[test]
fn a_trigger_the_daemon_does_not_list_is_an_error() {
    let (client, _server) = mock::serve(vec![(200, hooks().to_string())]);
    let error = hook_view(&client, "research", "/elsewhere").expect_err("unknown");
    assert!(error.contains("no webhook trigger"), "{error}");
}

#[test]
fn making_a_token_sends_the_key_and_hands_the_token_back_once() {
    let issued = json!({"bot_id": "research", "path": "/orders", "inbound_path": "/hooks/orders",
        "header": "X-Hutch-Hook-Token", "token": "hk_secret", "created_at": "2026-12-28T10:00:00Z"});
    let (client, server) = mock::serve(vec![(201, issued.to_string())]);
    let answer = issue_token(&client, "research", "/orders", "key-12345678").expect("issue");
    let seen = server.join().expect("server");
    assert!(
        seen[0].0.starts_with("POST /v1/hooks/token "),
        "{:?}",
        seen[0]
    );
    let body: Value = serde_json::from_str(&seen[0].1).expect("body");
    assert_eq!(body, json!({"bot_id": "research", "path": "/orders"}));
    assert_eq!(answer["token"], "hk_secret");
    assert_eq!(answer["header"], "X-Hutch-Hook-Token");
}

#[test]
fn a_replayed_make_says_the_token_was_already_shown() {
    let (client, _server) = mock::serve(vec![(
        200,
        json!({"replayed": true, "token": null}).to_string(),
    )]);
    let error = issue_token(&client, "research", "/orders", "key-12345678").expect_err("replay");
    assert!(error.contains("already shown"), "{error}");
}

#[test]
fn removing_a_token_names_the_trigger_in_the_query() {
    let (client, server) = mock::serve(vec![(200, json!({"revoked": true}).to_string())]);
    let answer = revoke_token(&client, "research", "/orders").expect("revoke");
    let seen = server.join().expect("server");
    assert!(
        seen[0]
            .0
            .starts_with("DELETE /v1/hooks/token?bot_id=research&path=%2Forders "),
        "{:?}",
        seen[0]
    );
    assert_eq!(answer["revoked"], true);
}

#[test]
fn ids_and_paths_that_could_reach_elsewhere_are_refused() {
    let client = crate::channel::DaemonClient::new("http://127.0.0.1:9", "token");
    for (bot, path) in [
        ("", "/a"),
        ("research", ""),
        ("a b", "/a"),
        ("research", "/a?x=1"),
        ("research", "/../a"),
    ] {
        assert!(hook_view(&client, bot, path).is_err(), "{bot} {path}");
        assert!(revoke_token(&client, bot, path).is_err(), "{bot} {path}");
    }
}
