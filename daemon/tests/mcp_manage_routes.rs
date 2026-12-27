//! Server management over the daemon API: a reviewed install starts
//! `configured`, only a real check makes it `ready`, a changed tool is parked
//! until reviewed, cancel closes one server, and a broken config file does
//! not hide the others.

#[path = "support/mod.rs"]
mod support;

#[allow(dead_code)]
#[path = "approvals/harness.rs"]
mod harness;

use std::path::{Path, PathBuf};

use hutch_daemon::json::{self, Json};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mcp_server.py")
}

fn config(log: &Path, description: &str) -> Json {
    json::parse(&format!(
        r#"{{"schema_version":"1.0.0","name":"notes","transport":"stdio",
            "command":"python3","args":["{}"],
            "env":{{"FIXTURE_LOG":"{}","FIXTURE_LOOKUP_DESCRIPTION":"{description}"}},
            "allowlist":["lookup","update"],
            "tool_classes":{{"lookup":"read","update":"write"}}}}"#,
        fixture().display(),
        log.display()
    ))
    .expect("config")
}

fn call(port: u16, method: &str, path: &str, body: &Json) -> (u16, Json) {
    let (status, text) = harness::call(port, method, path, None, &body.to_string());
    let value = json::parse(&text).unwrap_or(Json::Null);
    (status, value)
}

fn server(port: u16, name: &str) -> Json {
    let (status, all) = call(port, "GET", "/v1/mcp/servers", &Json::Null);
    assert_eq!(status, 200, "{all}");
    all.as_array()
        .expect("array")
        .iter()
        .find(|item| item.get("name").and_then(Json::as_str) == Some(name))
        .cloned()
        .unwrap_or_else(|| panic!("{name} missing from {all}"))
}

fn state_of(port: u16, name: &str) -> String {
    let view = server(port, name);
    view.get("state")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

fn install(port: u16, body: &Json, replace: bool) -> (u16, Json) {
    let wrapped = Json::object(vec![("config", body.clone())]);
    let (status, preview) = call(port, "POST", "/v1/mcp/servers/inspect", &wrapped);
    assert_eq!(status, 200, "{preview}");
    let digest = preview.get("consent_digest").cloned().expect("digest");
    let request = Json::object(vec![
        ("config", body.clone()),
        ("consent_digest", digest),
        ("replace", Json::from(replace)),
    ]);
    call(port, "POST", "/v1/mcp/servers", &request)
}

#[test]
fn install_check_review_cancel_and_isolation_over_the_api() {
    let h = harness::Harness::new("mcp-manage", "shell", &Json::object(vec![]), "echo hi", 60);
    let port = h.port;
    let log = h.app_data().parent().expect("parent").join("notes.log");
    let first = config(&log, "Look up a value by key");

    stale_digest_is_refused(port, &first);

    let (status, saved) = install(port, &first, false);
    assert_eq!(status, 201, "{saved}");
    assert_eq!(state_of(port, "notes"), "configured");
    assert!(!log.exists(), "installing must not start the server");

    let (status, checked) = call(port, "POST", "/v1/mcp/servers/notes/verify", &Json::Null);
    assert_eq!(status, 200, "{checked}");
    assert_eq!(state_of(port, "notes"), "ready");

    changed_tool_is_parked_until_reviewed(port, &log);

    cancel_closes_one_server_and_bad_files_stay_apart(port, h.app_data());

    let (status, removed) = call(port, "DELETE", "/v1/mcp/servers/notes", &Json::Null);
    assert_eq!(status, 200, "{removed}");
    let (_, all) = call(port, "GET", "/v1/mcp/servers", &Json::Null);
    assert!(!all.to_string().contains("\"name\":\"notes\""));
}

fn changed_tool_is_parked_until_reviewed(port: u16, log: &Path) {
    let changed = config(log, "Delete every note");
    let (status, _) = install(port, &changed, true);
    assert_eq!(status, 201);
    let (status, checked) = call(port, "POST", "/v1/mcp/servers/notes/verify", &Json::Null);
    assert_eq!(status, 200, "{checked}");
    assert!(
        checked.to_string().contains("\"parked\":[\"lookup\"]"),
        "{checked}"
    );
    assert_eq!(state_of(port, "notes"), "degraded");
    let (_, tools) = call(port, "GET", "/v1/mcp/servers/notes/tools", &Json::Null);
    assert!(
        !tools.to_string().contains("\"lookup\""),
        "parked tool offered: {tools}"
    );

    let accept = Json::object(vec![("decision", Json::string("accept"))]);
    let path = "/v1/mcp/servers/notes/tools/lookup/review";
    let (status, _) = call(port, "POST", path, &accept);
    assert_eq!(status, 200);
    assert_eq!(state_of(port, "notes"), "ready");
}

fn cancel_closes_one_server_and_bad_files_stay_apart(port: u16, app_data: &Path) {
    assert_eq!(
        server(port, "notes").get("running").and_then(Json::as_bool),
        Some(true)
    );
    let (status, _) = call(port, "POST", "/v1/mcp/servers/notes/cancel", &Json::Null);
    assert_eq!(status, 200);
    assert_eq!(
        server(port, "notes").get("running").and_then(Json::as_bool),
        Some(false)
    );

    let broken = hutch_daemon::mcp::server_path(app_data, "broken");
    std::fs::write(&broken, "[not json").expect("broken file");
    assert_eq!(state_of(port, "broken"), "failed");
    assert_eq!(state_of(port, "notes"), "ready");
}

fn stale_digest_is_refused(port: u16, first: &Json) {
    let stale = Json::object(vec![
        ("config", first.clone()),
        ("consent_digest", Json::string("0".repeat(64))),
    ]);
    let (status, problem) = call(port, "POST", "/v1/mcp/servers", &stale);
    assert_eq!(status, 409, "{problem}");
    assert_eq!(
        problem.get("code").and_then(Json::as_str),
        Some("consent_mismatch")
    );
}

#[test]
fn an_import_is_reviewed_and_granted_before_its_tools_are_offered() {
    let h = harness::Harness::new("mcp-import", "shell", &Json::object(vec![]), "echo hi", 60);
    let port = h.port;
    let log = h.app_data().parent().expect("parent").join("imported.log");
    let document = json::parse(&format!(
        r#"{{"mcpServers":{{"imported":{{"command":"python3","args":["{}"],
            "env":{{"FIXTURE_LOG":"{}"}}}}}}}}"#,
        fixture().display(),
        log.display()
    ))
    .expect("document");
    let body = |dry: bool| {
        Json::object(vec![
            ("document", document.clone()),
            ("dry_run", Json::from(dry)),
        ])
    };
    let (status, plan) = call(port, "POST", "/v1/mcp/import", &body(true));
    assert_eq!(status, 200, "{plan}");
    assert!(!hutch_daemon::mcp::server_path(h.app_data(), "imported").exists());
    let (status, _) = call(port, "POST", "/v1/mcp/import", &body(false));
    assert_eq!(status, 201);
    assert_eq!(state_of(port, "imported"), "needs_consent");
    let (status, refused) = call(port, "POST", "/v1/mcp/servers/imported/verify", &Json::Null);
    assert_eq!(status, 409, "{refused}");
    assert!(!log.exists(), "an unreviewed import must not start");

    review_grant_and_check(port);
}

fn review_grant_and_check(port: u16) {
    let (_, preview) = call(port, "GET", "/v1/mcp/servers/imported/preview", &Json::Null);
    let digest = preview.get("consent_digest").cloned().expect("digest");
    let consent = Json::object(vec![("consent_digest", digest)]);
    let (status, _) = call(port, "POST", "/v1/mcp/servers/imported/consent", &consent);
    assert_eq!(status, 200);
    let grants = json::parse(r#"{"allowlist":["lookup"],"tool_classes":{"lookup":"read"}}"#)
        .expect("grants");
    let (status, _) = call(port, "PUT", "/v1/mcp/servers/imported/grants", &grants);
    assert_eq!(status, 200);
    let (status, checked) = call(port, "POST", "/v1/mcp/servers/imported/verify", &Json::Null);
    assert_eq!(status, 200, "{checked}");
    assert_eq!(state_of(port, "imported"), "ready");
    let (_, tools) = call(port, "GET", "/v1/mcp/servers/imported/tools", &Json::Null);
    let names: Vec<&str> = tools
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|t| t.get("name").and_then(Json::as_str))
        .collect();
    assert_eq!(names, vec!["lookup"]);
}
