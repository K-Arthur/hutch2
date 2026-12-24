use hutch_daemon::json::{self, Json};

use crate::harness::{Harness, TOKEN, read_json};

fn create(harness: &Harness, id: &str) {
    let workspace = harness.workspace("pause-ws");
    let body = Json::object(vec![
        ("id", Json::string(id)),
        ("name", Json::string("Mail")),
        ("face", Json::string("mail")),
        ("job_description", Json::string("Reads and drafts email")),
        ("persona", Json::string("Careful")),
        ("tools", Json::Array(vec![])),
        (
            "workspace",
            Json::string(workspace.to_string_lossy().as_ref()),
        ),
        (
            "schedule",
            Json::object(vec![
                ("kind", Json::string("cron")),
                ("expression", Json::string("0 9 * * 1-5")),
                ("timezone", Json::string("UTC")),
            ]),
        ),
    ]);
    let (status, text) = harness.call_with_headers(
        "POST",
        "/v1/bots",
        Some(TOKEN),
        &[("Idempotency-Key", &format!("create-{id}-0001"))],
        &body.to_string(),
    );
    assert_eq!(status, 201, "{text}");
}

fn patch(harness: &Harness, id: &str, key: &str, body: &str) -> (u16, Json) {
    let (status, text) = harness.call_with_headers(
        "PATCH",
        &format!("/v1/bots/{id}"),
        Some(TOKEN),
        &[("Idempotency-Key", key)],
        body,
    );
    (
        status,
        json::parse(&text).unwrap_or_else(|_| Json::string(text)),
    )
}

fn paused(view: &Json) -> Option<bool> {
    view.get("paused").and_then(Json::as_bool)
}

#[test]
fn a_new_assistant_is_active_and_says_so() {
    let harness = Harness::new("bot-pause-new");
    create(&harness, "mail");
    let view = harness.get("/v1/bots/mail");
    assert_eq!(paused(&view), Some(false));
    assert!(matches!(view.get("paused_since"), Some(Json::Null)));
    let list = harness.get("/v1/bots");
    let mail = list
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("id").and_then(Json::as_str) == Some("mail"))
        })
        .expect("mail in list");
    assert_eq!(paused(mail), Some(false));
}

#[test]
fn patching_paused_pauses_then_resumes_without_touching_the_config() {
    let harness = Harness::new("bot-pause-toggle");
    create(&harness, "mail");
    let config_before =
        std::fs::read_to_string(harness.app_data().join("bots/mail.json")).expect("config");
    let (status, view) = patch(&harness, "mail", "pause-mail-0001", r#"{"paused":true}"#);
    assert_eq!(status, 200, "{view}");
    assert_eq!(paused(&view), Some(true));
    assert!(view.get("paused_since").and_then(Json::as_str).is_some());
    assert_eq!(paused(&harness.get("/v1/bots/mail")), Some(true));
    let list = harness.get("/v1/bots");
    let listed = list
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("id").and_then(Json::as_str) == Some("mail"))
        })
        .expect("mail in list");
    assert_eq!(paused(listed), Some(true));
    let config_after =
        std::fs::read_to_string(harness.app_data().join("bots/mail.json")).expect("config");
    assert_eq!(
        config_before, config_after,
        "pause is runtime state, not config"
    );
    let state = read_json(&harness.app_data().join("bot-state/mail.json"));
    assert_eq!(state.get("paused").and_then(Json::as_bool), Some(true));
    let (status, view) = patch(&harness, "mail", "resume-mail-0001", r#"{"paused":false}"#);
    assert_eq!(status, 200, "{view}");
    assert_eq!(paused(&view), Some(false));
    assert!(matches!(view.get("paused_since"), Some(Json::Null)));
}

#[test]
fn paused_can_be_sent_together_with_other_edits() {
    let harness = Harness::new("bot-pause-combined");
    create(&harness, "mail");
    let (status, view) = patch(
        &harness,
        "mail",
        "combined-mail-0001",
        r#"{"name":"Postie","paused":true}"#,
    );
    assert_eq!(status, 200, "{view}");
    assert_eq!(view.get("name").and_then(Json::as_str), Some("Postie"));
    assert_eq!(paused(&view), Some(true));
}

#[test]
fn paused_must_be_a_boolean_and_cannot_be_set_when_creating() {
    let harness = Harness::new("bot-pause-invalid");
    create(&harness, "mail");
    let (status, problem) = patch(&harness, "mail", "bad-mail-0001", r#"{"paused":"yes"}"#);
    assert_eq!(status, 400, "{problem}");
    assert_eq!(
        problem.get("code").and_then(Json::as_str),
        Some("invalid_bot")
    );
    assert_eq!(paused(&harness.get("/v1/bots/mail")), Some(false));
}

#[test]
fn pausing_an_assistant_that_does_not_exist_is_not_found() {
    let harness = Harness::new("bot-pause-unknown");
    let (status, problem) = patch(&harness, "ghost", "ghost-0000001", r#"{"paused":true}"#);
    assert_eq!(status, 404, "{problem}");
    assert_eq!(
        problem.get("code").and_then(Json::as_str),
        Some("unknown_bot")
    );
    assert!(
        !harness
            .app_data()
            .join("bot-state")
            .join("ghost.json")
            .exists()
    );
}

#[test]
fn a_corrupt_pause_file_is_reported_instead_of_read_as_active() {
    let harness = Harness::new("bot-pause-corrupt");
    create(&harness, "mail");
    let dir = harness.app_data().join("bot-state");
    std::fs::create_dir_all(&dir).expect("state dir");
    std::fs::write(dir.join("mail.json"), "this is not json").expect("corrupt file");
    let (status, body) = harness.call("GET", "/v1/bots/mail", Some(TOKEN), "");
    assert!(
        status >= 400,
        "a corrupt pause file must not read as active: {status} {body}"
    );
    assert!(body.contains("mail.json"), "{body}");
    assert!(
        !body.contains(harness.app_data().to_string_lossy().as_ref()),
        "{body}"
    );
}

fn listed<'a>(list: &'a Json, id: &str) -> Option<&'a Json> {
    list.as_array().and_then(|items| {
        items
            .iter()
            .find(|item| item.get("id").and_then(Json::as_str) == Some(id))
    })
}

#[test]
fn one_corrupt_pause_file_does_not_hide_the_other_assistants() {
    let harness = Harness::new("bot-pause-list-isolated");
    create(&harness, "mail");
    create(&harness, "code");
    let dir = harness.app_data().join("bot-state");
    std::fs::create_dir_all(&dir).expect("state dir");
    std::fs::write(dir.join("mail.json"), "this is not json").expect("corrupt file");
    let (status, body) = harness.call("GET", "/v1/bots", Some(TOKEN), "");
    assert_eq!(
        status, 200,
        "one bad file must not fail the whole list: {body}"
    );
    let list = json::parse(&body).expect("list");
    assert_eq!(paused(listed(&list, "code").expect("code")), Some(false));
    assert_eq!(
        paused(listed(&list, "mail").expect("mail")),
        Some(true),
        "an assistant the scheduler will skip is listed as paused"
    );
}

#[test]
fn state_files_for_assistants_that_do_not_exist_are_ignored() {
    let harness = Harness::new("bot-pause-orphans");
    create(&harness, "mail");
    let dir = harness.app_data().join("bot-state");
    std::fs::create_dir_all(&dir).expect("state dir");
    std::fs::write(dir.join("gone.json"), "this is not json").expect("orphan");
    std::fs::write(dir.join("not.an.id.json"), "{}").expect("odd name");
    let (status, body) = harness.call("GET", "/v1/bots", Some(TOKEN), "");
    assert_eq!(status, 200, "{body}");
    let list = json::parse(&body).expect("list");
    assert_eq!(paused(listed(&list, "mail").expect("mail")), Some(false));
}

#[test]
fn a_pause_only_change_leaves_the_config_file_exactly_as_it_was() {
    let harness = Harness::new("bot-pause-only");
    create(&harness, "mail");
    let path = harness.app_data().join("bots/mail.json");
    let padded = format!(
        "{}\n\n   \n",
        std::fs::read_to_string(&path).expect("config")
    );
    std::fs::write(&path, &padded).expect("hand-edited config");
    let (status, view) = patch(&harness, "mail", "pause-padded-0001", r#"{"paused":true}"#);
    assert_eq!(status, 200, "{view}");
    assert_eq!(paused(&view), Some(true));
    assert_eq!(
        std::fs::read_to_string(&path).expect("config"),
        padded,
        "a pause rewrites nothing but its own state file"
    );
}

fn block_state_dir(harness: &Harness) {
    // A file where the state directory should be: no pause can be written.
    std::fs::write(harness.app_data().join("bot-state"), "in the way").expect("blocker");
}

#[test]
fn a_pause_that_cannot_be_written_says_so() {
    let harness = Harness::new("bot-pause-unwritable");
    create(&harness, "mail");
    block_state_dir(&harness);
    let (status, problem) = patch(&harness, "mail", "pause-blocked-0001", r#"{"paused":true}"#);
    assert_eq!(status, 500, "{problem}");
    let message = problem.get("message").and_then(Json::as_str).unwrap_or("");
    assert!(
        !message.contains("were saved"),
        "nothing was saved: {message}"
    );
}

#[test]
fn a_failed_pause_beside_other_edits_says_the_edits_were_saved() {
    let harness = Harness::new("bot-pause-partial");
    create(&harness, "mail");
    block_state_dir(&harness);
    let (status, problem) = patch(
        &harness,
        "mail",
        "partial-mail-0001",
        r#"{"name":"Postie","paused":true}"#,
    );
    assert_eq!(status, 500, "{problem}");
    let message = problem.get("message").and_then(Json::as_str).unwrap_or("");
    assert!(message.contains("other changes were saved"), "{message}");
    let config =
        std::fs::read_to_string(harness.app_data().join("bots/mail.json")).expect("config");
    assert!(config.contains("Postie"), "the rename really was saved");
}

#[test]
fn resuming_repairs_an_unreadable_pause_file() {
    let harness = Harness::new("bot-pause-repair");
    create(&harness, "mail");
    let dir = harness.app_data().join("bot-state");
    std::fs::create_dir_all(&dir).expect("state dir");
    std::fs::write(dir.join("mail.json"), "this is not json").expect("corrupt file");
    let (status, view) = patch(&harness, "mail", "repair-mail-0001", r#"{"paused":false}"#);
    assert_eq!(status, 200, "{view}");
    assert_eq!(paused(&view), Some(false));
    assert_eq!(paused(&harness.get("/v1/bots/mail")), Some(false));
}
