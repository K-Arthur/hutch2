use super::mock;
use super::*;

#[test]
fn plain_lines_are_instructions_and_headings_are_not() {
    assert_eq!(
        extract_interests("Design jobs near me"),
        ["Design jobs near me"]
    );
    assert_eq!(
        extract_interests("## What to find\n- Rust jobs\nFree meetups\n\n* Giveaways\n"),
        ["Rust jobs", "Free meetups", "Giveaways"]
    );
    assert!(extract_interests("# Only a heading\n\n  \n").is_empty());
}

#[test]
fn look_label_is_a_time_or_says_no_look_happened() {
    assert_eq!(look_label(None), "Not run yet");
    assert_eq!(look_label(Some("")), "Not run yet");
    assert_ne!(look_label(Some("2026-12-23T07:00:00Z")), "Ready");
    assert_ne!(look_label(Some("2026-12-23T07:00:00Z")), "Not run yet");
}

#[test]
fn the_feed_view_reads_instructions_from_the_daemon() {
    let doc = mock::snapshot(
        "Design jobs near me\n- Free meetups",
        &["v-3", "v-2", "v-1"],
    );
    let (client, server) = mock::serve(vec![(200, doc)]);
    let dir = mock::scratch("view");
    let view = feed_view(Some(&client), &dir);
    assert_eq!(view["first_run"], false);
    assert_eq!(
        view["interests"],
        json!(["Design jobs near me", "Free meetups"])
    );
    assert_eq!(view["instructions_error"], Value::Null);
    let earlier: Vec<&str> = view["versions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        earlier,
        ["v-2", "v-1"],
        "the newest version is the current text"
    );
    assert_eq!(
        server.join().unwrap()[0].0,
        "GET /v1/feed/instructions HTTP/1.1"
    );
}

#[test]
fn a_feed_with_nothing_saved_is_the_first_run() {
    let (client, _server) = mock::serve(vec![(200, mock::empty())]);
    let dir = mock::scratch("first-run");
    let view = feed_view(Some(&client), &dir);
    assert_eq!(view["first_run"], true);
    assert_eq!(view["instructions_error"], Value::Null);
}

#[test]
fn an_unreachable_store_is_shown_as_an_error_not_as_a_first_run() {
    let problem =
        r#"{"code":"feed_store_error","message":"v-1.json is not valid JSON","retryable":false}"#;
    let (client, _server) = mock::serve(vec![(500, problem.to_string())]);
    let dir = mock::scratch("error");
    let view = feed_view(Some(&client), &dir);
    assert_eq!(
        view["first_run"], false,
        "an error must not look like a new user"
    );
    assert!(
        view["instructions_error"]
            .as_str()
            .unwrap()
            .contains("not valid JSON"),
        "{view}"
    );
    assert_eq!(view["instructions_markdown"], "");
}

#[test]
fn without_a_daemon_the_feed_says_so() {
    let view = feed_view(None, &mock::scratch("no-daemon"));
    assert_eq!(view["first_run"], false);
    assert!(
        view["instructions_error"]
            .as_str()
            .unwrap()
            .contains("isn't running")
    );
}

fn feed_with_runs(status: u16, body: &str) -> Value {
    let dir = mock::scratch("feed-runs");
    let (client, _server) =
        mock::serve_by_path(vec![("/v1/runs?limit=100", status, body.to_string())], 20);
    feed_view(Some(&client), &dir)
}

#[test]
fn routine_feed_deliveries_become_cards_with_an_open_run_link() {
    let dir = mock::scratch("feed-routines");
    let deliveries = json!([{
        "routine_id": "digest", "firing": "routine:digest:1", "kind": "notify",
        "target": "feed", "status": "delivered", "title": "Morning digest",
        "text": "3 new grant calls", "delivered_at": "2026-12-29T10:00:00Z"
    }]);
    let (client, _server) = mock::serve_by_path(
        vec![
            ("/v1/runs?limit=100", 200, "[]".to_string()),
            (
                "/v1/routines/deliveries?target=feed&limit=12",
                200,
                deliveries.to_string(),
            ),
        ],
        20,
    );
    let view = feed_view(Some(&client), &dir);
    let cards = view["cards"].as_array().expect("cards");
    let card = cards
        .iter()
        .find(|card| {
            card["id"]
                .as_str()
                .is_some_and(|id| id.starts_with("routine-digest"))
        })
        .expect("routine card");
    assert_eq!(card["title"], "3 new grant calls");
    assert_eq!(card["body"], "3 new grant calls");
    assert_eq!(
        card["actions"][0]["href"],
        "#/routines?run=digest&firing=routine:digest:1"
    );
}

#[test]
fn the_feed_says_so_when_live_runs_cannot_be_read() {
    let problem = json!({"code": "internal_error", "message": "transcript store is locked"});
    let view = feed_with_runs(503, &problem.to_string());
    let error = view["runs_error"].as_str().unwrap_or("");
    assert!(error.contains("run list could not be read"), "{error}");
    assert!(error.contains("transcript store is locked"), "{error}");
}

#[test]
fn the_feed_has_no_runs_error_when_runs_are_readable() {
    let view = feed_with_runs(200, "[]");
    assert!(view["runs_error"].is_null(), "{}", view["runs_error"]);
}

#[test]
fn live_run_cards_still_appear_when_runs_are_readable() {
    let run =
        json!([{"id": "run-1", "state": "running", "bot_id": "mail", "prompt": "Check mail"}]);
    let view = feed_with_runs(200, &run.to_string());
    let cards = view["cards"].as_array().expect("cards");
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert!(view["runs_error"].is_null());
}

#[test]
fn an_old_file_the_daemon_refuses_keeps_the_feed_out_of_first_run_and_says_why() {
    let dir = mock::scratch("feed-import-refused");
    let legacy = dir.join("desktop").join("feed-instructions.md");
    std::fs::create_dir_all(legacy.parent().unwrap()).expect("desktop dir");
    std::fs::write(&legacy, "Design jobs near me\n").expect("old file");
    let problem = json!({"code": "invalid_instructions", "message": "instructions are too long"});
    let (client, _server) = mock::serve_by_path(
        vec![
            ("GET /v1/feed/instructions", 200, mock::empty()),
            ("PUT /v1/feed/instructions", 400, problem.to_string()),
        ],
        20,
    );
    let view = feed_view(Some(&client), &dir);
    assert_eq!(
        view["first_run"], false,
        "the person already has instructions"
    );
    let reason = view["instructions_import_error"].as_str().unwrap_or("");
    assert!(reason.contains("too long"), "{reason}");
    assert_eq!(
        view["instructions_markdown"], "",
        "nothing unsaved is shown as saved"
    );
    assert!(
        view["instructions_error"].is_null(),
        "the read itself worked"
    );
}

#[test]
fn rules_empty_bullets_and_fences_are_not_interests() {
    let text = "# Feed\n- Design jobs\n---\n-\n*\n```\n- Free meetups\n```\n";
    assert_eq!(extract_interests(text), ["Design jobs", "Free meetups"]);
}
