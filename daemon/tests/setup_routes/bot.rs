use hutch_daemon::json::Json;

use crate::harness::{Harness, OLLAMA_MODELS, TOKEN, connect_local, ollama_server, read_json};

#[test]
fn main_bot_is_created_once_and_renamed_through_the_existing_patch() {
    let harness = Harness::new("setup-bot");
    let workspace = prepare(&harness);
    let workspace_text = workspace.to_string_lossy().to_string();
    let (status, view) = harness.post(
        "/v1/setup/bot",
        Json::object(vec![("name", Json::string("Miles"))]),
    );
    assert_eq!(status, 201, "{view}");
    assert_eq!(view.get("id").and_then(Json::as_str), Some("default"));
    assert_eq!(view.get("configured").and_then(Json::as_bool), Some(true));
    assert_eq!(view.get("name").and_then(Json::as_str), Some("Miles"));
    assert_eq!(
        view.get("workspace").and_then(Json::as_str),
        Some(workspace_text.as_str())
    );
    let model = view.get("model").expect("model");
    assert_eq!(model.get("provider").and_then(Json::as_str), Some("ollama"));
    assert_eq!(
        model.get("model").and_then(Json::as_str),
        Some("tiny:latest")
    );
    let (status, existing) = harness.post("/v1/setup/bot", Json::object(vec![]));
    assert_eq!(status, 200, "{existing}");
    assert_eq!(existing.get("name").and_then(Json::as_str), Some("Miles"));
    let bot_file = read_json(&harness.app_data().join("bots/default.json"));
    assert_eq!(
        bot_file.get("workspace").and_then(Json::as_str),
        Some(workspace_text.as_str())
    );
    let (status, body) = harness.call_with_headers(
        "PATCH",
        "/v1/bots/default",
        Some(TOKEN),
        &[("Idempotency-Key", "setup-rename-0001")],
        r#"{"name":"Ada"}"#,
    );
    assert_eq!(status, 200, "{body}");
    let view = harness.get("/v1/bots/default");
    assert_eq!(view.get("name").and_then(Json::as_str), Some("Ada"));
    assert_eq!(view.get("configured").and_then(Json::as_bool), Some(true));
    let setup = harness.get("/v1/setup");
    assert_eq!(
        setup.get("setup_complete").and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(
        setup
            .get("bot")
            .and_then(|bot| bot.get("name"))
            .and_then(Json::as_str),
        Some("Ada")
    );
}

#[test]
fn bot_creation_names_the_missing_step() {
    let harness = Harness::new("setup-bot-prereq");
    let (status, value) = harness.post("/v1/setup/bot", Json::object(vec![]));
    assert_eq!(status, 409);
    assert_eq!(
        value.get("code").and_then(Json::as_str),
        Some("workspace_not_set")
    );
    let workspace = harness.workspace("notes");
    harness.post_ok(
        "/v1/setup/workspace",
        Json::object(vec![(
            "path",
            Json::string(workspace.to_string_lossy().to_string()),
        )]),
    );
    let (status, value) = harness.post("/v1/setup/bot", Json::object(vec![]));
    assert_eq!(status, 409);
    assert_eq!(
        value.get("code").and_then(Json::as_str),
        Some("provider_not_connected")
    );
}

#[test]
fn changing_the_workspace_updates_the_configured_bot() {
    let harness = Harness::new("setup-workspace-bot");
    let _first = prepare(&harness);
    let (status, value) = harness.post("/v1/setup/bot", Json::object(vec![]));
    assert_eq!(status, 201, "{value}");
    let second = harness.workspace("second");
    let second_text = second.to_string_lossy().to_string();
    let value = harness.post_ok(
        "/v1/setup/workspace",
        Json::object(vec![("path", Json::string(&second_text))]),
    );
    assert_eq!(
        value.get("bot_workspace_updated").and_then(Json::as_bool),
        Some(true)
    );
    let bot = harness.get("/v1/bots/default");
    assert_eq!(
        bot.get("workspace").and_then(Json::as_str),
        Some(second_text.as_str())
    );
}

fn prepare(harness: &Harness) -> std::path::PathBuf {
    let server = ollama_server(OLLAMA_MODELS);
    let (status, value) = connect_local(harness, &server.base, Some("tiny:latest"));
    assert_eq!(status, 200, "{value}");
    let workspace = harness.workspace("notes");
    let (status, value) = harness.post(
        "/v1/setup/workspace",
        Json::object(vec![(
            "path",
            Json::string(workspace.to_string_lossy().to_string()),
        )]),
    );
    assert_eq!(status, 200, "{value}");
    workspace
}
