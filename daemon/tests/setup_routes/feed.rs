use hutch_daemon::json::{self, Json};

use crate::harness::{Harness, TOKEN};

const PATH: &str = "/v1/feed/instructions";

fn put(harness: &Harness, body: Json) -> (u16, Json) {
    let (status, text) = harness.call("PUT", PATH, Some(TOKEN), &body.to_string());
    (
        status,
        json::parse(&text).unwrap_or_else(|_| Json::string(text)),
    )
}

fn save(harness: &Harness, content: &str, label: Option<&str>) -> Json {
    let mut entries = vec![("content", Json::string(content))];
    if let Some(label) = label {
        entries.push(("label", Json::string(label)));
    }
    let (status, value) = put(harness, Json::object(entries));
    assert_eq!(status, 200, "{value}");
    value
}

fn versions(view: &Json) -> Vec<&Json> {
    view.get("versions")
        .and_then(Json::as_array)
        .expect("versions array")
        .iter()
        .collect()
}

fn text<'a>(value: &'a Json, key: &str) -> &'a str {
    value.get(key).and_then(Json::as_str).unwrap_or_default()
}

fn problem_code(value: &Json) -> String {
    text(value, "code").to_string()
}

#[test]
fn feed_routes_require_the_channel_token() {
    let harness = Harness::new("feed-auth");
    for (method, path, body) in [
        ("GET", PATH, ""),
        ("PUT", PATH, r#"{"content":"x"}"#),
        (
            "POST",
            "/v1/feed/instructions/restore",
            r#"{"version_id":"v-1"}"#,
        ),
    ] {
        let (status, _) = harness.call(method, path, None, body);
        assert_eq!(status, 401, "{method} {path} was not token-gated");
    }
}

#[test]
fn nothing_saved_reads_as_not_existing_not_as_an_error() {
    let harness = Harness::new("feed-empty");
    let view = harness.get(PATH);
    assert_eq!(view.get("exists").and_then(Json::as_bool), Some(false));
    assert_eq!(text(&view, "content"), "");
    assert!(
        view.get("updated_at")
            .is_some_and(|v| matches!(v, Json::Null))
    );
    assert!(versions(&view).is_empty());
}

#[test]
fn saving_persists_the_text_and_lists_a_labelled_version() {
    let harness = Harness::new("feed-save");
    let saved = save(
        &harness,
        "Design jobs near me\n- Free meetups",
        Some("First draft"),
    );
    assert_eq!(saved.get("changed").and_then(Json::as_bool), Some(true));
    let view = harness.get(PATH);
    assert_eq!(view.get("exists").and_then(Json::as_bool), Some(true));
    assert_eq!(
        text(&view, "content"),
        "Design jobs near me\n- Free meetups"
    );
    assert!(!text(&view, "updated_at").is_empty());
    let listed = versions(&view);
    assert_eq!(listed.len(), 1);
    assert_eq!(text(listed[0], "label"), "First draft");
    assert!(text(listed[0], "id").starts_with("v-"));
    assert!(!text(listed[0], "saved_at").is_empty());
    assert!(
        listed[0].get("content").is_none(),
        "listing must not repeat every body"
    );
}

#[test]
fn saving_identical_text_again_adds_no_version() {
    let harness = Harness::new("feed-idempotent");
    save(&harness, "Same text", Some("one"));
    let again = save(&harness, "Same text", Some("two"));
    assert_eq!(again.get("changed").and_then(Json::as_bool), Some(false));
    assert_eq!(versions(&harness.get(PATH)).len(), 1);
}

#[test]
fn versions_are_newest_first_and_a_default_label_is_applied() {
    let harness = Harness::new("feed-order");
    save(&harness, "one", Some("first"));
    save(&harness, "two", None);
    let view = harness.get(PATH);
    let listed = versions(&view);
    assert_eq!(listed.len(), 2);
    assert_eq!(text(listed[1], "label"), "first");
    assert!(
        !text(listed[0], "label").is_empty(),
        "unlabelled save needs a label"
    );
    assert_eq!(text(&view, "content"), "two");
}

#[test]
fn restoring_an_older_version_makes_it_current_and_keeps_history() {
    let harness = Harness::new("feed-restore");
    save(&harness, "old text", Some("old"));
    save(&harness, "new text", Some("new"));
    let view = harness.get(PATH);
    let old_id = text(versions(&view)[1], "id").to_string();
    let restored = harness.post_ok(
        "/v1/feed/instructions/restore",
        Json::object(vec![("version_id", Json::string(old_id))]),
    );
    assert_eq!(text(&restored, "content"), "old text");
    assert_eq!(restored.get("changed").and_then(Json::as_bool), Some(true));
    assert_eq!(
        versions(&harness.get(PATH)).len(),
        3,
        "restore must not erase history"
    );
}

#[test]
fn restoring_an_unknown_version_is_a_404_problem() {
    let harness = Harness::new("feed-restore-missing");
    save(&harness, "text", None);
    let (status, value) = harness.post(
        "/v1/feed/instructions/restore",
        Json::object(vec![("version_id", Json::string("v-nope"))]),
    );
    assert_eq!(status, 404, "{value}");
    assert_eq!(problem_code(&value), "version_not_found");
    assert_eq!(text(&harness.get(PATH), "content"), "text");
}

#[test]
fn a_version_id_cannot_escape_the_store() {
    let harness = Harness::new("feed-traversal");
    save(&harness, "text", None);
    let (status, value) = harness.post(
        "/v1/feed/instructions/restore",
        Json::object(vec![("version_id", Json::string("../../setup"))]),
    );
    assert_eq!(status, 404, "{value}");
}

#[test]
fn invalid_bodies_are_rejected_without_changing_anything() {
    let harness = Harness::new("feed-invalid");
    save(&harness, "keep me", None);
    let too_big = "x".repeat(16 * 1024 + 1);
    let cases = [
        (
            Json::object(vec![("content", Json::string(too_big))]),
            "invalid_instructions",
        ),
        (
            Json::object(vec![("content", Json::Int(3))]),
            "invalid_instructions",
        ),
        (Json::object(vec![]), "invalid_instructions"),
        (
            Json::object(vec![
                ("content", Json::string("ok")),
                ("label", Json::string("l".repeat(200))),
            ]),
            "invalid_instructions",
        ),
        (
            Json::object(vec![
                ("content", Json::string("ok")),
                ("extra", Json::Bool(true)),
            ]),
            "unknown_field",
        ),
    ];
    for (body, code) in cases {
        let (status, value) = put(&harness, body.clone());
        assert_eq!(status, 400, "{body}: {value}");
        assert_eq!(problem_code(&value), code, "{body}");
    }
    let (status, _) = harness.call("PUT", PATH, Some(TOKEN), "not json");
    assert_eq!(status, 400);
    assert_eq!(text(&harness.get(PATH), "content"), "keep me");
}

#[test]
fn clearing_the_instructions_is_allowed_and_still_exists() {
    let harness = Harness::new("feed-clear");
    save(&harness, "something", None);
    let cleared = save(&harness, "", Some("Cleared"));
    assert_eq!(text(&cleared, "content"), "");
    let view = harness.get(PATH);
    assert_eq!(view.get("exists").and_then(Json::as_bool), Some(true));
    assert_eq!(versions(&view).len(), 2);
}

#[test]
fn unsupported_methods_get_method_not_allowed() {
    let harness = Harness::new("feed-methods");
    let (status, _) = harness.call("DELETE", PATH, Some(TOKEN), "");
    assert_eq!(status, 405);
}
