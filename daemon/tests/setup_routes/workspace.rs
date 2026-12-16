use hutch_daemon::json::{self, Json};

use crate::harness::Harness;

#[test]
fn workspace_route_writes_the_policy_both_readers_use() {
    let harness = Harness::new("setup-workspace");
    let workspace = harness.workspace("notes");
    let workspace_text = workspace.to_string_lossy().to_string();
    let value = harness.post_ok(
        "/v1/setup/workspace",
        Json::object(vec![("path", Json::string(&workspace_text))]),
    );
    assert_eq!(
        value.get("workspace").and_then(Json::as_str),
        Some(workspace_text.as_str())
    );
    assert_eq!(
        value.get("bot_workspace_updated").and_then(Json::as_bool),
        Some(false)
    );
    assert_policy_and_marker(&harness, &workspace_text);
    let view = harness.get("/v1/setup");
    assert_eq!(
        view.get("workspace")
            .and_then(|workspace| workspace.get("path"))
            .and_then(Json::as_str),
        Some(workspace_text.as_str())
    );
    assert_eq!(
        view.get("workspace")
            .and_then(|workspace| workspace.get("exists"))
            .and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(
        view.get("setup_complete").and_then(Json::as_bool),
        Some(false)
    );
}

#[test]
fn workspace_route_rejects_missing_relative_and_file_paths() {
    let harness = Harness::new("setup-workspace-refusals");
    let (status, value) = harness.post(
        "/v1/setup/workspace",
        Json::object(vec![("path", Json::string("/definitely/not/here/hutch"))]),
    );
    assert_eq!(status, 400);
    assert_eq!(
        value.get("code").and_then(Json::as_str),
        Some("workspace_missing")
    );
    let (status, value) = harness.post(
        "/v1/setup/workspace",
        Json::object(vec![("path", Json::string("notes"))]),
    );
    assert_eq!(status, 400);
    assert_eq!(
        value.get("code").and_then(Json::as_str),
        Some("workspace_not_absolute")
    );
    let file = harness.app_data().join("a-file");
    std::fs::write(&file, b"not a directory").expect("file");
    let (status, value) = harness.post(
        "/v1/setup/workspace",
        Json::object(vec![(
            "path",
            Json::string(file.to_string_lossy().to_string()),
        )]),
    );
    assert_eq!(status, 400);
    assert_eq!(
        value.get("code").and_then(Json::as_str),
        Some("workspace_not_directory")
    );
}

fn assert_policy_and_marker(harness: &Harness, workspace_text: &str) {
    let policy = read(&harness.app_data().join("policy/policy.json"));
    assert_eq!(
        policy.get("workspace").and_then(Json::as_str),
        Some(workspace_text)
    );
    assert_eq!(
        policy.get("policy_version").and_then(Json::as_str),
        Some("1.1.0")
    );
    assert_eq!(
        policy.get("park_ttl_seconds").and_then(Json::as_i64),
        Some(300)
    );
    let paths = policy
        .get("allowlists")
        .and_then(|allowlists| allowlists.get("paths"))
        .and_then(Json::as_array)
        .expect("allowlist paths");
    assert!(paths.iter().any(|entry| {
        entry.get("id").and_then(Json::as_str) == Some("workspace")
            && entry.get("value").and_then(Json::as_str) == Some(workspace_text)
            && entry.get("auto_allow").and_then(Json::as_bool) == Some(false)
    }));
    let marker = read(&harness.app_data().join("desktop/onboarding.json"));
    assert_eq!(
        marker.get("workspace").and_then(Json::as_str),
        Some(workspace_text)
    );
}

fn read(path: &std::path::Path) -> Json {
    json::parse(&std::fs::read_to_string(path).expect("read json")).expect("parse json")
}
